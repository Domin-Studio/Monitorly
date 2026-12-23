//! Provider intelligence: polls status feeds and relates announcements to monitors.
//!
//! Announcements are context. Nothing in this file changes the status of a monitor.

use std::{collections::BTreeMap, time::Duration};

use monitorly_core::{
    Millis, Result,
    event::{Event, EventKind},
    model::{MonitorSettings, ProviderIncident, ProviderLink},
    now_ms,
};
use monitorly_db::{Row, clip, json, params};
use monitorly_plugins::Capability;
use monitorly_providers::{self as feeds, FetchError, JsonMapping};

use super::plugins;
use crate::{repo, state::App};

pub fn incident_row(r: &Row) -> Result<ProviderIncident> {
    r.json("body")
}

#[derive(Debug, Clone)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub website: String,
    pub format: String,
    pub urls: Vec<String>,
    pub mapping: Option<JsonMapping>,
    pub current_only: bool,
}

/// Every known source: the built-in catalogue, plugins, and custom feeds of one or all organisations.
pub async fn sources(app: &App, org: Option<&str>) -> Result<BTreeMap<String, Source>> {
    let mut map: BTreeMap<String, Source> = feeds::catalogue()
        .iter()
        .map(|c| {
            let s = Source {
                id: c.id.into(),
                name: c.name.into(),
                website: c.website.into(),
                format: c.format.into(),
                urls: c.urls.iter().map(|u| (*u).to_owned()).collect(),
                mapping: None,
                current_only: c.lists_current_only,
            };
            (s.id.clone(), s)
        })
        .collect();
    for (plugin, c) in app.plugins.capabilities() {
        if let Capability::Provider { id, name, website } = c {
            let pid = plugins::provider_id(&plugin, &id);
            map.insert(
                pid.clone(),
                Source {
                    id: pid,
                    name,
                    website,
                    format: "plugin".into(),
                    urls: vec![plugin, id],
                    mapping: None,
                    current_only: false,
                },
            );
        }
    }
    let (filter, args) = match org {
        Some(o) => (" WHERE org_id = ?", params![o]),
        None => ("", vec![]),
    };
    let custom = app
        .db
        .all(&format!("SELECT * FROM custom_providers{filter}"), args, |r| {
            let format = r.text("format")?;
            Ok(Source {
                id: r.text("id")?,
                name: r.text("name")?,
                website: r.text("website")?,
                current_only: feeds::lists_current_only(&format),
                urls: vec![r.text("url")?],
                mapping: r.json("mapping")?,
                format,
            })
        })
        .await?;
    map.extend(custom.into_iter().map(|s| (s.id.clone(), s)));
    Ok(map)
}

type Links = Vec<(String, String, ProviderLink)>;

/// `(monitor, organisation, link)` for every monitor tied to a provider.
async fn links(app: &App) -> Result<Links> {
    // A cheap text filter first: most monitors have no links.
    let rows = app
        .db
        .all(
            "SELECT id, org_id, settings FROM monitors WHERE settings LIKE '%\"provider_id\"%'",
            vec![],
            |r| Ok((r.text("id")?, r.text("org_id")?, r.json::<MonitorSettings>("settings")?)),
        )
        .await?;
    Ok(rows
        .into_iter()
        .flat_map(|(id, org, s)| s.provider_links.into_iter().map(move |l| (id.clone(), org.clone(), l)))
        .collect())
}

pub async fn run(app: App) {
    loop {
        if let Err(e) = poll(&app).await {
            tracing::warn!(error = %e, "provider polling failed");
        }
        let pause = Duration::from_secs(app.settings().provider_poll_secs.max(60).into());
        tokio::select! {
            () = tokio::time::sleep(pause) => {}
            () = app.providers.notified() => {}
            () = app.shutdown.cancelled() => return,
        }
    }
}

async fn poll(app: &App) -> Result<()> {
    let links = links(app).await?;
    let mut wanted: std::collections::BTreeSet<String> = app
        .db
        .all("SELECT DISTINCT provider_id FROM provider_subscriptions", vec![], |r| r.text("provider_id"))
        .await?
        .into_iter()
        .collect();
    wanted.extend(links.iter().map(|(_, _, l)| l.provider_id.clone()));
    let sources = sources(app, None).await?;
    let due = wanted.iter().filter_map(|id| sources.get(id)).filter(|s| s.format != "webhook");
    for s in due {
        if app.shutdown.is_cancelled() {
            return Ok(());
        }
        // One source at a time: feeds are small and this keeps memory and outgoing load flat.
        if let Err(e) = poll_source(app, s, &links).await {
            tracing::warn!(provider = s.id, error = %e, "provider update failed");
        }
    }
    Ok(())
}

