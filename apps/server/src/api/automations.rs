//! Automations and their inbound webhooks.

use std::time::Duration;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use monitorly_core::{
    Error, Result,
    model::{
        Automation, AutomationAction as Action, AutomationConfig, AutomationRun, AutomationTrigger, Page,
    },
    new_id, now_ms,
    permission::{Role, Scope},
};
use monitorly_db::{json, params};
use monitorly_security::token;
use serde::Deserialize;
use serde_json::{Value, json};

use super::orgs::valid_name;
use crate::{
    auth::Org,
    http::{ApiResult, Body, ClientIp, Paging, Query},
    repo,
    services::automations,
    state::App,
};

pub async fn list(State(app): State<App>, org: Org) -> ApiResult<Json<Page<Automation>>> {
    org.require(Scope::AutomationsRead)?;
    let list = app
        .db
        .all("SELECT * FROM automations WHERE org_id = ? ORDER BY id", params![&org.id], automations::row)
        .await?;
    Ok(Json(list.into()))
}

async fn get(app: &App, org: &str, id: &str) -> Result<Automation> {
    app.db
        .opt("SELECT * FROM automations WHERE org_id = ? AND id = ?", params![org, id], automations::row)
        .await?
        .ok_or(Error::NotFound("automation"))
}

pub async fn show(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<Json<Automation>> {
    org.require(Scope::AutomationsRead)?;
    Ok(Json(get(&app, &org.id, &id).await?))
}

fn looks_secret(header: &str) -> bool {
    let h = header.to_ascii_lowercase();
    ["authorization", "cookie", "token", "secret", "api-key", "apikey", "password", "auth-key"]
        .iter()
        .any(|k| h.contains(k))
}

/// Only administrators may let requests into the private network, or change an automation that can.
fn guard_private(org: &Org, c: &AutomationConfig) -> Result<()> {
    let private = c.actions.iter().any(|a| matches!(a, Action::Http { allow_private: true, .. }));
    if private && org.role < Role::Admin {
        return Err(Error::Forbidden(
            "only administrators can change automations that reach private addresses".into(),
        ));
    }
    Ok(())
}

async fn validate(app: &App, org: &str, c: &AutomationConfig) -> Result<()> {
    automations::validate(c)?;
    for a in &c.actions {
        match a {
            // Automations are readable by every member, so credentials belong in the vault.
            Action::Http { headers, .. } => {
                if let Some(h) = headers
                    .iter()
                    .find(|h| looks_secret(&h.name) && !h.value.is_empty() && !h.value.contains("{{secret:"))
                {
                    return Err(Error::field(
                        "headers",
                        format!(
                            "store the value of `{}` in the vault and enter {{{{secret:NAME}}}} here",
                            h.name
                        ),
                    ));
                }
            }
            Action::Notify { channel_id, .. } => {
                let n = app
                    .db
                    .count(
                        "SELECT COUNT(*) AS n FROM channels WHERE org_id = ? AND id = ?",
                        params![org, channel_id],
                    )
                    .await?;
                if n == 0 {
                    return Err(Error::field("channel_id", "is not a known channel"));
                }
            }
            Action::PauseMonitors { monitor_ids }
            | Action::ResumeMonitors { monitor_ids }
            | Action::RunChecks { monitor_ids }
            | Action::StartMaintenance { monitor_ids, .. } => {
                if monitor_ids.is_empty() {
                    return Err(Error::field("monitor_ids", "select at least one monitor"));
                }
                repo::own_monitors(&app.db, org, monitor_ids)
                    .await
                    .map_err(|_| Error::field("monitor_ids", "contains an unknown monitor"))?;
            }
            Action::Plugin { plugin_id, action, input } => {
                let schema = app
                    .plugins
                    .config_schema(plugin_id, "action.run", Some(action))
                    .ok_or_else(|| Error::field("action", "is not offered by an installed plugin"))?;
                let plain = monitorly_plugins::schema::password_fields(&schema)
                    .into_iter()
                    .find(|f| input[f].as_str().is_some_and(|v| !v.is_empty() && !v.contains("{{secret:")));
                if let Some(f) = plain {
                    return Err(Error::field(
                        &f,
                        "store this value in the vault and enter {{secret:NAME}} here",
                    ));
                }
            }
            Action::CreateIncident { .. } | Action::ResolveIncident { .. } => {}
        }
    }
    Ok(())
}

fn answer(app: &App, a: &Automation, hook: Option<String>) -> Json<Value> {
    let mut body = json!({ "automation": a });
    if let Some(t) = hook {
        body["webhook_url"] = app.link(&format!("/api/v1/hooks/{t}")).into();
    }
    Json(body)
}

#[derive(Deserialize)]
pub struct AutomationBody {
    name: Option<String>,
    enabled: Option<bool>,
    config: Option<AutomationConfig>,
    /// Replaces the webhook address; the old one stops working.
    #[serde(default)]
    rotate_webhook: bool,
}

pub async fn create(
    State(app): State<App>,
    org: Org,
    Body(b): Body<AutomationBody>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    org.require(Scope::AutomationsWrite)?;
    let config = b.config.ok_or_else(|| Error::field("config", "is required"))?;
    guard_private(&org, &config)?;
    validate(&app, &org.id, &config).await?;
    let hook = (config.trigger == AutomationTrigger::Webhook).then(|| token::generate("mah"));
    let a = Automation {
        id: new_id("aut"),
        name: valid_name(&b.name.unwrap_or_default(), 120)?,
        enabled: b.enabled.unwrap_or(true),
        config,
        last_run_at: None,
        created_at: now_ms(),
    };
    app.db
        .exec(
            "INSERT INTO automations (id, org_id, name, enabled, config, hook_hash, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
            params![&a.id, &org.id, &a.name, a.enabled, json(&a.config), hook.as_ref().map(|h| h.hash.clone()), a.created_at],
        )
        .await?;
    org.audit(&app.db, "automation.created", &a.id, json!({ "name": a.name })).await?;
    app.changed(&org.id, "automations", Some(&a.id));
    Ok((StatusCode::CREATED, answer(&app, &a, hook.map(|h| h.plain))))
}

pub async fn update(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Body(b): Body<AutomationBody>,
) -> ApiResult<Json<Value>> {
    org.require(Scope::AutomationsWrite)?;
    let mut a = get(&app, &org.id, &id).await?;
    let was_hook = a.config.trigger == AutomationTrigger::Webhook;
    a.name = valid_name(&b.name.unwrap_or(a.name), 120)?;
    a.enabled = b.enabled.unwrap_or(a.enabled);
    if let Some(c) = b.config {
        guard_private(&org, &a.config)?;
        guard_private(&org, &c)?;
        validate(&app, &org.id, &c).await?;
        a.config = c;
    }
    let is_hook = a.config.trigger == AutomationTrigger::Webhook;
    let hook = (is_hook && (!was_hook || b.rotate_webhook)).then(|| token::generate("mah"));
    app.db
        .exec(
            "UPDATE automations SET name = ?, enabled = ?, config = ? WHERE id = ?",
            params![&a.name, a.enabled, json(&a.config), &id],
        )
        .await?;
    if hook.is_some() || !is_hook {
        let hash = hook.as_ref().map(|h| h.hash.clone());
        app.db.exec("UPDATE automations SET hook_hash = ? WHERE id = ?", params![hash, &id]).await?;
    }
    org.audit(&app.db, "automation.updated", &id, Value::Null).await?;
    app.changed(&org.id, "automations", Some(&id));
    Ok(answer(&app, &a, hook.map(|h| h.plain)))
}

pub async fn delete(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    org.require(Scope::AutomationsWrite)?;
    let a = get(&app, &org.id, &id).await?;
    app.db.exec("DELETE FROM automation_runs WHERE automation_id = ?", params![&id]).await?;
    app.db.exec("DELETE FROM automations WHERE id = ?", params![&id]).await?;
    org.audit(&app.db, "automation.deleted", &id, json!({ "name": a.name })).await?;
    app.changed(&org.id, "automations", Some(&id));
    Ok(StatusCode::NO_CONTENT)
}

pub async fn run(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    org.require(Scope::AutomationsWrite)?;
    let a = get(&app, &org.id, &id).await?;
    app.limiter.check(&format!("run:{id}"), 10, Duration::from_secs(60))?;
    let event = json!({
        "kind": "manual", "at": now_ms(), "org_id": org.id, "title": a.name, "message": "", "subject": format!("automation:{id}"),
        "data": { "origin": "automation" },
    });
    org.audit(&app.db, "automation.run", &id, Value::Null).await?;
    let (app2, who) = (app.clone(), format!("manual run by {}", org.auth.user.name));
    app.spawn(async move { automations::execute(&app2, &org.id, &a, &event, &who).await });
    Ok(StatusCode::ACCEPTED)
}

pub async fn runs(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Query(paging): Query<Paging>,
) -> ApiResult<Json<Page<AutomationRun>>> {
    org.require(Scope::AutomationsRead)?;
    get(&app, &org.id, &id).await?;
    let (mut sql, mut args) =
        ("SELECT * FROM automation_runs WHERE automation_id = ?".to_owned(), params![&id]);
    if let Some(c) = &paging.cursor {
        sql.push_str(" AND id < ?");
        args.push(c.into());
    }
    sql.push_str(" ORDER BY id DESC LIMIT ?");
    args.push((paging.limit() + 1).into());
    let rows = app
        .db
        .all(&sql, args, |r| {
            Ok(AutomationRun {
                id: r.text("id")?,
                automation_id: r.text("automation_id")?,
                at: r.int("at")?,
                success: r.bool("success")?,
                trigger: r.text("cause")?,
                steps: r.json("steps")?,
            })
        })
        .await?;
    Ok(Json(paging.page(rows, |r| r.id.clone())))
}

/// Runs an automation from another system. The body is available as `{{event.data.…}}`.
pub async fn hook(
    State(app): State<App>,
    Path(t): Path<String>,
    ip: ClientIp,
    body: axum::body::Bytes,
) -> ApiResult<StatusCode> {
    app.limiter.check(&format!("hook:{ip}"), 60, Duration::from_secs(60))?;
    let (org, a) = app
        .db
        .opt("SELECT * FROM automations WHERE hook_hash = ? AND enabled = 1", params![token::hash(&t)], |r| {
            Ok((r.text("org_id")?, automations::row(r)?))
        })
        .await?
        .ok_or(Error::NotFound("webhook"))?;
    app.limiter.check(&format!("run:{}", a.id), 30, Duration::from_secs(60))?;
    let data: Value = serde_json::from_slice(&body).unwrap_or_else(|_| {
        if body.is_empty() { Value::Null } else { String::from_utf8_lossy(&body).into_owned().into() }
    });
    let event = json!({
        "kind": "webhook", "at": now_ms(), "org_id": org, "title": a.name, "message": "", "subject": format!("automation:{}", a.id), "data": data,
    });
    let holds = a
        .config
        .conditions
        .iter()
        .all(|c| monitorly_engine::template::condition(&event, &c.field, c.op, &c.value));
    if holds {
        let app2 = app.clone();
        app.spawn(async move { automations::execute(&app2, &org, &a, &event, "webhook").await });
    }
    Ok(StatusCode::ACCEPTED)
}
