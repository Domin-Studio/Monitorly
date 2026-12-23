//! Starts and ends planned maintenance on time.

use std::{collections::HashSet, time::Duration};

use monitorly_core::{
    Error, Result,
    event::{Event, EventKind},
    model::{Maintenance, MaintenanceStatus},
    new_id, now_ms,
};
use monitorly_db::{Param, Row, json, params};
use monitorly_engine::time;

use super::{engine, incidents};
use crate::state::App;

fn row(r: &Row) -> Result<Maintenance> {
    Ok(Maintenance {
        id: r.text("id")?,
        title: r.text("title")?,
        description: r.text("description")?,
        status: MaintenanceStatus::parse(&r.text("status")?).unwrap_or(MaintenanceStatus::Scheduled),
        starts_at: r.int("starts_at")?,
        ends_at: r.int("ends_at")?,
        recurrence: r.text("recurrence")?,
        timezone: r.text("timezone")?,
        planned: (r.int("planned_start")?, r.int("planned_end")?),
        repeat_day: r.int("repeat_day")?,
        origin: r.text("origin")?,
        monitor_ids: r.json("monitor_ids")?,
        status_page_ids: r.json("page_ids")?,
        notify_subscribers: r.bool("notify_subscribers")?,
        created_at: r.int("created_at")?,
    })
}

pub async fn query(app: &App, tail: &str, args: Vec<Param>) -> Result<Vec<Maintenance>> {
    app.db.all(&format!("SELECT * FROM maintenance {tail}"), args, row).await
}

pub async fn get(app: &App, org: &str, id: &str) -> Result<Maintenance> {
    query(app, "WHERE org_id = ? AND id = ?", params![org, id])
        .await?
        .pop()
        .ok_or(Error::NotFound("maintenance"))
}

pub async fn insert(app: &App, org: &str, m: &Maintenance) -> Result<()> {
    app.db
        .exec(
            "INSERT INTO maintenance (id, org_id, title, description, status, starts_at, ends_at, recurrence, timezone, planned_start, \
             planned_end, repeat_day, origin, monitor_ids, page_ids, notify_subscribers, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                &m.id,
                org,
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
                &m.origin,
                json(&m.monitor_ids),
                json(&m.status_page_ids),
                m.notify_subscribers,
                m.created_at
            ],
        )
        .await?;
    app.maintenance.notify_one();
    Ok(())
}

pub async fn announce(app: &App, org: &str, m: &Maintenance, kind: EventKind) -> Result<()> {
    let mut e = Event::new(kind, org, &format!("maintenance:{}", m.id), m.title.clone());
    e.message = m.description.clone();
    e.url = Some(app.link("/incidents/maintenance"));
    e.data = serde_json::json!({ "starts_at": m.starts_at, "ends_at": m.ends_at, "monitor_ids": m.monitor_ids, "origin": m.origin });
    app.emit(e).await;
    app.pages.invalidate_org(org);
    app.changed(org, "maintenance", Some(&m.id));
    if m.notify_subscribers {
        let status = match kind {
            EventKind::MaintenanceStarted => "in_progress",
            EventKind::MaintenanceCompleted => "completed",
            _ => "scheduled",
        };
        for page in &m.status_page_ids {
            incidents::subscribers(app, page, &m.title, status, &m.description).await?;
        }
    }
    Ok(())
}

pub async fn run(app: App) {
    let mut previous = HashSet::new();
    loop {
        match tick(&app).await {
            Ok(active) => {
                // The first pass also corrects a status left over from before a restart.
                if active != previous || previous.is_empty() {
                    engine::set_maintenance(&app, &active).await;
                    previous = active;
                }
            }
            Err(e) => tracing::warn!(error = %e, "maintenance schedule could not be read"),
        }
        tokio::select! {
            () = tokio::time::sleep(Duration::from_secs(10)) => {}
            () = app.maintenance.notified() => {}
            () = app.shutdown.cancelled() => return,
        }
    }
}

async fn tick(app: &App) -> Result<HashSet<String>> {
    let now = now_ms();
    let open = app
        .db
        .all(
            "SELECT * FROM maintenance WHERE status IN ('scheduled', 'in_progress') AND starts_at <= ?",
            params![now],
            |r| Ok((r.text("org_id")?, row(r)?)),
        )
        .await?;
    let mut active = HashSet::new();
    for (org, mut m) in open {
        if m.ends_at <= now {
            let n = app
                .db
                .exec(
                    "UPDATE maintenance SET status = 'completed' WHERE id = ? AND status IN ('scheduled', 'in_progress')",
                    params![&m.id],
                )
                .await?;
            if n == 0 {
                continue;
            }
            announce(app, &org, &m, EventKind::MaintenanceCompleted).await?;
            repeat(app, &org, &m).await?;
            continue;
        }
        if m.status == MaintenanceStatus::Scheduled {
            app.db.exec("UPDATE maintenance SET status = 'in_progress' WHERE id = ?", params![&m.id]).await?;
            m.status = MaintenanceStatus::InProgress;
            announce(app, &org, &m, EventKind::MaintenanceStarted).await?;
        }
        active.extend(m.monitor_ids);
    }
    Ok(active)
}

async fn repeat(app: &App, org: &str, m: &Maintenance) -> Result<()> {
    let (mut start, end) = m.planned;
    let length = end - start;
    // Catches up when the server was off for several occurrences.
    while let Some(next) = time::next_occurrence(start, &m.recurrence, &m.timezone, m.repeat_day) {
        start = next;
        let end = start + length;
        if end > now_ms() {
            let next = Maintenance {
                id: new_id("mnt"),
                status: MaintenanceStatus::Scheduled,
                starts_at: start,
                ends_at: end,
                planned: (start, end),
                created_at: now_ms(),
                ..m.clone()
            };
            return insert(app, org, &next).await;
        }
    }
    Ok(())
}
