//! Durable alert delivery.
//!
//! Alerts are rows in `deliveries`. The unique `dedupe_key` makes planning idempotent, so an alert is
//! never queued twice, and pending rows survive a restart. Delivery is at least once.

use std::{
    collections::{BTreeMap, HashSet},
    sync::Mutex,
    time::Duration,
};

use monitorly_core::{Error, MASK, Millis, Result, event::Event, model::RuleConfig, new_id, now_ms};
use monitorly_db::{Row, clip, json, params};
use monitorly_engine::alerts;
use monitorly_notifications::{Message, SendError};
use serde_json::Value;

use super::mail;
use crate::{repo, state::App};

const MAX_ATTEMPTS: i64 = 8;
/// More alerts than this for one channel at once are combined even without a grouping window.
const BURST: usize = 4;

pub async fn plan(app: &App, event: &Event) -> Result<()> {
    if event.kind.is_recovery() {
        return recover(app, event).await;
    }
    let rules = app
        .db
        .all("SELECT id, config FROM rules WHERE org_id = ? AND enabled = 1", params![&event.org_id], |r| {
            Ok((r.text("id")?, r.json::<RuleConfig>("config")?))
        })
        .await?;
    let mut queued = false;
    for (rule_id, rule) in rules.iter().filter(|(_, r)| alerts::matches(r, event)) {
        for p in alerts::plan(rule_id, rule, event, &event.id) {
            queued |= insert(
                app,
                event,
                &p.key,
                &p.channel_id,
                Some(rule_id),
                p.not_before,
                p.repeat_secs,
                rule.group_secs,
            )
            .await?;
        }
    }
    if queued {
        app.outbox.notify_one();
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn insert(
    app: &App,
    event: &Event,
    key: &str,
    channel: &str,
    rule: Option<&str>,
    not_before: Millis,
    repeat_secs: u32,
    group_secs: u32,
) -> Result<bool> {
    let sql = format!(
        "INSERT INTO deliveries (id, dedupe_key, org_id, channel_id, rule_id, subject, event_kind, title, body, repeat_secs, \
         group_secs, status, attempts, created_at, not_before) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'pending', 0, ?, ?){}",
        app.db.dialect().or_ignore("id")
    );
    let n = app
        .db
        .exec(
            &sql,
            params![
                new_id("dlv"),
                key,
                &event.org_id,
                channel,
                rule,
                clip(&event.subject, 120),
                event.kind.as_str(),
                clip(&event.title, 300),
                json(event),
                repeat_secs,
                group_secs,
                now_ms(),
                not_before + Millis::from(group_secs) * 1000,
            ],
        )
        .await?;
    Ok(n > 0)
}

/// Cancels alerts that are no longer needed and tells channels that heard about the problem.
async fn recover(app: &App, event: &Event) -> Result<()> {
    let kinds: Vec<String> = alerts::closes(event.kind).iter().map(|k| k.as_str()).collect();
    if kinds.is_empty() {
        return Ok(());
    }
    cancel(app, &event.org_id, &event.subject, Some(&kinds)).await?;
    let (marks, mut args) = repo::in_list(&kinds);
    args.splice(0..0, params![&event.org_id, &event.subject]);
    let sent = app
        .db
        .all(
            &format!(
                "SELECT dedupe_key, channel_id, rule_id, group_secs FROM deliveries WHERE org_id = ? AND subject = ? \
                 AND event_kind IN ({marks}) AND status IN ('sent', 'sending') ORDER BY id DESC LIMIT 200"
            ),
            args,
            |r| Ok((r.text("dedupe_key")?, r.text("channel_id")?, r.opt_text("rule_id")?, r.int("group_secs")?)),
        )
        .await?;
    // Only the most recent occurrence is open; older ones were closed by earlier recoveries.
    let Some(occurrence) = sent.first().and_then(|s| s.0.split(':').next()).map(str::to_owned) else {
        return Ok(());
    };
    let mut done = HashSet::new();
    for (key, channel, rule_id, group) in sent {
        if key.split(':').next() != Some(occurrence.as_str()) || !done.insert(channel.clone()) {
            continue;
        }
        let Some(rule_id) = rule_id else { continue };
        let wants = app
            .db
            .opt("SELECT config FROM rules WHERE id = ?", params![&rule_id], |r| {
                r.json::<RuleConfig>("config")
            })
            .await?
            .is_none_or(|r| r.notify_recovery);
        if wants {
            let key = alerts::recovery_key(&format!("{occurrence}:{channel}"));
            insert(app, event, &key, &channel, Some(&rule_id), event.at, 0, group.clamp(0, 600) as u32)
                .await?;
        }
    }
    app.outbox.notify_one();
    Ok(())
}

/// Stops escalation and reminders, e.g. after an acknowledgement.
pub async fn cancel(app: &App, org: &str, subject: &str, kinds: Option<&[String]>) -> Result<()> {
    let mut args = params![org, subject];
    let mut filter = String::new();
    if let Some(kinds) = kinds {
        let (marks, more) = repo::in_list(kinds);
        filter = format!(" AND event_kind IN ({marks})");
        args.extend(more);
    }
    let sql = format!(
        "UPDATE deliveries SET status = 'cancelled' WHERE org_id = ? AND subject = ? AND status = 'pending'{filter}"
    );
    app.db.exec(&sql, args).await.map(drop)
}

struct Due {
    id: String,
    key: String,
    org_id: String,
    channel_id: String,
    rule_id: Option<String>,
    body: String,
    repeat_secs: i64,
    group_secs: i64,
    attempts: i64,
}

fn due_row(r: &Row) -> Result<Due> {
    Ok(Due {
        id: r.text("id")?,
        key: r.text("dedupe_key")?,
        org_id: r.text("org_id")?,
        channel_id: r.text("channel_id")?,
        rule_id: r.opt_text("rule_id")?,
        body: r.text("body")?,
        repeat_secs: r.int("repeat_secs")?,
        group_secs: r.int("group_secs")?,
        attempts: r.int("attempts")?,
    })
}

pub async fn run(app: App) {
    // A send interrupted by a crash is repeated: twice is better than never.
    let reset =
        app.db.exec("UPDATE deliveries SET status = 'pending' WHERE status = 'sending'", vec![]).await;
    if let Err(e) = reset {
        tracing::warn!(error = %e, "interrupted alerts could not be queued again");
    }
    // Channels with a send in progress; a slow one must not hold up the others.
    let busy: std::sync::Arc<Mutex<HashSet<String>>> = Default::default();
    while !app.shutdown.is_cancelled() {
        let due = app
            .db
            .all(
                "SELECT * FROM deliveries WHERE status = 'pending' AND not_before <= ? ORDER BY not_before, id LIMIT 500",
                params![now_ms()],
                due_row,
            )
            .await
            .unwrap_or_else(|e| {
                tracing::warn!(error = %e, "cannot read the alert queue");
                vec![]
            });
        let mut by_channel: BTreeMap<String, Vec<Due>> = BTreeMap::new();
        for d in due {
            by_channel.entry(d.channel_id.clone()).or_default().push(d);
        }
        for (channel, items) in by_channel {
            if !busy.lock().unwrap_or_else(|e| e.into_inner()).insert(channel.clone()) {
                continue;
            }
            let (app2, busy) = (app.clone(), busy.clone());
            app.spawn(async move {
                if let Err(e) = deliver(&app2, &channel, items).await {
                    tracing::warn!(error = %e, channel, "delivery failed");
                    release(&app2, &channel).await;
                }
                busy.lock().unwrap_or_else(|e| e.into_inner()).remove(&channel);
            });
        }
        tokio::select! {
            () = tokio::time::sleep(Duration::from_secs(1)) => {}
            () = app.outbox.notified() => {}
            () = app.shutdown.cancelled() => {}
        }
    }
}

/// Queues what was claimed but not finished, once the database works again.
async fn release(app: &App, channel: &str) {
    let sql = "UPDATE deliveries SET status = 'pending' WHERE channel_id = ? AND status = 'sending'";
    while app.db.exec(sql, params![channel]).await.is_err() {
        tokio::select! {
            () = tokio::time::sleep(Duration::from_secs(5)) => {}
            // The next start does the same for every channel.
            () = app.shutdown.cancelled() => return,
        }
    }
}

/// Marks alerts as being sent and leaves out those cancelled since they were read. A recovery that
/// arrives from now on knows that the channel is hearing about the problem.
async fn claim(app: &App, batch: Vec<Due>) -> Result<Vec<Due>> {
    let mut mine = vec![];
    for d in batch {
        let n = app
            .db
            .exec(
                "UPDATE deliveries SET status = 'sending' WHERE id = ? AND status = 'pending'",
                params![&d.id],
            )
            .await?;
        if n > 0 {
            mine.push(d);
        }
    }
    Ok(mine)
}

async fn deliver(app: &App, channel_id: &str, mut items: Vec<Due>) -> Result<()> {
    if channel_id == mail::CHANNEL {
        for d in items {
            let mine = claim(app, vec![d]).await?;
            let Some(d) = mine.first() else { continue };
            let result = mail::send_queued(app, &d.body).await;
            finish(app, &mine, result).await?;
            if app.shutdown.is_cancelled() {
                break;
            }
        }
        return Ok(());
    }
    let org = items[0].org_id.clone();
    let channel = app
        .db
        .opt(
            "SELECT kind, config, enabled, allow_private FROM channels WHERE id = ? AND org_id = ?",
            params![channel_id, &org],
            |r| {
                Ok((
                    r.text("kind")?,
                    r.json::<Value>("config")?,
                    r.bool("enabled")?,
                    r.bool("allow_private")?,
                ))
            },
        )
        .await?;
    let Some((kind, config, true, allow_private)) = channel else {
        let gone = SendError {
            message: "the channel was removed or disabled".into(),
            retryable: false,
            retry_after: None,
        };
        return finish(app, &claim(app, items).await?, Err(gone)).await;
    };
    let config = open_config(app, channel_id, &kind, config)?;
    let mut batches: Vec<Vec<Due>> = vec![];
    let grouped = items.iter().any(|d| d.group_secs > 0);
    if items.len() > BURST || (grouped && items.len() > 1) {
        items.sort_by(|a, b| a.id.cmp(&b.id));
        while !items.is_empty() {
            batches.push(items.drain(..items.len().min(25)).collect());
        }
    } else {
        batches.extend(items.into_iter().map(|d| vec![d]));
    }
    for batch in batches {
        let batch = claim(app, batch).await?;
        if batch.is_empty() {
            continue;
        }
        let mut events = batch.iter().filter_map(|d| serde_json::from_str::<Event>(&d.body).ok());
        let Some(event) = events.next() else {
            let bad = SendError { message: "unreadable event".into(), retryable: false, retry_after: None };
            finish(app, &batch, Err(bad)).await?;
            continue;
        };
        let message = Message {
            event,
            grouped: events.collect(),
            reminder: batch.iter().all(|d| d.key.contains(":again")),
            instance_name: "Monitorly".into(),
        };
        let result = send(app, &kind, &config, allow_private, &message).await;
        let error = result.as_ref().err().map(|e| clip(&e.message, 500));
        let failed = result.is_err();
        finish(app, &batch, result).await?;
        let sql = if failed {
            "UPDATE channels SET last_error = ? WHERE id = ?"
        } else {
            "UPDATE channels SET last_error = ?, last_success_at = ? WHERE id = ?"
        };
        let args = if failed { params![error, channel_id] } else { params![error, now_ms(), channel_id] };
        app.db.exec(sql, args).await?;
        app.changed(&org, "deliveries", None);
        if failed {
            // The rest of the queue would hit the same problem; the next round picks it up.
            break;
        }
    }
    Ok(())
}

/// Sends one message through a built-in channel or a plugin.
pub async fn send(
    app: &App,
    kind: &str,
    config: &Value,
    allow_private: bool,
    message: &Message,
) -> Result<(), SendError> {
    if let Some(plugin) = kind.strip_prefix("plugin:") {
        return app.plugins.notify(plugin, config, message).await;
    }
    let mailer = match (kind, &app.settings().smtp) {
        ("email", Some(s)) => Some(monitorly_notifications::Mailer::new(s).map_err(|e| SendError {
            message: e.to_string(),
            retryable: false,
            retry_after: None,
        })?),
        _ => None,
    };
    let clients = app.clients();
    let notifier = if allow_private { &clients.private_notifier } else { &clients.notifier };
    notifier.send(kind, config, message, mailer.as_ref()).await
}

async fn finish(app: &App, batch: &[Due], result: Result<(), SendError>) -> Result<()> {
    let now = now_ms();
    match result {
        Ok(()) => {
            for d in batch {
                // Mail bodies contain links with tokens; they are of no use after sending.
                let blank = d.channel_id == mail::CHANNEL;
                app.db
                    .exec(
                        "UPDATE deliveries SET status = 'sent', attempts = attempts + 1, sent_at = ?, last_error = NULL, body = ? WHERE id = ?",
                        params![now, if blank { "{}".to_owned() } else { d.body.clone() }, &d.id],
                    )
                    .await?;
                if d.repeat_secs > 0
                    && let Ok(event) = serde_json::from_str::<Event>(&d.body)
                {
                    let n: u32 = d.key.rsplit_once(":again").and_then(|(_, n)| n.parse().ok()).unwrap_or(0);
                    let base = d.key.rsplit_once(":again").map_or(d.key.as_str(), |(b, _)| b);
                    let next = now + d.repeat_secs * 1000;
                    // Resolved meanwhile? Then the recovery already cancelled everything pending.
                    if still_open(app, &event).await? {
                        insert(
                            app,
                            &event,
                            &format!("{base}:again{}", n + 1),
                            &d.channel_id,
                            d.rule_id.as_deref(),
                            next,
                            d.repeat_secs as u32,
                            0,
                        )
                        .await?;
                    }
                }
            }
        }
        Err(e) => {
            for d in batch {
                let attempts = d.attempts + 1;
                // Once the recovery is queued, news about the old problem would only confuse.
                let occurrence = d.key.split(':').next().unwrap_or_default();
                let recovery = alerts::recovery_key(&format!("{occurrence}:{}", d.channel_id));
                let over = d.key != recovery
                    && app
                        .db
                        .count(
                            "SELECT COUNT(*) AS n FROM deliveries WHERE dedupe_key = ?",
                            params![&recovery],
                        )
                        .await?
                        > 0;
                let status = match e.retryable && attempts < MAX_ATTEMPTS {
                    _ if over => "cancelled",
                    true => "pending",
                    false => "failed",
                };
                let backoff =
                    Duration::from_secs(15 << attempts.min(8)).max(e.retry_after.unwrap_or_default());
                app.db
                    .exec(
                        "UPDATE deliveries SET status = ?, attempts = ?, last_error = ?, not_before = ? WHERE id = ?",
                        params![
                            status,
                            attempts,
                            clip(&e.message, 500),
                            now + backoff.as_millis().min(6 * 3_600_000) as i64,
                            &d.id
                        ],
                    )
                    .await?;
            }
        }
    }
    Ok(())
}

/// Whether the problem has neither been resolved nor acknowledged since the event.
async fn still_open(app: &App, event: &Event) -> Result<bool> {
    if let Some(m) = &event.monitor {
        use monitorly_core::model::MonitorStatus as S;
        let bad = matches!(app.engine.status(&m.id), Some((S::Down | S::Degraded, _)));
        let acknowledged = app
            .db
            .count(
                "SELECT COUNT(*) AS n FROM incidents WHERE open_key = ? AND acknowledged_at IS NOT NULL",
                params![&event.subject],
            )
            .await?;
        return Ok(bad && acknowledged == 0);
    }
    let latest = app
        .db
        .opt(
            "SELECT body FROM events WHERE org_id = ? AND at >= ? AND body LIKE ? ORDER BY id DESC LIMIT 1",
            params![&event.org_id, event.at, format!("%\"subject\":\"{}\"%", event.subject)],
            |r| r.json::<Event>("body"),
        )
        .await?;
    Ok(latest.is_none_or(|e| !e.kind.is_recovery()))
}

fn sealed_fields(app: &App, kind: &str) -> Vec<String> {
    match kind.strip_prefix("plugin:") {
        Some(id) => app.plugins.notifier_password_fields(id),
        None => monitorly_notifications::sensitive_fields(kind).into_iter().map(str::to_owned).collect(),
    }
}

fn context(channel_id: &str, field: &str) -> String {
    format!("channel:{channel_id}:{field}")
}

/// Encrypts sensitive fields. The mask keeps the value stored in `previous`.
pub fn seal_config(
    app: &App,
    channel_id: &str,
    kind: &str,
    mut config: Value,
    previous: Option<&Value>,
) -> Result<Value> {
    for f in sealed_fields(app, kind) {
        let Some(v) = config.get(&f) else { continue };
        if v.as_str() == Some(MASK) {
            config[&f] = previous.and_then(|p| p.get(&f)).cloned().unwrap_or(Value::Null);
        } else if v.as_str() != Some("") && !v.is_null() {
            config[&f] = format!("sealed:{}", app.vault.encrypt(&json(v), &context(channel_id, &f))?).into();
        }
    }
    Ok(config)
}

pub fn open_config(app: &App, channel_id: &str, kind: &str, mut config: Value) -> Result<Value> {
    for f in sealed_fields(app, kind) {
        if let Some(c) = config.get(&f).and_then(Value::as_str).and_then(|s| s.strip_prefix("sealed:")) {
            let plain = app.vault.decrypt(c, &context(channel_id, &f))?;
            config[&f] = serde_json::from_str(&plain).map_err(|e| Error::Internal(e.to_string()))?;
        }
    }
    Ok(config)
}

/// Any sealed value is masked, even when its plugin is no longer installed.
pub fn mask_config(mut config: Value) -> Value {
    if let Some(o) = config.as_object_mut() {
        for v in o.values_mut() {
            if v.as_str().is_some_and(|s| s.starts_with("sealed:")) {
                *v = MASK.into();
            }
        }
    }
    config
}
