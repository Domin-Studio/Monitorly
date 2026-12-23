//! Automations: triggers, conditions and actions.

use std::{collections::HashMap, sync::Mutex, time::Duration};

use monitorly_core::{
    Error, Millis, Result,
    event::{Event, EventKind},
    model::{
        Automation, AutomationAction as Action, AutomationConfig, AutomationTrigger, IncidentStatus,
        Maintenance, MaintenanceStatus,
    },
    new_id, now_ms,
};
use monitorly_db::{Row, clip, json, params};
use monitorly_engine::{template, time};
use monitorly_notifications::Message;
use serde_json::{Value, json};

use super::{engine, incidents, maintenance, outbox, secrets};
use crate::{repo, state::App};

pub fn row(r: &Row) -> Result<Automation> {
    Ok(Automation {
        id: r.text("id")?,
        name: r.text("name")?,
        enabled: r.bool("enabled")?,
        config: r.json("config")?,
        last_run_at: r.opt_int("last_run_at")?,
        created_at: r.int("created_at")?,
    })
}

pub fn validate(c: &AutomationConfig) -> Result<()> {
    match &c.trigger {
        AutomationTrigger::Event { events } if events.is_empty() => {
            return Err(Error::field("trigger", "select at least one event"));
        }
        AutomationTrigger::Schedule { cron, timezone } => drop(time::next_cron(cron, timezone, now_ms())?),
        _ => {}
    }
    if c.actions.is_empty() || c.actions.len() > 20 {
        return Err(Error::field("actions", "must contain between 1 and 20 actions"));
    }
    for a in &c.actions {
        if let Action::Http { method, url, .. } = a {
            if method.parse::<reqwest::Method>().is_err() {
                return Err(Error::field("method", "is not supported"));
            }
            if !url.contains("{{") && url::Url::parse(url).is_err() {
                return Err(Error::field("url", "is not a valid URL"));
            }
        }
    }
    Ok(())
}

pub async fn on_event(app: &App, event: &Event) -> Result<()> {
    // Events caused by an automation never trigger another one, which rules out loops.
    if event.data.get("origin").and_then(Value::as_str) == Some("automation") {
        return Ok(());
    }
    let list = app
        .db
        .all("SELECT * FROM automations WHERE org_id = ? AND enabled = 1", params![&event.org_id], row)
        .await?;
    let body = serde_json::to_value(event).unwrap_or_default();
    for a in list {
        let AutomationTrigger::Event { events } = &a.config.trigger else { continue };
        if !events.contains(&event.kind) {
            continue;
        }
        if !a.config.conditions.iter().all(|c| template::condition(&body, &c.field, c.op, &c.value)) {
            continue;
        }
        if !cooled_down(&a, &event.subject) {
            continue;
        }
        let (app2, org, body) = (app.clone(), event.org_id.clone(), body.clone());
        let trigger = event.kind.as_str();
        // Actions call other systems; the pipeline must not wait for them.
        app.spawn(async move { execute(&app2, &org, &a, &body, &trigger).await });
    }
    Ok(())
}

fn cooled_down(a: &Automation, subject: &str) -> bool {
    static LAST: Mutex<Option<HashMap<String, Millis>>> = Mutex::new(None);
    if a.config.cooldown_secs == 0 {
        return true;
    }
    let mut guard = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_default();
    let now = now_ms();
    map.retain(|_, until| *until > now);
    let key = format!("{}|{subject}", a.id);
    if map.contains_key(&key) {
        return false;
    }
    map.insert(key, now + Millis::from(a.config.cooldown_secs) * 1000);
    true
}

/// Fires scheduled automations.
pub async fn run_schedule(app: App) {
    let mut from = now_ms();
    loop {
        tokio::select! {
            () = tokio::time::sleep(Duration::from_secs(15)) => {}
            () = app.shutdown.cancelled() => return,
        }
        let to = now_ms();
        let list = app
            .db
            .all("SELECT * FROM automations WHERE enabled = 1", vec![], |r| Ok((r.text("org_id")?, row(r)?)))
            .await;
        // Keeping `from` on failure means a short database outage delays runs but loses none.
        let Ok(list) = list else { continue };
        for (org, a) in list {
            let AutomationTrigger::Schedule { cron, timezone } = &a.config.trigger else { continue };
            if time::next_cron(cron, timezone, from).is_ok_and(|t| t <= to) {
                let event = json!({ "kind": "schedule", "at": to, "org_id": org, "title": a.name, "subject": format!("automation:{}", a.id) });
                let app2 = app.clone();
                app.spawn(async move { execute(&app2, &org, &a, &event, "schedule").await });
            }
        }
        from = to;
    }
}

