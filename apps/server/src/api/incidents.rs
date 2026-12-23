//! Incidents and planned maintenance.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use monitorly_core::{
    Error, Millis, Result,
    event::EventKind,
    model::{Incident, IncidentSeverity, IncidentStatus, Maintenance, MaintenanceStatus, Page},
    new_id, now_ms,
    permission::Scope,
};
use monitorly_db::{clip, json, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    auth::Org,
    http::{ApiResult, Body, Paging, Query},
    repo,
    services::{incidents, maintenance, outbox},
    state::App,
};

const MAX_MESSAGE: usize = 10_000;

fn text(field: &str, s: &str, max: usize) -> Result<String> {
    let s = s.trim();
    if s.is_empty() || s.chars().count() > max {
        return Err(Error::field(field, format!("must have between 1 and {max} characters")));
    }
    Ok(s.to_owned())
}

/// Checks that monitors and status pages belong to the organisation.
async fn own_targets(app: &App, org: &str, monitors: &[String], pages: &[String]) -> Result<()> {
    repo::own_monitors(&app.db, org, monitors)
        .await
        .map_err(|_| Error::field("monitor_ids", "contains an unknown monitor"))?;
    if pages.is_empty() {
        return Ok(());
    }
    let mut unique = pages.to_vec();
    unique.sort();
    unique.dedup();
    if unique.len() > 100 {
        return Err(Error::field("status_page_ids", "contains too many status pages"));
    }
    let (marks, mut args) = repo::in_list(&unique);
    args.insert(0, org.into());
    let n = app
        .db
        .count(&format!("SELECT COUNT(*) AS n FROM status_pages WHERE org_id = ? AND id IN ({marks})"), args)
        .await?;
    if n == unique.len() as i64 {
        Ok(())
    } else {
        Err(Error::field("status_page_ids", "contains an unknown status page"))
    }
}

#[derive(Deserialize)]
pub struct Filter {
    state: Option<String>,
    monitor: Option<String>,
    cursor: Option<String>,
    limit: Option<u32>,
}

pub async fn list(
    State(app): State<App>,
    org: Org,
    Query(f): Query<Filter>,
) -> ApiResult<Json<Page<Incident>>> {
    org.require(Scope::IncidentsRead)?;
    let paging = Paging { cursor: f.cursor, limit: f.limit };
    let (mut tail, mut args) = ("WHERE org_id = ?".to_owned(), params![&org.id]);
    match f.state.as_deref() {
        Some("open") => tail.push_str(" AND resolved_at IS NULL"),
        Some("resolved") => tail.push_str(" AND resolved_at IS NOT NULL"),
        _ => {}
    }
    if let Some(m) = f.monitor.filter(|m| !m.is_empty()) {
        tail.push_str(" AND monitor_ids LIKE ?");
        args.push(format!("%\"{}\"%", m.replace(['%', '"'], "")).into());
    }
    if let Some(c) = &paging.cursor {
        tail.push_str(" AND id < ?");
        args.push(c.into());
    }
    tail.push_str(" ORDER BY id DESC LIMIT ?");
    args.push((paging.limit() + 1).into());
    let rows = incidents::query(&app, &tail, args).await?;
    Ok(Json(paging.page(rows, |i| i.id.clone())))
}

