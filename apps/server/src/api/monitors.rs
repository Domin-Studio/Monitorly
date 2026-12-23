//! Monitors, groups, results and heartbeat tokens.

use std::{collections::BTreeMap, time::Duration};

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use monitorly_core::{
    Error, Result,
    check::{CheckOutcome, CheckSpec, CheckStatus},
    model::{
        CheckResult, HeartbeatPhase, HeartbeatRecord, HeartbeatToken, LocationState, Monitor, MonitorGroup,
        MonitorSettings, MonitorStatus, Page, ProviderIncident, StatusPeriod, UptimeStats,
    },
    new_id, now_ms,
    permission::{Role, Scope},
};
use monitorly_db::{Row, json, params};
use monitorly_engine::time;
use monitorly_security::token;
use serde::Deserialize;
use serde_json::{Value, json};

use super::orgs::valid_name;
use crate::{
    auth::Org,
    http::{ApiResult, Body, Paging, Query, nullable},
    repo,
    services::{agents::Dispatch, automations::set_enabled, engine, providers, secrets, stats},
    state::App,
};

#[derive(Deserialize)]
pub struct Filter {
    status: Option<String>,
    kind: Option<String>,
    group: Option<String>,
    tag: Option<String>,
    q: Option<String>,
    cursor: Option<String>,
    limit: Option<u32>,
}

pub async fn list(
    State(app): State<App>,
    org: Org,
    Query(f): Query<Filter>,
) -> ApiResult<Json<Page<Monitor>>> {
    org.require(Scope::MonitorsRead)?;
    let paging = Paging { cursor: f.cursor, limit: f.limit };
    let (mut sql, mut args) = ("SELECT * FROM monitors WHERE org_id = ?".to_owned(), params![&org.id]);
    for (clause, value) in [
        ("status = ?", f.status),
        ("kind = ?", f.kind),
        ("group_id = ?", f.group),
        (
            "tags LIKE ? ESCAPE '!'",
            f.tag
                .filter(|t| !t.is_empty())
                .map(|t| format!("%{}%", json(&t).replace('!', "!!").replace('%', "!%").replace('_', "!_"))),
        ),
        ("id > ?", paging.cursor.clone()),
    ] {
        if let Some(v) = value.filter(|v| !v.is_empty()) {
            sql.push_str(&format!(" AND {clause}"));
            args.push(v.into());
        }
    }
    let q = f.q.map(|q| q.trim().to_lowercase()).filter(|q| !q.is_empty());
    sql.push_str(" ORDER BY id");
    if q.is_none() {
        sql.push_str(" LIMIT ?");
        args.push((paging.limit() + 1).into());
    }
    let mut rows = app.db.all(&sql, args, repo::monitor_row).await?;
    if let Some(q) = q {
        // The target is not a column, and a search of the stored JSON would also find field names.
        let found = |s: &str| s.to_lowercase().contains(&q);
        rows.retain(|m| {
            found(&m.name)
                || found(&m.description)
                || found(&m.spec.target())
                || m.tags.iter().any(|t| found(t))
        });
        rows.truncate(paging.limit() as usize + 1);
    }
    for m in &mut rows {
        app.engine.refresh(m);
    }
    Ok(Json(paging.page(rows, |m| m.id.clone())))
}