/// Runs all actions in order and records the outcome. A failed action does not stop later ones.
pub async fn execute(app: &App, org: &str, a: &Automation, event: &Value, trigger: &str) {
    let mut steps = Vec::new();
    let mut success = true;
    for action in &a.config.actions {
        let kind = serde_json::to_value(action)
            .ok()
            .and_then(|v| v["kind"].as_str().map(str::to_owned))
            .unwrap_or_default();
        let result =
            tokio::time::timeout(Duration::from_secs(60), run_action(app, org, a, action, event)).await;
        let (ok, message) = match result {
            Ok(Ok(m)) => (true, m),
            Ok(Err(e)) => (false, e.to_string()),
            Err(_) => (false, "timed out".into()),
        };
        success &= ok;
        steps.push(json!({ "kind": kind, "ok": ok, "message": clip(&message, 500) }));
    }
    let now = now_ms();
    let stored = async {
        app.db
            .exec(
                "INSERT INTO automation_runs (id, automation_id, at, success, cause, steps) VALUES (?, ?, ?, ?, ?, ?)",
                params![new_id("run"), &a.id, now, success, clip(trigger, 300), json_text(&steps)],
            )
            .await?;
        app.db.exec("UPDATE automations SET last_run_at = ? WHERE id = ?", params![now, &a.id]).await
    };
    if let Err(e) = stored.await {
        tracing::warn!(error = %e, automation = %a.id, "automation run could not be recorded");
    }
    app.changed(org, "automations", Some(&a.id));
}

fn json_text(v: &[Value]) -> String {
    json(v)
}

