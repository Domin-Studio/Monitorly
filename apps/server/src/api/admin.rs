//! Instance administration.

use std::sync::atomic::Ordering;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use monitorly_core::{
    Error, MASK, Result,
    model::{Page, User},
};
use monitorly_db::params;
use monitorly_notifications::{Mailer, SmtpConfig, email_templates};
use serde::Deserialize;
use serde_json::{Value, json};

use super::account::normalise_email;
use crate::{
    auth::Auth,
    http::{ApiResult, Body, Paging, Query},
    repo::{self, Audit},
    settings::InstanceSettings,
    state::App,
};

pub async fn settings(State(app): State<App>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.instance_admin()?;
    Ok(Json(app.settings().masked()))
}

pub async fn update_settings(
    State(app): State<App>,
    auth: Auth,
    Body(patch): Body<serde_json::Map<String, Value>>,
) -> ApiResult<Json<Value>> {
    auth.instance_admin()?;
    let old = app.settings();
    let mut v = serde_json::to_value(&*old).map_err(|e| Error::Internal(e.to_string()))?;
    let keys: Vec<String> = patch.keys().cloned().collect();
    for (k, x) in patch {
        if v.get(&k).is_none() {
            return Err(Error::field(&k, "is not a known setting").into());
        }
        v[k] = x;
    }
    let mut new: InstanceSettings =
        serde_json::from_value(v).map_err(|e| Error::field("settings", e.to_string()))?;
    new.public_url = new.public_url.trim().trim_end_matches('/').to_owned();
    if let Some(s) = new.smtp.as_mut().filter(|s| s.password == MASK) {
        let old = old.smtp.as_ref();
        if old.is_some_and(|o| o.host != s.host) {
            return Err(
                Error::field("smtp.password", "enter the password again because the server changed").into()
            );
        }
        s.password = old.map(|o| o.password.clone()).unwrap_or_default();
    }
    if let Some(s) = &new.smtp {
        Mailer::new(s)?;
    }
    app.update_settings(new).await?;
    Audit {
        org: None,
        actor: &auth.user.email,
        ip: &auth.ip,
        action: "settings.updated",
        target: "instance",
        details: json!({ "changed": keys }),
    }
    .write(&app.db)
    .await?;
    Ok(Json(app.settings().masked()))
}

pub async fn send_test_mail(smtp: &SmtpConfig, to: &str) -> Result<Value> {
    let to = normalise_email(to).map_err(|_| Error::field("to", "is not a valid e-mail address"))?;
    let (subject, text, html) = email_templates::test("Monitorly");
    Ok(match Mailer::new(smtp)?.send(&to, &subject, &text, &html, &[]).await {
        Ok(()) => {
            json!({ "ok": true, "message": format!("The test message to {to} was accepted by the mail server.") })
        }
        Err(e) => json!({ "ok": false, "message": e.message }),
    })
}

#[derive(Deserialize)]
pub struct TestMail {
    to: String,
}

pub async fn test_email(
    State(app): State<App>,
    auth: Auth,
    Body(b): Body<TestMail>,
) -> ApiResult<Json<Value>> {
    auth.instance_admin()?;
    app.limiter.check(&format!("mail-test:{}", auth.user.id), 10, std::time::Duration::from_secs(60))?;
    let s = app.settings();
    let smtp =
        s.smtp.as_ref().ok_or_else(|| Error::Conflict("save the mail server settings first".into()))?;
    Ok(Json(send_test_mail(smtp, &b.to).await?))
}

pub async fn users(
    State(app): State<App>,
    auth: Auth,
    Query(paging): Query<Paging>,
) -> ApiResult<Json<Page<User>>> {
    auth.instance_admin()?;
    let after = paging.cursor.clone().unwrap_or_default();
    let rows = app
        .db
        .all(
            "SELECT * FROM users WHERE id > ? ORDER BY id LIMIT ?",
            params![after, paging.limit() + 1],
            repo::user_row,
        )
        .await?;
    Ok(Json(paging.page(rows, |u| u.id.clone())))
}

#[derive(Deserialize)]
pub struct UpdateUser {
    disabled: Option<bool>,
    instance_admin: Option<bool>,
}

pub async fn update_user(
    State(app): State<App>,
    auth: Auth,
    Path(id): Path<String>,
    Body(b): Body<UpdateUser>,
) -> ApiResult<Json<User>> {
    auth.instance_admin()?;
    let u = repo::user(&app.db, &id).await.map_err(|_| Error::NotFound("user"))?;
    if id == auth.user.id {
        // Also guarantees that an active administrator always remains.
        return Err(Error::Conflict("you cannot change your own access".into()).into());
    }
    let disabled = b.disabled.unwrap_or(u.disabled);
    app.db
        .exec(
            "UPDATE users SET disabled = ?, instance_admin = ? WHERE id = ?",
            params![disabled, b.instance_admin.unwrap_or(u.instance_admin), &id],
        )
        .await?;
    if disabled {
        app.db.exec("DELETE FROM sessions WHERE user_id = ?", params![&id]).await?;
    }
    Audit {
        org: None,
        actor: &auth.user.email,
        ip: &auth.ip,
        action: "user.access_changed",
        target: &id,
        details: json!({ "disabled": b.disabled, "instance_admin": b.instance_admin }),
    }
    .write(&app.db)
    .await?;
    Ok(Json(repo::user(&app.db, &id).await?))
}

pub fn memory_bytes() -> u64 {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, get_current_pid};
    let Ok(pid) = get_current_pid() else { return 0 };
    let Ok(mut s) = System::new() else { return 0 };
    s.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        false,
        ProcessRefreshKind::nothing().with_memory(),
    );
    s.process(pid).map_or(0, |p| p.memory())
}

pub async fn system(State(app): State<App>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.instance_admin()?;
    let pending =
        app.db.count("SELECT COUNT(*) AS n FROM deliveries WHERE status = 'pending'", vec![]).await?;
    let memory = tokio::task::spawn_blocking(memory_bytes).await.unwrap_or(0);
    Ok(Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "uptime_secs": app.started.elapsed().as_secs(),
        "database": {
            "type": app.db.dialect().name(),
            "version": app.db.version().await.unwrap_or_default(),
            // Some servers do not let the user read the size.
            "size_bytes": app.db.size_bytes().await.ok(),
            "ok": app.db.ping().await.is_ok(),
        },
        "scheduler": {
            "monitors": app.engine.len(),
            "running": app.engine.running.load(Ordering::Relaxed),
            "queued": app.engine.waiting.load(Ordering::Relaxed),
            "lag_ms": app.engine.lag_ms.load(Ordering::Relaxed),
        },
        "writer_queue": app.writer.queued.load(Ordering::Relaxed),
        "deliveries_pending": pending,
        "agents_online": app.agents.online(),
        "memory_bytes": memory,
    })))
}

/// Leaves an unknown API path with a JSON answer instead of the dashboard page.
pub async fn unknown() -> (StatusCode, Json<Value>) {
    (
        StatusCode::NOT_FOUND,
        Json(json!({ "error": { "code": "not_found", "message": "There is no such API route" } })),
    )
}