pub async fn show(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<Json<Monitor>> {
    org.require(Scope::MonitorsRead)?;
    let mut m = repo::monitor(&app.db, &org.id, &id).await?;
    app.engine.refresh(&mut m);
    Ok(Json(m))
}

async fn validate(
    app: &App,
    org: &Org,
    id: Option<&str>,
    spec: &CheckSpec,
    s: &mut MonitorSettings,
    tags: &mut Vec<String>,
) -> Result<()> {
    spec.validate()?;
    match spec {
        CheckSpec::Heartbeat(h) => {
            // Heartbeats arrive at the server, whichever locations were selected.
            s.locations = vec![engine::SERVER.into()];
            if let Some(c) = &h.cron {
                time::next_cron(c, h.timezone.as_deref().unwrap_or("UTC"), now_ms())?;
            }
        }
        CheckSpec::Plugin(p) => {
            s.locations = vec![engine::SERVER.into()];
            let schema = app
                .plugins
                .config_schema(&p.plugin_id, "monitor.check", None)
                .ok_or_else(|| Error::field("plugin_id", "is not an installed monitor plugin"))?;
            // Secret references are placeholders here, so only structure is checked for them.
            monitorly_plugins::validate_config(&schema, &p.config).map_err(|fields| Error::Validation {
                message: "The plugin configuration is not valid".into(),
                fields,
            })?;
        }
        _ => {}
    }
    let bounds: [(&str, u64, std::ops::RangeInclusive<u64>); 6] = [
        ("interval_secs", s.interval_secs.into(), 10..=604_800),
        ("timeout_ms", s.timeout_ms, 100..=120_000),
        ("retries", s.retries.into(), 0..=10),
        ("retry_interval_secs", s.retry_interval_secs.into(), 0..=300),
        ("failure_threshold", s.failure_threshold.into(), 1..=100),
        ("recovery_threshold", s.recovery_threshold.into(), 1..=100),
    ];
    for (field, value, range) in bounds {
        if !range.contains(&value) {
            return Err(Error::field(
                field,
                format!("must be between {} and {}", range.start(), range.end()),
            ));
        }
    }
    s.locations.sort();
    s.locations.dedup();
    if s.locations.is_empty() || s.locations.len() > 50 {
        return Err(Error::field("locations", "select between 1 and 50 locations"));
    }
    if spec.agent_only() && s.locations.iter().any(|l| l == engine::SERVER) {
        return Err(Error::field("locations", "this monitor type runs on an agent; select one"));
    }
    let agents: Vec<String> = s.locations.iter().filter(|l| *l != engine::SERVER).cloned().collect();
    if !agents.is_empty() {
        let (marks, mut args) = repo::in_list(&agents);
        args.insert(0, (&org.id).into());
        let n = app
            .db
            .count(&format!("SELECT COUNT(*) AS n FROM agents WHERE org_id = ? AND id IN ({marks})"), args)
            .await?;
        if n != agents.len() as i64 {
            return Err(Error::field("locations", "contains an unknown agent"));
        }
    }
    if s.allow_private && s.locations.iter().any(|l| l == engine::SERVER) {
        if org.role < Role::Admin {
            return Err(Error::Forbidden("only administrators can allow private targets".into()));
        }
        if !app.settings().allow_private_targets {
            return Err(Error::field(
                "allow_private",
                "is switched off for this server; use an agent instead",
            ));
        }
    }
    if s.depends_on.iter().any(|d| Some(d.as_str()) == id) {
        return Err(Error::field("depends_on", "a monitor cannot depend on itself"));
    }
    repo::own_monitors(&app.db, &org.id, &s.depends_on)
        .await
        .map_err(|_| Error::field("depends_on", "contains an unknown monitor"))?;
    time::validate_windows(&s.schedule, &s.schedule_timezone)?;
    if !s.provider_links.is_empty() {
        let known = providers::sources(app, Some(&org.id)).await?;
        if s.provider_links.len() > 20 || s.provider_links.iter().any(|l| !known.contains_key(&l.provider_id))
        {
            return Err(Error::field("provider_links", "contains an unknown provider"));
        }
    }
    *tags = tags.iter().map(|t| t.trim().to_owned()).filter(|t| !t.is_empty()).collect();
    tags.sort();
    tags.dedup();
    if tags.len() > 30 || tags.iter().any(|t| t.chars().count() > 50) {
        return Err(Error::field("tags", "at most 30 tags of 50 characters are allowed"));
    }
    Ok(())
}

async fn own_group(app: &App, org: &str, group: &Option<String>) -> Result<()> {
    let Some(g) = group else { return Ok(()) };
    let n = app
        .db
        .count("SELECT COUNT(*) AS n FROM monitor_groups WHERE org_id = ? AND id = ?", params![org, g])
        .await?;
    if n == 1 { Ok(()) } else { Err(Error::field("group_id", "is not a known group")) }
}

#[derive(Deserialize)]
pub struct NewMonitor {
    name: String,
    #[serde(default)]
    description: String,
    group_id: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    spec: CheckSpec,
    #[serde(default)]
    settings: MonitorSettings,
    #[serde(default = "enabled")]
    enabled: bool,
}

fn enabled() -> bool {
    true
}

pub async fn create(
    State(app): State<App>,
    org: Org,
    Body(mut b): Body<NewMonitor>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    org.require(Scope::MonitorsWrite)?;
    let name = valid_name(&b.name, 160)?;
    validate(&app, &org, None, &b.spec, &mut b.settings, &mut b.tags).await?;
    own_group(&app, &org.id, &b.group_id).await?;
    if b.description.chars().count() > 2000 {
        return Err(Error::field("description", "is too long").into());
    }
    let id = new_id("mon");
    let now = now_ms();
    let status = if b.enabled { MonitorStatus::Pending } else { MonitorStatus::Paused };
    let heartbeat = matches!(b.spec, CheckSpec::Heartbeat(_));
    let signing = heartbeat.then(|| token::generate("mhs").plain);
    let sealed = signing.as_ref().map(|s| app.vault.encrypt(s, &signing_context(&id))).transpose()?;
    let mut tx = app.db.begin().await?;
    secrets::store_spec(&app, &mut tx, &org.id, &id, &mut b.spec).await?;
    tx.exec(
        "INSERT INTO monitors (id, org_id, group_id, name, description, kind, tags, spec, settings, enabled, status, status_since, \
         last_message, last_details, signing_secret, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, '', '{}', ?, ?, ?)",
        params![
            &id,
            &org.id,
            &b.group_id,
            &name,
            &b.description,
            b.spec.kind(),
            json(&b.tags),
            json(&b.spec),
            json(&b.settings),
            b.enabled,
            status.as_str(),
            now,
            sealed,
            now,
            now
        ],
    )
    .await?;
    tx.commit().await?;
    let m = repo::monitor(&app.db, &org.id, &id).await?;
    engine::upsert(&app, m.clone()).await;
    org.audit(&app.db, "monitor.created", &id, json!({ "name": name, "kind": m.spec.kind() })).await?;
    app.changed(&org.id, "monitors", Some(&id));
    if !m.settings.provider_links.is_empty() {
        app.providers.notify_one();
    }
    let body = if heartbeat {
        let (plain, _) = new_heartbeat_token(&app, &id).await?;
        json!({ "monitor": m, "heartbeat_token": plain, "signing_secret": signing })
    } else {
        json!({ "monitor": m })
    };
    Ok((StatusCode::CREATED, Json(body)))
}

#[derive(Deserialize)]
pub struct UpdateMonitor {
    name: Option<String>,
    description: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    group_id: Option<Option<String>>,
    tags: Option<Vec<String>>,
    spec: Option<CheckSpec>,
    settings: Option<Value>,
    enabled: Option<bool>,
}

pub async fn update(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Body(b): Body<UpdateMonitor>,
) -> ApiResult<Json<Monitor>> {
    org.require(Scope::MonitorsWrite)?;
    let mut m = repo::monitor(&app.db, &org.id, &id).await?;
    if let Some(n) = b.name {
        m.name = valid_name(&n, 160)?;
    }
    if let Some(d) = b.description {
        if d.chars().count() > 2000 {
            return Err(Error::field("description", "is too long").into());
        }
        m.description = d;
    }
    if let Some(g) = b.group_id {
        own_group(&app, &org.id, &g).await?;
        m.group_id = g;
    }
    m.tags = b.tags.unwrap_or(m.tags);
    if let Some(spec) = b.spec {
        if spec.kind() != m.spec.kind() && [spec.kind(), m.spec.kind()].contains(&"heartbeat") {
            return Err(Error::field("spec", "a heartbeat monitor cannot change its type").into());
        }
        m.spec = spec;
    }
    if let Some(Value::Object(patch)) = b.settings {
        let was_private = m.settings.allow_private;
        let mut s = serde_json::to_value(&m.settings).map_err(|e| Error::Internal(e.to_string()))?;
        for (k, v) in patch {
            s[k] = v;
        }
        m.settings = serde_json::from_value(s).map_err(|e| Error::field("settings", e.to_string()))?;
        // An editor may change other settings of a monitor an administrator has opened up, but not
        // point it somewhere else.
        if was_private && m.settings.allow_private && org.role < Role::Admin {
            return Err(Error::Forbidden(
                "only administrators can change monitors with private targets".into(),
            )
            .into());
        }
    }
    if m.settings.allow_private && org.role < Role::Admin {
        return Err(
            Error::Forbidden("only administrators can change monitors with private targets".into()).into()
        );
    }
    m.enabled = b.enabled.unwrap_or(m.enabled);
    validate(&app, &org, Some(&id), &m.spec, &mut m.settings, &mut m.tags).await?;
    let mut tx = app.db.begin().await?;
    secrets::store_spec(&app, &mut tx, &org.id, &id, &mut m.spec).await?;
    tx.exec(
        "UPDATE monitors SET group_id = ?, name = ?, description = ?, kind = ?, tags = ?, spec = ?, settings = ?, enabled = ?, updated_at = ? \
         WHERE org_id = ? AND id = ?",
        params![
            &m.group_id,
            &m.name,
            &m.description,
            m.spec.kind(),
            json(&m.tags),
            json(&m.spec),
            json(&m.settings),
            m.enabled,
            now_ms(),
            &org.id,
            &id
        ],
    )
    .await?;
    tx.commit().await?;
    let mut m = repo::monitor(&app.db, &org.id, &id).await?;
    engine::upsert(&app, m.clone()).await;
    app.engine.refresh(&mut m);
    org.audit(&app.db, "monitor.updated", &id, Value::Null).await?;
    app.changed(&org.id, "monitors", Some(&id));
    app.pages.invalidate_org(&org.id);
    if !m.settings.provider_links.is_empty() {
        app.providers.notify_one();
    }
    Ok(Json(m))
}

pub async fn delete_monitor(app: &App, org: &str, id: &str) -> Result<()> {
    engine::remove(app, id);
    // Results still in the queue would otherwise reappear after the deletion.
    app.writer.flush().await;
    let mut tx = app.db.begin().await?;
    for table in [
        "location_states",
        "check_results",
        "rollups",
        "status_periods",
        "heartbeat_tokens",
        "heartbeats",
        "secrets",
    ] {
        tx.exec(&format!("DELETE FROM {table} WHERE monitor_id = ?"), params![id]).await?;
    }
    let n = tx.exec("DELETE FROM monitors WHERE org_id = ? AND id = ?", params![org, id]).await?;
    tx.commit().await?;
    if n == 0 { Err(Error::NotFound("monitor")) } else { Ok(()) }
}

pub async fn delete(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    org.require(Scope::MonitorsWrite)?;
    let m = repo::monitor(&app.db, &org.id, &id).await?;
    delete_monitor(&app, &org.id, &id).await?;
    crate::services::outbox::cancel(&app, &org.id, &engine::subject(&id), None).await?;
    app.db
        .exec(
            "UPDATE incidents SET open_key = NULL, status = 'resolved', resolved_at = ? WHERE org_id = ? AND open_key = ?",
            params![now_ms(), &org.id, engine::subject(&id)],
        )
        .await?;
    org.audit(&app.db, "monitor.deleted", &id, json!({ "name": m.name })).await?;
    app.changed(&org.id, "monitors", Some(&id));
    app.pages.invalidate_org(&org.id);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct TestMonitor {
    spec: CheckSpec,
    #[serde(default)]
    settings: MonitorSettings,
}

pub async fn test(
    State(app): State<App>,
    org: Org,
    Body(mut b): Body<TestMonitor>,
) -> ApiResult<Json<CheckOutcome>> {
    org.require(Scope::MonitorsWrite)?;
    app.limiter.check(&format!("test:{}", org.id), 30, Duration::from_secs(60))?;
    if matches!(b.spec, CheckSpec::Heartbeat(_)) {
        return Err(Error::field(
            "spec",
            "heartbeat monitors wait for incoming requests and cannot be tested",
        )
        .into());
    }
    validate(&app, &org, None, &b.spec, &mut b.settings, &mut vec![]).await?;
    let (spec, redactor) = secrets::resolve_spec(&app, &org.id, &b.spec).await?;
    let timeout = Duration::from_millis(b.settings.timeout_ms.min(30_000));
    let location = &b.settings.locations[0];
    let outcome = if location == engine::SERVER {
        engine::run_local(&app, &spec, timeout, b.settings.allow_private).await
    } else {
        match app.agents.run(location, "test", &spec, timeout).await {
            Dispatch::Done(o) => o,
            Dispatch::Unavailable => {
                return Err(Error::Unavailable("the agent is offline or did not answer".into()).into());
            }
        }
    };
    Ok(Json(monitorly_engine::state::grade(redactor.outcome(outcome), &b.settings)))
}

pub async fn check_now(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    org.require(Scope::MonitorsWrite)?;
    repo::monitor(&app.db, &org.id, &id).await?;
    app.limiter.check(&format!("check:{id}"), 10, Duration::from_secs(60))?;
    let app2 = app.clone();
    app.spawn(async move { engine::check_now(&app2, &id).await });
    Ok(StatusCode::ACCEPTED)
}

async fn switch(app: App, org: Org, id: String, on: bool) -> ApiResult<Json<Monitor>> {
    org.require(Scope::MonitorsWrite)?;
    repo::monitor(&app.db, &org.id, &id).await?;
    let m = set_enabled(&app, &org.id, &id, on).await?;
    org.audit(&app.db, if on { "monitor.resumed" } else { "monitor.paused" }, &id, Value::Null).await?;
    Ok(Json(m))
}

pub async fn pause(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<Json<Monitor>> {
    switch(app, org, id, false).await
}

pub async fn resume(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<Json<Monitor>> {
    switch(app, org, id, true).await
}

pub async fn locations(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<Json<Page<LocationState>>> {
    org.require(Scope::MonitorsRead)?;
    let m = repo::monitor(&app.db, &org.id, &id).await?;
    let mut rows: BTreeMap<String, LocationState> = app
        .db
        .all("SELECT * FROM location_states WHERE monitor_id = ?", params![&id], |r| {
            let location = r.text("location")?;
            Ok((
                location.clone(),
                LocationState {
                    location_name: app.agents.name(&location),
                    location,
                    status: MonitorStatus::parse(&r.text("status")?).unwrap_or(MonitorStatus::Pending),
                    consecutive_failures: r.int("failures")? as u32,
                    consecutive_successes: r.int("successes")? as u32,
                    last_check_at: r.opt_int("last_check_at")?,
                    last_latency_ms: r.opt_float("last_latency_ms")?,
                    last_message: r.text("last_message")?,
                },
            ))
        })
        .await?
        .into_iter()
        .collect();
    let list: Vec<_> = m
        .settings
        .locations
        .iter()
        .map(|l| {
            rows.remove(l).unwrap_or_else(|| LocationState {
                location: l.clone(),
                location_name: app.agents.name(l),
                status: MonitorStatus::Pending,
                consecutive_failures: 0,
                consecutive_successes: 0,
                last_check_at: None,
                last_latency_ms: None,
                last_message: String::new(),
            })
        })
        .collect();
    Ok(Json(list.into()))
}

pub fn result_row(r: &Row) -> Result<CheckResult> {
    Ok(CheckResult {
        monitor_id: r.text("monitor_id")?,
        location: r.text("location")?,
        at: r.int("at")?,
        status: match r.int("status")? {
            0 => CheckStatus::Up,
            1 => CheckStatus::Degraded,
            _ => CheckStatus::Down,
        },
        latency_ms: r.opt_float("latency_ms")?,
        message: r.text("message")?,
        failure: r.opt_text("failure")?.and_then(|f| serde_json::from_value(Value::String(f)).ok()),
        details: r.json("details")?,
    })
}

#[derive(Deserialize)]
pub struct ResultFilter {
    location: Option<String>,
    status: Option<String>,
    cursor: Option<String>,
    limit: Option<u32>,
}

pub async fn results(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Query(f): Query<ResultFilter>,
) -> ApiResult<Json<Page<CheckResult>>> {
    org.require(Scope::MonitorsRead)?;
    repo::monitor(&app.db, &org.id, &id).await?;
    let paging = Paging { cursor: f.cursor, limit: f.limit };
    let (mut sql, mut args) = ("SELECT * FROM check_results WHERE monitor_id = ?".to_owned(), params![&id]);
    if let Some(l) = f.location {
        sql.push_str(" AND location = ?");
        args.push(l.into());
    }
    let status = match f.status.as_deref() {
        Some("up") => Some(0i64),
        Some("degraded") => Some(1),
        Some("down") => Some(2),
        _ => None,
    };
    if let Some(s) = status {
        sql.push_str(" AND status = ?");
        args.push(s.into());
    }
    if let Some((at, location)) = paging.cursor.as_deref().and_then(|c| c.split_once(':')) {
        let at: i64 = at.parse().map_err(|_| Error::field("cursor", "is not valid"))?;
        sql.push_str(" AND (at < ? OR (at = ? AND location > ?))");
        args.extend(params![at, at, location]);
    }
    sql.push_str(" ORDER BY at DESC, location LIMIT ?");
    args.push((paging.limit() + 1).into());
    let rows = app.db.all(&sql, args, result_row).await?;
    Ok(Json(paging.page(rows, |r| format!("{}:{}", r.at, r.location))))
}

#[derive(Deserialize)]
pub struct Range {
    pub from: Option<i64>,
    pub to: Option<i64>,
    pub location: Option<String>,
}

impl Range {
    /// Defaults to the last 24 hours.
    pub fn bounds(&self) -> Result<(i64, i64)> {
        let to = self.to.unwrap_or_else(now_ms).clamp(0, now_ms() + 366 * 86_400_000);
        let from = self.from.unwrap_or(to - 86_400_000);
        if from >= to || to.checked_sub(from).is_none_or(|span| span > 11 * 366 * 86_400_000) {
            return Err(Error::field("from", "must be before `to` and at most ten years earlier"));
        }
        Ok((from, to))
    }
}

pub async fn series(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Query(q): Query<Range>,
) -> ApiResult<Json<Value>> {
    org.require(Scope::MonitorsRead)?;
    repo::monitor(&app.db, &org.id, &id).await?;
    let (from, to) = q.bounds()?;
    let (bucket_ms, points) =
        stats::series(&app, stats::Scope::Monitors(&[id]), from, to, q.location.as_deref()).await?;
    Ok(Json(json!({ "bucket_ms": bucket_ms, "points": points })))
}

pub async fn uptime(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<Json<BTreeMap<u32, UptimeStats>>> {
    org.require(Scope::MonitorsRead)?;
    repo::monitor(&app.db, &org.id, &id).await?;
    let ids = [id];
    let now = now_ms();
    let mut out = BTreeMap::new();
    for days in [1u32, 7, 30, 90] {
        let from = now - i64::from(days) * 86_400_000;
        out.insert(days, stats::combined(&app, stats::Scope::Monitors(&ids), from, now).await?);
    }
    Ok(Json(out))
}

#[derive(Deserialize)]
pub struct Days {
    days: Option<u32>,
}

pub async fn days(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Query(q): Query<Days>,
) -> ApiResult<Json<Vec<Value>>> {
    org.require(Scope::MonitorsRead)?;
    repo::monitor(&app.db, &org.id, &id).await?;
    let now = now_ms();
    let days = time::last_days(q.days.unwrap_or(90).clamp(1, 366), now, &org.auth.user.timezone);
    let from = days.first().map_or(now, |d| d.1);
    let ps = stats::periods(&app, stats::Scope::Monitors(std::slice::from_ref(&id)), from, now)
        .await?
        .remove(&id)
        .unwrap_or_default();
    let bars = stats::bars(&ps, days.iter().map(|d| (d.1, d.2)), now);
    Ok(Json(
        days.iter()
            .zip(bars)
            .map(|(d, u)| json!({ "date": d.0, "uptime_pct": u.percent(), "downtime_ms": u.downtime_ms }))
            .collect(),
    ))
}

pub async fn periods(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Query(paging): Query<Paging>,
) -> ApiResult<Json<Page<StatusPeriod>>> {
    org.require(Scope::MonitorsRead)?;
    repo::monitor(&app.db, &org.id, &id).await?;
    let before = paging.cursor.as_deref().and_then(|c| c.parse().ok()).unwrap_or(i64::MAX);
    let rows = app
        .db
        .all(
            "SELECT * FROM status_periods WHERE monitor_id = ? AND started_at < ? ORDER BY started_at DESC LIMIT ?",
            params![&id, before, paging.limit() + 1],
            |r| {
                Ok(StatusPeriod {
                    monitor_id: r.text("monitor_id")?,
                    status: MonitorStatus::parse(&r.text("status")?).unwrap_or(MonitorStatus::Pending),
                    started_at: r.int("started_at")?,
                    ended_at: r.opt_int("ended_at")?,
                    reason: r.text("reason")?,
                    provider_incident_id: r.opt_text("provider_incident_id")?,
                })
            },
        )
        .await?;
    Ok(Json(paging.page(rows, |p| p.started_at.to_string())))
}

pub async fn heartbeats(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Query(paging): Query<Paging>,
) -> ApiResult<Json<Page<HeartbeatRecord>>> {
    org.require(Scope::MonitorsRead)?;
    repo::monitor(&app.db, &org.id, &id).await?;
    let (mut sql, mut args) = ("SELECT * FROM heartbeats WHERE monitor_id = ?".to_owned(), params![&id]);
    if let Some(c) = &paging.cursor {
        sql.push_str(" AND id < ?");
        args.push(c.into());
    }
    sql.push_str(" ORDER BY id DESC LIMIT ?");
    args.push((paging.limit() + 1).into());
    let rows = app
        .db
        .all(&sql, args, |r| {
            Ok(HeartbeatRecord {
                id: r.text("id")?,
                monitor_id: r.text("monitor_id")?,
                phase: HeartbeatPhase::parse(&r.text("phase")?).unwrap_or(HeartbeatPhase::Success),
                at: r.int("at")?,
                duration_ms: r.opt_int("duration_ms")?,
                exit_code: r.opt_int("exit_code")?,
                message: r.text("message")?,
                metadata: r.json("metadata")?,
                ip: r.text("ip")?,
                user_agent: r.text("user_agent")?,
                signed: r.bool("signed")?,
            })
        })
        .await?;
    Ok(Json(paging.page(rows, |h| h.id.clone())))
}

pub fn signing_context(monitor: &str) -> String {
    format!("heartbeat:{monitor}")
}

async fn new_heartbeat_token(app: &App, monitor: &str) -> Result<(String, HeartbeatToken)> {
    let t = token::generate("mhb");
    let h = HeartbeatToken {
        id: new_id("hbt"),
        monitor_id: monitor.into(),
        prefix: t.prefix,
        created_at: now_ms(),
        last_used_at: None,
        expires_at: None,
    };
    app.db
        .exec(
            "INSERT INTO heartbeat_tokens (id, monitor_id, prefix, token_hash, created_at) VALUES (?, ?, ?, ?, ?)",
            params![&h.id, monitor, &h.prefix, t.hash, h.created_at],
        )
        .await?;
    Ok((t.plain, h))
}

async fn heartbeat_monitor(app: &App, org: &Org, id: &str) -> Result<()> {
    match repo::monitor(&app.db, &org.id, id).await?.spec {
        CheckSpec::Heartbeat(_) => Ok(()),
        _ => Err(Error::Conflict("this is not a heartbeat monitor".into())),
    }
}

pub async fn heartbeat_tokens(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<Json<Page<HeartbeatToken>>> {
    org.require(Scope::MonitorsRead)?;
    heartbeat_monitor(&app, &org, &id).await?;
    let list = app
        .db
        .all(
            "SELECT * FROM heartbeat_tokens WHERE monitor_id = ? AND (expires_at IS NULL OR expires_at > ?) ORDER BY created_at DESC",
            params![&id, now_ms()],
            |r| {
                Ok(HeartbeatToken {
                    id: r.text("id")?,
                    monitor_id: r.text("monitor_id")?,
                    prefix: r.text("prefix")?,
                    created_at: r.int("created_at")?,
                    last_used_at: r.opt_int("last_used_at")?,
                    expires_at: r.opt_int("expires_at")?,
                })
            },
        )
        .await?;
    Ok(Json(list.into()))
}

#[derive(Deserialize)]
pub struct Rotate {
    #[serde(default)]
    grace_secs: u32,
}

pub async fn rotate_heartbeat_token(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Body(b): Body<Rotate>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    org.require(Scope::MonitorsWrite)?;
    heartbeat_monitor(&app, &org, &id).await?;
    let until = now_ms() + i64::from(b.grace_secs.min(30 * 86_400)) * 1000;
    app.db
        .exec(
            "UPDATE heartbeat_tokens SET expires_at = ? WHERE monitor_id = ? AND (expires_at IS NULL OR expires_at > ?)",
            params![until, &id, until],
        )
        .await?;
    let (plain, t) = new_heartbeat_token(&app, &id).await?;
    org.audit(&app.db, "heartbeat_token.rotated", &id, json!({ "grace_secs": b.grace_secs })).await?;
    Ok((StatusCode::CREATED, Json(json!({ "token": plain, "heartbeat_token": t }))))
}

pub async fn delete_heartbeat_token(
    State(app): State<App>,
    org: Org,
    Path((_, id, tid)): Path<(String, String, String)>,
) -> ApiResult<StatusCode> {
    org.require(Scope::MonitorsWrite)?;
    heartbeat_monitor(&app, &org, &id).await?;
    app.db.exec("DELETE FROM heartbeat_tokens WHERE monitor_id = ? AND id = ?", params![&id, &tid]).await?;
    org.audit(&app.db, "heartbeat_token.deleted", &id, json!({ "token": tid })).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn rotate_signing_secret(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    org.require(Scope::MonitorsWrite)?;
    heartbeat_monitor(&app, &org, &id).await?;
    let secret = token::generate("mhs").plain;
    let sealed = app.vault.encrypt(&secret, &signing_context(&id))?;
    app.db.exec("UPDATE monitors SET signing_secret = ? WHERE id = ?", params![sealed, &id]).await?;
    org.audit(&app.db, "signing_secret.rotated", &id, Value::Null).await?;
    Ok(Json(json!({ "signing_secret": secret })))
}

pub async fn provider_incidents(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Query(q): Query<Range>,
) -> ApiResult<Json<Page<ProviderIncident>>> {
    org.require(Scope::MonitorsRead)?;
    let m = repo::monitor(&app.db, &org.id, &id).await?;
    let (from, to) =
        Range { from: q.from.or(Some(q.to.unwrap_or_else(now_ms).saturating_sub(30 * 86_400_000))), ..q }
            .bounds()?;
    let mut list = vec![];
    for link in &m.settings.provider_links {
        // Includes planned work ahead, which is what users want to know about.
        list.extend(providers::related(&app, link, from, to + 60 * 86_400_000).await?);
    }
    list.sort_by_key(|i| std::cmp::Reverse(i.starts_at));
    Ok(Json(list.into()))
}

#[derive(Deserialize)]
pub struct HostOnly {
    host: String,
}

pub async fn detect_provider(
    State(app): State<App>,
    org: Org,
    Body(b): Body<HostOnly>,
) -> ApiResult<Json<Value>> {
    org.require(Scope::MonitorsWrite)?;
    app.limiter.check(&format!("detect:{}", org.id), 30, Duration::from_secs(60))?;
    let host = url::Url::parse(&b.host).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or(b.host);
    let found = tokio::time::timeout(
        Duration::from_secs(12),
        monitorly_providers::detect_provider(host.trim(), &app.settings().policy(false)),
    )
    .await
    .ok()
    .flatten();
    Ok(Json(match found {
        Some((id, evidence)) => json!({ "provider_id": id, "evidence": evidence }),
        None => json!({ "provider_id": null, "evidence": "" }),
    }))
}

fn group_row(r: &Row) -> Result<MonitorGroup> {
    Ok(MonitorGroup {
        id: r.text("id")?,
        name: r.text("name")?,
        description: r.text("description")?,
        position: r.int("position")?,
        created_at: r.int("created_at")?,
    })
}

pub async fn groups(State(app): State<App>, org: Org) -> ApiResult<Json<Page<MonitorGroup>>> {
    org.require(Scope::MonitorsRead)?;
    let list = app
        .db
        .all(
            "SELECT * FROM monitor_groups WHERE org_id = ? ORDER BY position, name",
            params![&org.id],
            group_row,
        )
        .await?;
    Ok(Json(list.into()))
}

#[derive(Deserialize)]
pub struct GroupBody {
    name: Option<String>,
    description: Option<String>,
    position: Option<i64>,
}

pub async fn create_group(
    State(app): State<App>,
    org: Org,
    Body(b): Body<GroupBody>,
) -> ApiResult<(StatusCode, Json<MonitorGroup>)> {
    org.require(Scope::MonitorsWrite)?;
    let g = MonitorGroup {
        id: new_id("grp"),
        name: valid_name(&b.name.unwrap_or_default(), 120)?,
        description: monitorly_db::clip(&b.description.unwrap_or_default(), 500),
        position: b.position.unwrap_or(0),
        created_at: now_ms(),
    };
    app.db
        .exec(
            "INSERT INTO monitor_groups (id, org_id, name, description, position, created_at) VALUES (?, ?, ?, ?, ?, ?)",
            params![&g.id, &org.id, &g.name, &g.description, g.position, g.created_at],
        )
        .await?;
    app.changed(&org.id, "groups", Some(&g.id));
    Ok((StatusCode::CREATED, Json(g)))
}

pub async fn update_group(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Body(b): Body<GroupBody>,
) -> ApiResult<Json<MonitorGroup>> {
    org.require(Scope::MonitorsWrite)?;
    let mut g = app
        .db
        .opt("SELECT * FROM monitor_groups WHERE org_id = ? AND id = ?", params![&org.id, &id], group_row)
        .await?
        .ok_or(Error::NotFound("group"))?;
    if let Some(n) = b.name {
        g.name = valid_name(&n, 120)?;
    }
    g.description = monitorly_db::clip(&b.description.unwrap_or(g.description), 500);
    g.position = b.position.unwrap_or(g.position);
    app.db
        .exec(
            "UPDATE monitor_groups SET name = ?, description = ?, position = ? WHERE id = ?",
            params![&g.name, &g.description, g.position, &id],
        )
        .await?;
    app.changed(&org.id, "groups", Some(&id));
    Ok(Json(g))
}

pub async fn delete_group(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    org.require(Scope::MonitorsWrite)?;
    let n =
        app.db.exec("DELETE FROM monitor_groups WHERE org_id = ? AND id = ?", params![&org.id, &id]).await?;
    if n == 0 {
        return Err(Error::NotFound("group").into());
    }
    let members = app
        .db
        .all(
            "SELECT * FROM monitors WHERE org_id = ? AND group_id = ?",
            params![&org.id, &id],
            repo::monitor_row,
        )
        .await?;
    app.db
        .exec("UPDATE monitors SET group_id = NULL WHERE org_id = ? AND group_id = ?", params![&org.id, &id])
        .await?;
    for mut m in members {
        // Rules match on the group, so the engine needs to know.
        m.group_id = None;
        engine::upsert(&app, m).await;
    }
    app.changed(&org.id, "groups", Some(&id));
    Ok(StatusCode::NO_CONTENT)
}