async fn poll_source(app: &App, s: &Source, links: &Links) -> Result<()> {
    let fetched = if s.format == "plugin" {
        app.plugins
            .provider(&s.urls[0], &s.urls[1])
            .await
            .map_err(|message| FetchError::Failed { message, retry_after: None })
    } else {
        app.clients().fetcher.fetch(&s.id, &s.format, &s.urls, s.mapping.as_ref()).await
    };
    let (items, complete, error) = match fetched {
        Ok(items) => (items, true, None),
        Err(FetchError::NotModified) => (vec![], false, None),
        Err(FetchError::Partial { items, message }) => (items, false, Some(message)),
        Err(FetchError::Failed { message, .. }) => (vec![], false, Some(message)),
    };
    let known = known(app, &s.id).await?;
    let first = app
        .db
        .count("SELECT COUNT(*) AS n FROM provider_state WHERE provider_id = ?", params![&s.id])
        .await?
        == 0;
    let mut updates = items;
    if complete && s.current_only {
        updates.extend(feeds::resolve_missing(&known, &updates, now_ms()));
    }
    // Scheduled work starts and ends on time even when the feed says nothing new.
    for k in &known {
        if !updates.iter().any(|u| u.id == k.id) {
            let state = feeds::next_state(k, now_ms());
            if state != k.state {
                updates.push(ProviderIncident { state: state.into(), ..k.clone() });
            }
        }
    }
    let stored = apply(app, &s.name, &known, updates, links, !first).await;
    if stored.is_err() {
        // Otherwise the next poll would answer "not modified" and the data would be lost.
        app.clients().fetcher.forget();
    }
    stored?;
    let sql = format!(
        "INSERT INTO provider_state (provider_id, last_fetched_at, last_error) VALUES (?, ?, ?){}",
        app.db.dialect().upsert(
            "provider_state",
            "provider_id",
            &[("last_fetched_at", "{new}"), ("last_error", "{new}")]
        )
    );
    app.db.exec(&sql, params![&s.id, now_ms(), error.map(|e| clip(&e, 500))]).await.map(drop)
}

async fn known(app: &App, provider: &str) -> Result<Vec<ProviderIncident>> {
    app.db
        .all(
            "SELECT body FROM provider_incidents WHERE provider_id = ? AND (state <> 'resolved' OR updated_at > ?)",
            params![provider, now_ms() - 14 * 86_400_000],
            incident_row,
        )
        .await
}

/// Announcements pushed by a custom provider's webhook.
pub async fn receive(app: &App, provider: &str, name: &str, items: Vec<ProviderIncident>) -> Result<()> {
    let known = known(app, provider).await?;
    apply(app, name, &known, items, &links(app).await?, true).await
}

/// Stores changed announcements, annotates outages and informs subscribers. With `notify` unset (the
/// first contact with a feed) existing announcements are stored silently.
async fn apply(
    app: &App,
    name: &str,
    known: &[ProviderIncident],
    updates: Vec<ProviderIncident>,
    links: &Links,
    notify: bool,
) -> Result<()> {
    let sql = format!(
        "INSERT INTO provider_incidents (id, provider_id, kind, state, starts_at, ends_at, updated_at, body) VALUES (?, ?, ?, ?, ?, ?, ?, ?){}",
        app.db.dialect().upsert(
            "provider_incidents",
            "id",
            &[
                ("kind", "{new}"),
                ("state", "{new}"),
                ("starts_at", "{new}"),
                ("ends_at", "{new}"),
                ("updated_at", "{new}"),
                ("body", "{new}"),
            ]
        )
    );
    for i in updates {
        let before = known.iter().find(|k| k.id == i.id);
        if before == Some(&i) {
            continue;
        }
        app.db
            .exec(
                &sql,
                params![
                    &i.id,
                    &i.provider_id,
                    &i.kind,
                    &i.state,
                    i.starts_at,
                    i.ends_at,
                    i.updated_at,
                    json(&i)
                ],
            )
            .await?;
        annotate(app, &i, links).await?;
        let was = before.map(|b| b.state.as_str());
        let kind = match (i.state.as_str(), was) {
            ("resolved", Some("active")) => EventKind::ProviderResolved,
            ("resolved", _) => continue,
            (now, Some(b)) if now == b => continue,
            _ if i.kind == "maintenance" => EventKind::ProviderMaintenance,
            _ => EventKind::ProviderIncident,
        };
        if notify {
            inform(app, name, &i, kind, links).await?;
        }
    }
    Ok(())
}

