//! Transactional and subscriber e-mail. Messages are queued in the outbox, encrypted because they
//! contain sign-in and unsubscribe links.

use monitorly_core::{Result, new_id, now_ms};
use monitorly_db::{clip, json, params};
use monitorly_notifications::{Mailer, SendError};
use serde::{Deserialize, Serialize};

use crate::state::App;

pub const CHANNEL: &str = "mail";
pub const CONTEXT: &str = "mail";

#[derive(Serialize, Deserialize)]
struct Queued {
    to: String,
    subject: String,
    text: String,
    html: String,
    unsubscribe: Option<String>,
}

/// Queues a rendered `(subject, text, html)` message. Does nothing when e-mail is not configured.
pub async fn queue(
    app: &App,
    to: &str,
    content: (String, String, String),
    unsubscribe: Option<String>,
) -> Result<()> {
    if app.settings().smtp.is_none() {
        tracing::debug!("e-mail is not configured; message skipped");
        return Ok(());
    }
    let (subject, text, html) = content;
    let title = clip(&subject, 300);
    let body =
        app.vault.encrypt(&json(&Queued { to: to.into(), subject, text, html, unsubscribe }), CONTEXT)?;
    let id = new_id("dlv");
    app.db
        .exec(
            "INSERT INTO deliveries (id, dedupe_key, org_id, channel_id, subject, event_kind, title, body, repeat_secs, group_secs, \
             status, attempts, created_at, not_before) VALUES (?, ?, '', ?, '', 'mail', ?, ?, 0, 0, 'pending', 0, ?, ?)",
            params![&id, &id, CHANNEL, title, body, now_ms(), now_ms()],
        )
        .await?;
    app.outbox.notify_one();
    Ok(())
}

pub(super) async fn send_queued(app: &App, body: &str) -> Result<(), SendError> {
    let permanent = |message: String| SendError { message, retryable: false, retry_after: None };
    let plain = app.vault.decrypt(body, CONTEXT).map_err(|e| permanent(e.to_string()))?;
    let m: Queued = serde_json::from_str(&plain).map_err(|e| permanent(e.to_string()))?;
    let settings = app.settings();
    let smtp = settings.smtp.as_ref().ok_or_else(|| permanent("e-mail is not configured".into()))?;
    let mailer = Mailer::new(smtp).map_err(|e| permanent(e.to_string()))?;
    let link = m.unsubscribe.map(|u| format!("<{u}>"));
    let headers: Vec<(&str, &str)> = match &link {
        Some(l) => {
            vec![("List-Unsubscribe", l.as_str()), ("List-Unsubscribe-Post", "List-Unsubscribe=One-Click")]
        }
        None => vec![],
    };
    mailer.send(&m.to, &m.subject, &m.text, &m.html, &headers).await
}