pub async fn show(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<Json<Incident>> {
    org.require(Scope::IncidentsRead)?;
    Ok(Json(incidents::get(&app, &org.id, &id).await?))
}

#[derive(Deserialize)]
pub struct NewIncident {
    title: String,
    #[serde(default = "investigating")]
    status: IncidentStatus,
    #[serde(default = "major")]
    severity: IncidentSeverity,
    message: String,
    #[serde(default)]
    monitor_ids: Vec<String>,
    #[serde(default)]
    status_page_ids: Vec<String>,
    #[serde(default)]
    notify_subscribers: bool,
    started_at: Option<Millis>,
}

fn investigating() -> IncidentStatus {
    IncidentStatus::Investigating
}

fn major() -> IncidentSeverity {
    IncidentSeverity::Major
}

pub async fn create(
    State(app): State<App>,
    org: Org,
    Body(b): Body<NewIncident>,
) -> ApiResult<(StatusCode, Json<Incident>)> {
    org.require(Scope::IncidentsWrite)?;
    let title = text("title", &b.title, 255)?;
    let message = text("message", &b.message, MAX_MESSAGE)?;
    own_targets(&app, &org.id, &b.monitor_ids, &b.status_page_ids).await?;
    let now = now_ms();
    let started_at = b.started_at.unwrap_or(now);
    if started_at > now + 60_000 {
        return Err(Error::field("started_at", "cannot be in the future").into());
    }
    let i = incidents::create(
        &app,
        &org.id,
        incidents::NewIncident {
            title: &title,
            status: b.status,
            severity: b.severity,
            message: &message,
            cause: "",
            origin: "manual",
            author: &org.auth.user.name,
            monitor_ids: &b.monitor_ids,
            page_ids: &b.status_page_ids,
            started_at,
            open_key: None,
            notify_subscribers: b.notify_subscribers,
        },
    )
    .await?;
    org.audit(&app.db, "incident.created", &i.id, json!({ "title": title })).await?;
    Ok((StatusCode::CREATED, Json(i)))
}

#[derive(Deserialize)]
pub struct UpdateIncident {
    title: Option<String>,
    severity: Option<IncidentSeverity>,
    cause: Option<String>,
    monitor_ids: Option<Vec<String>>,
    status_page_ids: Option<Vec<String>>,
}

pub async fn update(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Body(b): Body<UpdateIncident>,
) -> ApiResult<Json<Incident>> {
    org.require(Scope::IncidentsWrite)?;
    let i = incidents::get(&app, &org.id, &id).await?;
    let title = text("title", &b.title.unwrap_or(i.title), 255)?;
    let monitors = b.monitor_ids.unwrap_or(i.monitor_ids);
    let pages = b.status_page_ids.unwrap_or(i.status_page_ids);
    own_targets(&app, &org.id, &monitors, &pages).await?;
    app.db
        .exec(
            "UPDATE incidents SET title = ?, severity = ?, cause = ?, monitor_ids = ?, page_ids = ? WHERE org_id = ? AND id = ?",
            params![
                title,
                b.severity.unwrap_or(i.severity).as_str(),
                clip(&b.cause.unwrap_or(i.cause), 1000),
                json(&monitors),
                json(&pages),
                &org.id,
                &id
            ],
        )
        .await?;
    org.audit(&app.db, "incident.updated", &id, Value::Null).await?;
    app.pages.invalidate_org(&org.id);
    app.changed(&org.id, "incidents", Some(&id));
    Ok(Json(incidents::get(&app, &org.id, &id).await?))
}

pub async fn delete(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    org.require(Scope::IncidentsWrite)?;
    let i = incidents::get(&app, &org.id, &id).await?;
    let mut tx = app.db.begin().await?;
    tx.exec("DELETE FROM incident_updates WHERE incident_id = ?", params![&id]).await?;
    tx.exec("DELETE FROM incidents WHERE org_id = ? AND id = ?", params![&org.id, &id]).await?;
    tx.commit().await?;
    outbox::cancel(&app, &org.id, &format!("incident:{id}"), None).await?;
    org.audit(&app.db, "incident.deleted", &id, json!({ "title": i.title })).await?;
    app.pages.invalidate_org(&org.id);
    app.changed(&org.id, "incidents", Some(&id));
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct NewUpdate {
    status: IncidentStatus,
    message: String,
    #[serde(default = "yes")]
    public: bool,
    #[serde(default)]
    notify_subscribers: bool,
}

fn yes() -> bool {
    true
}

pub async fn add_update(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Body(b): Body<NewUpdate>,
) -> ApiResult<(StatusCode, Json<Incident>)> {
    org.require(Scope::IncidentsWrite)?;
    let message = text("message", &b.message, MAX_MESSAGE)?;
    let i = incidents::update(
        &app,
        &org.id,
        &id,
        incidents::NewUpdate {
            status: b.status,
            message: &message,
            public: b.public,
            author: &org.auth.user.name,
            notify_subscribers: b.notify_subscribers,
        },
    )
    .await?;
    org.audit(&app.db, "incident.status_posted", &id, json!({ "status": b.status, "public": b.public }))
        .await?;
    Ok((StatusCode::CREATED, Json(i)))
}

pub async fn acknowledge(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<Json<Incident>> {
    org.require(Scope::IncidentsWrite)?;
    let i = incidents::acknowledge(&app, &org.id, &id, &org.auth.user.name).await?;
    org.audit(&app.db, "incident.acknowledged", &id, Value::Null).await?;
    Ok(Json(i))
}

pub async fn list_maintenance(
    State(app): State<App>,
    org: Org,
    Query(paging): Query<Paging>,
) -> ApiResult<Json<Page<Maintenance>>> {
    org.require(Scope::IncidentsRead)?;
    let (mut tail, mut args) = ("WHERE org_id = ?".to_owned(), params![&org.id]);
    if let Some((at, id)) = paging.cursor.as_deref().and_then(|c| c.split_once(':')) {
        let at: i64 = at.parse().map_err(|_| Error::field("cursor", "is not valid"))?;
        tail.push_str(" AND (starts_at < ? OR (starts_at = ? AND id < ?))");
        args.extend(params![at, at, id]);
    }
    tail.push_str(" ORDER BY starts_at DESC, id DESC LIMIT ?");
    args.push((paging.limit() + 1).into());
    let rows = maintenance::query(&app, &tail, args).await?;
    Ok(Json(paging.page(rows, |m| format!("{}:{}", m.starts_at, m.id))))
}

pub async fn show_maintenance(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<Json<Maintenance>> {
    org.require(Scope::IncidentsRead)?;
    Ok(Json(maintenance::get(&app, &org.id, &id).await?))
}

#[derive(Deserialize)]
pub struct MaintenanceBody {
    title: Option<String>,
    description: Option<String>,
    starts_at: Option<Millis>,
    ends_at: Option<Millis>,
    recurrence: Option<String>,
    timezone: Option<String>,
    monitor_ids: Option<Vec<String>>,
    status_page_ids: Option<Vec<String>>,
    notify_subscribers: Option<bool>,
    status: Option<MaintenanceStatus>,
}

async fn validate_maintenance(app: &App, org: &str, m: &mut Maintenance) -> Result<()> {
    m.title = text("title", &m.title, 255)?;
    if m.description.chars().count() > MAX_MESSAGE {
        return Err(Error::field("description", "is too long"));
    }
    // Outside this range (until the year 9999) dates cannot be shown.
    for (field, at) in [("starts_at", m.starts_at), ("ends_at", m.ends_at)] {
        if !(0..253_402_300_800_000).contains(&at) {
            return Err(Error::field(field, "is out of range"));
        }
    }
    if m.ends_at <= m.starts_at {
        return Err(Error::field("ends_at", "must be after the start"));
    }
    if m.ends_at - m.starts_at > 366 * 86_400_000 {
        return Err(Error::field("ends_at", "must be within a year of the start"));
    }
    if !["none", "daily", "weekly", "monthly"].contains(&m.recurrence.as_str()) {
        return Err(Error::field("recurrence", "must be none, daily, weekly or monthly"));
    }
    if m.recurrence == "daily" && m.ends_at - m.starts_at >= 86_400_000 {
        return Err(Error::field("ends_at", "a daily window must be shorter than a day"));
    }
    monitorly_engine::time::timezone(&m.timezone)?;
    own_targets(app, org, &m.monitor_ids, &m.status_page_ids).await
}

pub async fn create_maintenance(
    State(app): State<App>,
    org: Org,
    Body(b): Body<MaintenanceBody>,
) -> ApiResult<(StatusCode, Json<Maintenance>)> {
    org.require(Scope::IncidentsWrite)?;
    let mut m = Maintenance {
        id: new_id("mnt"),
        title: b.title.unwrap_or_default(),
        description: b.description.unwrap_or_default(),
        status: MaintenanceStatus::Scheduled,
        starts_at: b.starts_at.ok_or_else(|| Error::field("starts_at", "is required"))?,
        ends_at: b.ends_at.ok_or_else(|| Error::field("ends_at", "is required"))?,
        recurrence: b.recurrence.unwrap_or_else(|| "none".into()),
        timezone: b.timezone.unwrap_or_else(|| "UTC".into()),
        planned: (0, 0),
        repeat_day: 1,
        origin: "manual".into(),
        monitor_ids: b.monitor_ids.unwrap_or_default(),
        status_page_ids: b.status_page_ids.unwrap_or_default(),
        notify_subscribers: b.notify_subscribers.unwrap_or(false),
        created_at: now_ms(),
    };
    validate_maintenance(&app, &org.id, &mut m).await?;
    m.planned = (m.starts_at, m.ends_at);
    m.repeat_day = monitorly_engine::time::month_day(m.starts_at, &m.timezone);
    if m.ends_at <= now_ms() {
        return Err(Error::field("ends_at", "must be in the future").into());
    }
    maintenance::insert(&app, &org.id, &m).await?;
    if m.starts_at > now_ms() {
        maintenance::announce(&app, &org.id, &m, EventKind::MaintenanceScheduled).await?;
    }
    org.audit(&app.db, "maintenance.created", &m.id, json!({ "title": m.title })).await?;
    app.changed(&org.id, "maintenance", Some(&m.id));
    Ok((StatusCode::CREATED, Json(m)))
}

pub async fn update_maintenance(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Body(b): Body<MaintenanceBody>,
) -> ApiResult<Json<Maintenance>> {
    org.require(Scope::IncidentsWrite)?;
    let mut m = maintenance::get(&app, &org.id, &id).await?;
    let before = m.status;
    m.title = b.title.unwrap_or(m.title);
    m.description = b.description.unwrap_or(m.description);
    let window = (m.starts_at, m.ends_at, m.recurrence.clone(), m.timezone.clone());
    m.starts_at = b.starts_at.unwrap_or(m.starts_at);
    m.ends_at = b.ends_at.unwrap_or(m.ends_at);
    m.recurrence = b.recurrence.unwrap_or(m.recurrence);
    m.timezone = b.timezone.unwrap_or(m.timezone);
    let replanned = window != (m.starts_at, m.ends_at, m.recurrence.clone(), m.timezone.clone());
    if replanned {
        m.planned = (m.starts_at, m.ends_at);
    }
    m.monitor_ids = b.monitor_ids.unwrap_or(m.monitor_ids);
    m.status_page_ids = b.status_page_ids.unwrap_or(m.status_page_ids);
    m.notify_subscribers = b.notify_subscribers.unwrap_or(m.notify_subscribers);
    let now = now_ms();
    if let Some(s) = b.status.filter(|s| *s != before) {
        use MaintenanceStatus as S;
        match (before, s) {
            (S::Scheduled, S::InProgress) => m.starts_at = m.starts_at.min(now),
            (S::Scheduled | S::InProgress, S::Completed) => {
                m.starts_at = m.starts_at.min(now - 1);
                m.ends_at = now;
            }
            (S::Scheduled | S::InProgress, S::Cancelled) => {}
            (S::InProgress, S::Scheduled) => {
                return Err(Error::Conflict(
                    "this maintenance has already started; move its start to plan it again".into(),
                )
                .into());
            }
            _ => return Err(Error::Conflict("this maintenance is already over".into()).into()),
        }
        // Starting and completing go through the clock, which announces them and plans repeats.
        if s == S::Cancelled {
            m.status = s;
        }
    } else if matches!(before, MaintenanceStatus::Completed | MaintenanceStatus::Cancelled) {
        return Err(Error::Conflict("this maintenance is already over".into()).into());
    } else if m.status == MaintenanceStatus::InProgress && m.starts_at > now {
        m.status = MaintenanceStatus::Scheduled;
    }
    validate_maintenance(&app, &org.id, &mut m).await?;
    if replanned {
        m.repeat_day = monitorly_engine::time::month_day(m.planned.0, &m.timezone);
    }
    app.db
        .exec(
            "UPDATE maintenance SET title = ?, description = ?, status = ?, starts_at = ?, ends_at = ?, recurrence = ?, timezone = ?, planned_start = ?, \
             planned_end = ?, repeat_day = ?, monitor_ids = ?, page_ids = ?, notify_subscribers = ? WHERE org_id = ? AND id = ?",
            params![
                &m.title,
                &m.description,
                m.status.as_str(),
                m.starts_at,
                m.ends_at,
                &m.recurrence,
                &m.timezone,
                m.planned.0,
                m.planned.1,
                m.repeat_day,
                json(&m.monitor_ids),
                json(&m.status_page_ids),
                m.notify_subscribers,
                &org.id,
                &id
            ],
        )
        .await?;
    app.maintenance.notify_one();
    app.pages.invalidate_org(&org.id);
    app.changed(&org.id, "maintenance", Some(&id));
    org.audit(&app.db, "maintenance.updated", &id, json!({ "status": m.status })).await?;
    Ok(Json(m))
}

pub async fn delete_maintenance(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    org.require(Scope::IncidentsWrite)?;
    let m = maintenance::get(&app, &org.id, &id).await?;
    app.db.exec("DELETE FROM maintenance WHERE org_id = ? AND id = ?", params![&org.id, &id]).await?;
    app.maintenance.notify_one();
    app.pages.invalidate_org(&org.id);
    app.changed(&org.id, "maintenance", Some(&id));
    org.audit(&app.db, "maintenance.deleted", &id, json!({ "title": m.title })).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Used by the organisation overview.
pub async fn active(app: &App, org: &str) -> Result<Vec<Incident>> {
    incidents::query(
        app,
        "WHERE org_id = ? AND resolved_at IS NULL ORDER BY started_at DESC LIMIT 50",
        params![org],
    )
    .await
}
