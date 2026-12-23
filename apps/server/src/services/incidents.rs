//! Incidents: manual, automatic and from automations, with public updates for subscribers.

use std::time::Duration;

use monitorly_core::{
    Error, Millis, Result,
    event::{Event, EventKind},
    model::{Incident, IncidentSeverity, IncidentStatus, IncidentUpdate, MonitorSettings, MonitorStatus},
    new_id, now_ms,
};
use monitorly_db::{Param, Row, clip, json, params};

use monitorly_notifications::email_templates;

use super::{engine, mail, outbox, pages, providers};
use crate::{repo, state::App};

fn row(r: &Row) -> Result<Incident> {
    Ok(Incident {
        id: r.text("id")?,
        title: r.text("title")?,
        status: IncidentStatus::parse(&r.text("status")?).unwrap_or(IncidentStatus::Investigating),
        severity: IncidentSeverity::parse(&r.text("severity")?).unwrap_or(IncidentSeverity::Major),
        origin: r.text("origin")?,
        cause: r.text("cause")?,
        monitor_ids: r.json("monitor_ids")?,
        status_page_ids: r.json("page_ids")?,
        started_at: r.int("started_at")?,
        acknowledged_at: r.opt_int("acknowledged_at")?,
        acknowledged_by: r.opt_text("acknowledged_by")?,
        resolved_at: r.opt_int("resolved_at")?,
        updates: vec![],
        created_at: r.int("created_at")?,
    })
}

/// Runs a query for incident rows and attaches their updates, newest first.
pub async fn query(app: &App, tail: &str, args: Vec<Param>) -> Result<Vec<Incident>> {
    let mut list = app.db.all(&format!("SELECT * FROM incidents {tail}"), args, row).await?;
    let ids: Vec<String> = list.iter().map(|i| i.id.clone()).collect();
    for chunk in ids.chunks(500) {
        let (marks, args) = repo::in_list(chunk);
        let updates = app
            .db
            .all(
                &format!(
                    "SELECT * FROM incident_updates WHERE incident_id IN ({marks}) ORDER BY at DESC, id DESC"
                ),
                args,
                |r| {
                    Ok((
                        r.text("incident_id")?,
                        IncidentUpdate {
                            id: r.text("id")?,
                            status: IncidentStatus::parse(&r.text("status")?)
                                .unwrap_or(IncidentStatus::Investigating),
                            message: r.text("message")?,
                            public: r.bool("public")?,
                            author: r.text("author")?,
                            at: r.int("at")?,
                        },
                    ))
                },
            )
            .await?;
        for (incident, u) in updates {
            if let Some(i) = list.iter_mut().find(|i| i.id == incident) {
                i.updates.push(u);
            }
        }
    }
    Ok(list)
}

pub async fn get(app: &App, org: &str, id: &str) -> Result<Incident> {
    query(app, "WHERE org_id = ? AND id = ?", params![org, id])
        .await?
        .pop()
        .ok_or(Error::NotFound("incident"))
}

pub struct NewIncident<'a> {
    pub title: &'a str,
    pub status: IncidentStatus,
    pub severity: IncidentSeverity,
    pub message: &'a str,
    pub cause: &'a str,
    pub origin: &'a str,
    pub author: &'a str,
    pub monitor_ids: &'a [String],
    pub page_ids: &'a [String],
    pub started_at: Millis,
    /// See `incidents.open_key` in the schema.
    pub open_key: Option<&'a str>,
    pub notify_subscribers: bool,
}

pub async fn create(app: &App, org: &str, n: NewIncident<'_>) -> Result<Incident> {
    let id = new_id("inc");
    let now = now_ms();
    let resolved = (n.status == IncidentStatus::Resolved).then_some(now);
    let mut tx = app.db.begin().await?;
    tx.exec(
        "INSERT INTO incidents (id, org_id, title, status, severity, origin, cause, monitor_ids, page_ids, open_key, started_at, resolved_at, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        params![
            &id,
            org,
            clip(n.title, 255),
            n.status.as_str(),
            n.severity.as_str(),
            n.origin,
            clip(n.cause, 1000),
            json(n.monitor_ids),
            json(n.page_ids),
            n.open_key,
            n.started_at,
            resolved,
            now
        ],
    )
    .await?;
    tx.exec(
        "INSERT INTO incident_updates (id, incident_id, status, message, public, author, at) VALUES (?, ?, ?, ?, 1, ?, ?)",
        params![new_id("upd"), &id, n.status.as_str(), n.message, n.author, now],
    )
    .await?;
    tx.commit().await?;
    let incident = get(app, org, &id).await?;
    announce(app, org, &incident, EventKind::IncidentCreated, n.message).await?;
    if n.notify_subscribers {
        notify_subscribers(app, &incident, n.message).await?;
    }
    Ok(incident)
}