/// Marks outages of linked monitors that overlap the announcement.
async fn annotate(app: &App, i: &ProviderIncident, links: &Links) -> Result<()> {
    for (monitor, _, link) in links {
        if link.provider_id != i.provider_id || !feeds::matches(&link.components, i) {
            continue;
        }
        let outages = app
            .db
            .all(
                "SELECT id, started_at, ended_at FROM status_periods WHERE monitor_id = ? AND status IN ('down', 'degraded') \
                 AND provider_incident_id IS NULL AND (ended_at IS NULL OR ended_at >= ?)",
                params![monitor, i.starts_at],
                |r| Ok((r.text("id")?, r.int("started_at")?, r.opt_int("ended_at")?)),
            )
            .await?;
        for (id, from, to) in outages {
            if feeds::overlaps(i, from, to.unwrap_or_else(now_ms)) {
                app.db
                    .exec(
                        "UPDATE status_periods SET provider_incident_id = ? WHERE id = ?",
                        params![&i.id, id],
                    )
                    .await?;
            }
        }
    }
    Ok(())
}

/// The announcement that best explains a fresh outage, if its provider reported one.
pub async fn explain(
    app: &App,
    monitor: &str,
    settings: &MonitorSettings,
    from: Millis,
) -> Result<Option<ProviderIncident>> {
    for link in &settings.provider_links {
        let candidates = related(app, link, from, now_ms()).await?;
        if let Some(i) = candidates.into_iter().next() {
            app.writer.flush().await;
            app.db
                .exec(
                    "UPDATE status_periods SET provider_incident_id = ? WHERE monitor_id = ? AND ended_at IS NULL AND status = 'down'",
                    params![&i.id, monitor],
                )
                .await?;
            return Ok(Some(i));
        }
    }
    Ok(None)
}

/// Announcements for a link that overlap a time range, newest first.
pub async fn related(
    app: &App,
    link: &ProviderLink,
    from: Millis,
    to: Millis,
) -> Result<Vec<ProviderIncident>> {
    let rows = app
        .db
        .all(
            "SELECT body FROM provider_incidents WHERE provider_id = ? AND starts_at <= ? AND (state <> 'resolved' OR updated_at >= ? OR ends_at >= ?) \
             ORDER BY starts_at DESC LIMIT 200",
            params![&link.provider_id, to, from, from],
            incident_row,
        )
        .await?;
    Ok(rows
        .into_iter()
        .filter(|i| feeds::matches(&link.components, i) && feeds::overlaps(i, from, to))
        .collect())
}

async fn inform(app: &App, name: &str, i: &ProviderIncident, kind: EventKind, links: &Links) -> Result<()> {
    let mut orgs: BTreeMap<String, bool> = app
        .db
        .all(
            "SELECT org_id, notify, filters FROM provider_subscriptions WHERE provider_id = ?",
            params![&i.provider_id],
            |r| Ok((r.text("org_id")?, r.bool("notify")?, r.json::<Vec<String>>("filters")?)),
        )
        .await?
        .into_iter()
        .map(|(org, notify, filters)| (org, notify && feeds::matches(&filters, i)))
        .collect();
    let mut affected: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (monitor, org, link) in links {
        if link.provider_id == i.provider_id && feeds::matches(&link.components, i) {
            affected.entry(org).or_default().push(monitor);
            // A linked monitor is an explicit interest, unless notifications were switched off.
            orgs.entry(org.clone()).or_insert(true);
        }
    }
    for (org, _) in orgs.iter().filter(|(_, wants)| **wants) {
        let monitors = affected.get(org.as_str()).cloned().unwrap_or_default();
        let mut e = Event::new(kind, org, &format!("provider:{}", i.id), format!("{name}: {}", i.title));
        e.message = clip(&i.body, 600);
        e.url = Some(i.url.clone().unwrap_or_else(|| app.link("/providers")));
        e.data = serde_json::json!({ "provider_id": i.provider_id, "incident": i, "monitor_ids": monitors });
        if let Some(m) = monitors.first() {
            e.monitor = repo::monitor(&app.db, org, m).await.ok().map(|m| super::engine::event_monitor(&m));
        }
        app.emit(e).await;
        app.changed(org, "providers", Some(&i.provider_id));
    }
    Ok(())
}