async fn run_action(app: &App, org: &str, a: &Automation, action: &Action, event: &Value) -> Result<String> {
    let fill = |s: &str| template::render_event(s, event, false);
    match action {
        Action::Http { method, url, headers, body, allow_private } => {
            let is_json = headers
                .iter()
                .all(|h| !h.name.eq_ignore_ascii_case("content-type") || h.value.contains("json"));
            // Event values are filled in first; secrets last, so an event cannot smuggle in a
            // secret reference of its own: `resolve` works on the author's template only.
            let mut request = json!({ "url": url, "headers": headers, "body": body });
            let redactor = secrets::resolve(app, org, &mut request).await?;
            let text = |k: &str| request[k].as_str().unwrap_or_default().to_owned();
            let url: url::Url =
                fill(&text("url")).parse().map_err(|_| Error::invalid("the URL is not valid"))?;
            let policy = app.settings().policy(*allow_private);
            policy.check_url(&url).map_err(|e| Error::invalid(e.to_string()))?;
            let client = policy
                .http_client(0)
                .timeout(Duration::from_secs(20))
                .build()
                .map_err(|e| Error::Internal(e.to_string()))?;
            let method = method.parse().map_err(|_| Error::invalid("unsupported method"))?;
            let mut r =
                client.request(method, url).body(template::render_event(&text("body"), event, is_json));
            let mut typed = false;
            for h in request["headers"].as_array().into_iter().flatten() {
                let (n, v) =
                    (h["name"].as_str().unwrap_or_default(), h["value"].as_str().unwrap_or_default());
                typed |= n.eq_ignore_ascii_case("content-type");
                r = r.header(n, fill(v));
            }
            if !typed && !body.is_empty() {
                r = r.header("content-type", "application/json");
            }
            let status = r
                .send()
                .await
                .map_err(|e| Error::invalid(redactor.text(&format!("request failed: {}", e.without_url()))))?
                .status();
            if status.is_success() {
                Ok(format!("HTTP {status}"))
            } else {
                Err(Error::invalid(format!("HTTP {status}")))
            }
        }
        Action::Notify { channel_id, title, message } => {
            let channel = app
                .db
                .opt(
                    "SELECT kind, config, allow_private FROM channels WHERE id = ? AND org_id = ?",
                    params![channel_id, org],
                    |r| Ok((r.text("kind")?, r.json::<Value>("config")?, r.bool("allow_private")?)),
                )
                .await?;
            let (kind, config, private) = channel.ok_or(Error::NotFound("channel"))?;
            let config = outbox::open_config(app, channel_id, &kind, config)?;
            let mut e = serde_json::from_value::<Event>(event.clone())
                .unwrap_or_else(|_| Event::new(EventKind::Test, org, &format!("automation:{}", a.id), ""));
            e.title = fill(title);
            e.message = fill(message);
            let m = Message { event: e, grouped: vec![], reminder: false, instance_name: "Monitorly".into() };
            outbox::send(app, &kind, &config, private, &m).await.map_err(|e| Error::invalid(e.message))?;
            Ok("Sent".into())
        }
        Action::CreateIncident { title, message, severity } => {
            let monitors: Vec<String> =
                event["monitor"]["id"].as_str().map(str::to_owned).into_iter().collect();
            let key = format!("automation:{}:{}", a.id, event["subject"].as_str().unwrap_or_default());
            let result = incidents::create(
                app,
                org,
                incidents::NewIncident {
                    title: &fill(title),
                    status: IncidentStatus::Investigating,
                    severity: *severity,
                    message: &fill(message),
                    cause: &format!("Automation: {}", a.name),
                    origin: "automation",
                    author: &a.name,
                    monitor_ids: &monitors,
                    page_ids: &[],
                    started_at: now_ms(),
                    open_key: Some(&clip(&key, 80)),
                    notify_subscribers: false,
                },
            )
            .await;
            match result {
                Ok(i) => Ok(format!("Created {}", i.id)),
                Err(Error::Conflict(_)) => Ok("An incident is already open".into()),
                Err(e) => Err(e),
            }
        }
        Action::ResolveIncident { message } => {
            let subject = event["subject"].as_str().unwrap_or_default();
            let monitor = event["monitor"]["id"].as_str().unwrap_or("-");
            let open = app
                .db
                .all(
                    "SELECT id FROM incidents WHERE org_id = ? AND resolved_at IS NULL AND (open_key = ? OR monitor_ids LIKE ?)",
                    params![org, subject, format!("%\"{monitor}\"%")],
                    |r| r.text("id"),
                )
                .await?;
            for id in &open {
                let update = incidents::NewUpdate {
                    status: IncidentStatus::Resolved,
                    message: &fill(message),
                    public: true,
                    author: &a.name,
                    notify_subscribers: false,
                };
                incidents::update(app, org, id, update).await?;
            }
            Ok(format!("Resolved {} incidents", open.len()))
        }
        Action::PauseMonitors { monitor_ids } | Action::ResumeMonitors { monitor_ids } => {
            let enabled = matches!(action, Action::ResumeMonitors { .. });
            for id in monitor_ids {
                set_enabled(app, org, id, enabled).await?;
            }
            Ok(format!("{} monitors", monitor_ids.len()))
        }
        Action::RunChecks { monitor_ids } => {
            repo::own_monitors(&app.db, org, monitor_ids).await?;
            futures_util::future::join_all(monitor_ids.iter().map(|id| engine::check_now(app, id))).await;
            Ok(format!("{} monitors", monitor_ids.len()))
        }
        Action::StartMaintenance { monitor_ids, title, duration_secs } => {
            repo::own_monitors(&app.db, org, monitor_ids).await?;
            let now = now_ms();
            let m = Maintenance {
                id: new_id("mnt"),
                title: clip(&fill(title), 255),
                description: format!("Started by the automation {}.", a.name),
                status: MaintenanceStatus::Scheduled,
                starts_at: now,
                ends_at: now + Millis::from(*duration_secs).max(60) * 1000,
                recurrence: "none".into(),
                timezone: "UTC".into(),
                planned: (now, now),
                repeat_day: 1,
                origin: "automation".into(),
                monitor_ids: monitor_ids.clone(),
                status_page_ids: vec![],
                notify_subscribers: false,
                created_at: now,
            };
            maintenance::insert(app, org, &m).await?;
            Ok(format!("Started {}", m.id))
        }
        Action::Plugin { plugin_id, action, input } => {
            let mut input = input.clone();
            let redactor = secrets::resolve(app, org, &mut input).await?;
            match app.plugins.action(plugin_id, action, &input, event).await {
                Ok(m) => Ok(redactor.text(&m)),
                Err(e) => Err(Error::invalid(redactor.text(&e.to_string()))),
            }
        }
    }
}

/// Pauses or resumes a monitor.
pub async fn set_enabled(
    app: &App,
    org: &str,
    id: &str,
    enabled: bool,
) -> Result<monitorly_core::model::Monitor> {
    app.db
        .exec(
            "UPDATE monitors SET enabled = ?, updated_at = ? WHERE org_id = ? AND id = ?",
            params![enabled, now_ms(), org, id],
        )
        .await?;
    let mut m = repo::monitor(&app.db, org, id).await?;
    engine::upsert(app, m.clone()).await;
    app.engine.refresh(&mut m);
    app.changed(org, "monitors", Some(id));
    Ok(m)
}