async fn announce(app: &App, org: &str, i: &Incident, kind: EventKind, message: &str) -> Result<()> {
    let mut e = Event::new(kind, org, &format!("incident:{}", i.id), i.title.clone());
    e.message = message.to_owned();
    e.incident_id = Some(i.id.clone());
    e.url = Some(app.link(&format!("/incidents/{}", i.id)));
    e.data = serde_json::json!({ "status": i.status, "severity": i.severity, "origin": i.origin, "monitor_ids": i.monitor_ids });
    if let Some(m) = i.monitor_ids.first() {
        // Lets rules that are limited to monitors, groups or tags match incidents too.
        e.monitor = repo::monitor(&app.db, org, m).await.ok().map(|m| engine::event_monitor(&m));
    }
    app.pages.invalidate_org(org);
    app.changed(org, "incidents", Some(&i.id));
    let app = app.clone();
    // Not awaited: this runs inside the event pipeline, which is the consumer of the same channel.
    app.clone().spawn(async move { app.emit(e).await });
    Ok(())
}

pub struct NewUpdate<'a> {
    pub status: IncidentStatus,
    pub message: &'a str,
    pub public: bool,
    pub author: &'a str,
    pub notify_subscribers: bool,
}

pub async fn update(app: &App, org: &str, id: &str, u: NewUpdate<'_>) -> Result<Incident> {
    let before = get(app, org, id).await?;
    let now = now_ms();
    let resolving = u.status == IncidentStatus::Resolved;
    let mut tx = app.db.begin().await?;
    tx.exec(
        "INSERT INTO incident_updates (id, incident_id, status, message, public, author, at) VALUES (?, ?, ?, ?, ?, ?, ?)",
        params![new_id("upd"), id, u.status.as_str(), u.message, u.public, u.author, now],
    )
    .await?;
    if resolving {
        tx.exec(
            "UPDATE incidents SET status = 'resolved', resolved_at = COALESCE(resolved_at, ?), open_key = NULL WHERE id = ?",
            params![now, id],
        )
        .await?;
    } else {
        tx.exec(
            "UPDATE incidents SET status = ?, resolved_at = NULL WHERE id = ?",
            params![u.status.as_str(), id],
        )
        .await?;
    }
    tx.commit().await?;
    let after = get(app, org, id).await?;
    let kind = if resolving && before.resolved_at.is_none() {
        EventKind::IncidentResolved
    } else {
        EventKind::IncidentUpdated
    };
    announce(app, org, &after, kind, u.message).await?;
    if u.public && u.notify_subscribers {
        notify_subscribers(app, &after, u.message).await?;
    }
    Ok(after)
}

pub async fn acknowledge(app: &App, org: &str, id: &str, who: &str) -> Result<Incident> {
    app.db
        .exec(
            "UPDATE incidents SET acknowledged_at = ?, acknowledged_by = ? WHERE org_id = ? AND id = ? AND acknowledged_at IS NULL",
            params![now_ms(), who, org, id],
        )
        .await?;
    let i = get(app, org, id).await?;
    outbox::cancel(app, org, &format!("incident:{id}"), None).await?;
    for m in &i.monitor_ids {
        outbox::cancel(app, org, &engine::subject(m), None).await?;
    }
    app.changed(org, "incidents", Some(id));
    Ok(i)
}

pub async fn on_event(app: &App, e: &Event) -> Result<()> {
    let Some(m) = &e.monitor else { return Ok(()) };
    match e.kind {
        EventKind::MonitorDown | EventKind::HeartbeatMissed | EventKind::HeartbeatFailed => {
            let settings = repo::org_settings(&app.db, &e.org_id).await?;
            let own = app
                .db
                .opt("SELECT settings FROM monitors WHERE id = ?", params![&m.id], |r| {
                    r.json::<MonitorSettings>("settings")
                })
                .await?;
            let Some(own) = own else { return Ok(()) };
            // Adds context to the outage; the status itself is decided by checks alone.
            providers::explain(app, &m.id, &own, e.at).await?;
            if !own.auto_incidents.unwrap_or(settings.auto_incidents) {
                return Ok(());
            }
            let delay = Millis::from(settings.auto_incident_delay_secs) * 1000 - (now_ms() - e.at);
            if delay <= 0 {
                return open_automatic(app, e, settings.auto_incident_severity).await;
            }
            open_later(app, e.clone(), delay, settings.auto_incident_severity);
            Ok(())
        }
        EventKind::MonitorUp => {
            let open = app
                .db
                .opt(
                    "SELECT id FROM incidents WHERE org_id = ? AND open_key = ?",
                    params![&e.org_id, &e.subject],
                    |r| r.text("id"),
                )
                .await?;
            let Some(id) = open else { return Ok(()) };
            if repo::org_settings(&app.db, &e.org_id).await?.auto_resolve_incidents {
                update(
                    app,
                    &e.org_id,
                    &id,
                    NewUpdate {
                        status: IncidentStatus::Resolved,
                        message: &format!("{} has recovered. {}", m.name, e.message),
                        public: true,
                        author: "Monitorly",
                        notify_subscribers: true,
                    },
                )
                .await?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Opens an incident after `delay`, if the same outage still lasts then.
fn open_later(app: &App, e: Event, delay: Millis, severity: IncidentSeverity) {
    let app2 = app.clone();
    app.spawn(async move {
        tokio::select! {
            () = tokio::time::sleep(Duration::from_millis(delay.max(0) as u64)) => {}
            () = app2.shutdown.cancelled() => return,
        }
        let id = e.monitor.as_ref().map(|m| m.id.clone()).unwrap_or_default();
        // A different `since` means the monitor recovered and failed again meanwhile.
        if matches!(app2.engine.status(&id), Some((MonitorStatus::Down, since)) if since == e.at)
            && let Err(err) = open_automatic(&app2, &e, severity).await
        {
            tracing::warn!(error = %err, "could not open an automatic incident");
        }
    });
}

/// Continues waits that a restart interrupted. `last_alive` is when the server last ran.
pub async fn resume(app: &App, last_alive: Option<Millis>) -> Result<()> {
    let Some(last_alive) = last_alive else { return Ok(()) };
    // A recovery during the restart is noticed by the first check, so that one gets a head start.
    const FIRST_CHECK: Millis = 30_000;
    let outages = app
        .db
        .all(
            "SELECT e.body FROM events e JOIN monitors m ON m.id = e.monitor_id AND m.status_since = e.at \
             WHERE m.status = 'down' AND e.kind IN ('monitor.down', 'heartbeat.missed', 'heartbeat.failed')",
            vec![],
            |r| r.json::<Event>("body"),
        )
        .await?;
    for e in outages {
        let Some(m) = &e.monitor else { continue };
        let settings = repo::org_settings(&app.db, &e.org_id).await?;
        let due = e.at + Millis::from(settings.auto_incident_delay_secs) * 1000;
        if due <= last_alive {
            continue;
        }
        let own = app
            .db
            .opt("SELECT settings FROM monitors WHERE id = ?", params![&m.id], |r| {
                r.json::<MonitorSettings>("settings")
            })
            .await?;
        if own.is_some_and(|o| o.auto_incidents.unwrap_or(settings.auto_incidents)) {
            let delay = (due - now_ms()).max(FIRST_CHECK);
            open_later(app, e, delay, settings.auto_incident_severity);
        }
    }
    Ok(())
}

async fn open_automatic(app: &App, e: &Event, severity: IncidentSeverity) -> Result<()> {
    let Some(m) = &e.monitor else { return Ok(()) };
    let pages = pages::showing_monitor(app, &e.org_id, &m.id).await?;
    let result = create(
        app,
        &e.org_id,
        NewIncident {
            title: &e.title,
            status: IncidentStatus::Investigating,
            severity,
            // The technical reason stays internal; updates are public.
            message: &format!("{} is not responding as expected. We are investigating.", m.name),
            cause: &e.message,
            origin: "automatic",
            author: "Monitorly",
            monitor_ids: std::slice::from_ref(&m.id),
            page_ids: &pages,
            started_at: e.at,
            open_key: Some(&e.subject),
            notify_subscribers: true,
        },
    )
    .await;
    match result {
        // Already open: the unique key prevented a duplicate.
        Ok(_) | Err(Error::Conflict(_)) => Ok(()),
        Err(e) => Err(e),
    }
}

/// Queues mail to confirmed subscribers of every page that shows the incident.
async fn notify_subscribers(app: &App, i: &Incident, message: &str) -> Result<()> {
    for page in &i.status_page_ids {
        subscribers(app, page, &i.title, i.status.as_str(), message).await?;
    }
    Ok(())
}

pub async fn subscribers(app: &App, page_id: &str, title: &str, status: &str, message: &str) -> Result<()> {
    let Some(page) = pages::public_info(app, page_id).await? else { return Ok(()) };
    let list = app
        .db
        .all("SELECT id, email FROM subscribers WHERE page_id = ? AND confirmed = 1", params![page_id], |r| {
            Ok((r.text("id")?, r.text("email")?))
        })
        .await?;
    for (id, email) in list {
        let unsubscribe = pages::unsubscribe_url(app, &page, &id);
        let content = email_templates::status_update(&email_templates::StatusUpdate {
            page_name: &page.name,
            page_url: &page.url,
            unsubscribe_url: &unsubscribe,
            title,
            status,
            message,
            at: now_ms(),
            ..Default::default()
        });
        mail::queue(app, &email, content, Some(unsubscribe)).await?;
    }
    Ok(())
}
