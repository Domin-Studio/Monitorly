//! Notification channels, rules and the delivery history.

use std::time::Duration;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use monitorly_core::{
    Error, MASK, Result,
    event::{Event, EventKind},
    model::{Delivery, NotificationChannel, NotificationRule, Page, RuleConfig, RuleScope},
    new_id, now_ms,
    permission::{Role, Scope},
};
use monitorly_db::{Row, clip, json, params};
use monitorly_engine::time;
use monitorly_notifications::{Message, channel_kinds};
use monitorly_plugins::Capability;
use serde::Deserialize;
use serde_json::{Value, json};

use super::orgs::valid_name;
use crate::{
    auth::Org,
    http::{ApiResult, Body, Paging, Query},
    repo,
    services::outbox,
    state::App,
};

/// Turns the settings schema of a plugin into the same field list the built-in kinds use.
fn schema_fields(schema: &Value) -> Vec<Value> {
    let required: Vec<&str> =
        schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let passwords = monitorly_plugins::schema::password_fields(schema);
    let properties = schema["properties"].as_object().cloned().unwrap_or_default();
    properties
        .iter()
        .map(|(name, p)| {
            let sensitive = passwords.contains(name);
            let kind = match (p["type"].as_str(), p["format"].as_str()) {
                _ if sensitive => "password",
                _ if p["enum"].is_array() => "select",
                (Some("boolean"), _) => "bool",
                (Some("integer" | "number"), _) => "number",
                (Some("array"), _) => "list",
                (_, Some("textarea")) => "textarea",
                _ => "text",
            };
            let mut f = json!({
                "name": name,
                "label": p["title"].as_str().unwrap_or(name),
                "type": kind,
                "required": required.contains(&name.as_str()),
                "sensitive": sensitive,
                "help": p["description"].as_str().unwrap_or_default(),
            });
            for (from, to) in [("enum", "options"), ("default", "default")] {
                if !p[from].is_null() {
                    f[to] = p[from].clone();
                }
            }
            f
        })
        .collect()
}

pub async fn kinds(State(app): State<App>, org: Org) -> ApiResult<Json<Vec<Value>>> {
    org.require(Scope::NotificationsRead)?;
    let mut list: Vec<Value> =
        channel_kinds().iter().map(|k| serde_json::to_value(k).unwrap_or_default()).collect();
    for (id, c) in app.plugins.capabilities() {
        if let Capability::Notifier { name, config_schema } = c {
            list.push(json!({
                "kind": format!("plugin:{id}"), "name": name, "description": "Provided by a plugin", "fields": schema_fields(&config_schema),
            }));
        }
    }
    Ok(Json(list))
}

fn channel_row(r: &Row) -> Result<NotificationChannel> {
    Ok(NotificationChannel {
        id: r.text("id")?,
        name: r.text("name")?,
        kind: r.text("kind")?,
        config: outbox::mask_config(r.json("config")?),
        enabled: r.bool("enabled")?,
        allow_private: r.bool("allow_private")?,
        created_at: r.int("created_at")?,
        last_success_at: r.opt_int("last_success_at")?,
        last_error: r.opt_text("last_error")?,
    })
}

pub async fn channels(State(app): State<App>, org: Org) -> ApiResult<Json<Page<NotificationChannel>>> {
    org.require(Scope::NotificationsRead)?;
    let list = app
        .db
        .all("SELECT * FROM channels WHERE org_id = ? ORDER BY id", params![&org.id], channel_row)
        .await?;
    Ok(Json(list.into()))
}

fn validate_channel(app: &App, kind: &str, config: &Value) -> Result<()> {
    if !config.is_object() {
        return Err(Error::field("config", "must be an object"));
    }
    match kind.strip_prefix("plugin:") {
        Some(id) => {
            let schema = app
                .plugins
                .config_schema(id, "notifier.send", None)
                .ok_or_else(|| Error::field("kind", "is not an installed notification plugin"))?;
            monitorly_plugins::validate_config(&schema, config)
                .map_err(|fields| Error::Validation { message: "Some settings are not valid".into(), fields })
        }
        None => monitorly_notifications::validate(kind, config),
    }
}

/// Settings of built-in channels that change what a message looks like or who is mentioned, never
/// where its credentials go.
const HARMLESS: &[&str] = &[
    "mention",
    "thread_id",
    "username",
    "silent",
    "channel",
    "chat_id",
    "topic",
    "device",
    "region",
    "content_type",
    "method",
    "body",
    "to",
];

/// Encrypts a submitted configuration and checks the result as it will be used.
fn seal(app: &App, id: &str, kind: &str, config: Value, previous: Option<&Value>) -> Result<Value> {
    if let Some(p) = previous {
        // Otherwise someone who may edit but not read a secret could have it sent to a new address.
        // Which fields decide where a message goes depends on the channel, and for plugins it is
        // unknown, so every field counts that is not known to be harmless.
        let empty = |v: Option<&Value>| v.is_none_or(|v| v.is_null() || v == "");
        let names = config.as_object().into_iter().chain(p.as_object()).flat_map(|o| o.keys());
        let moved = names.into_iter().any(|k| {
            let (new, old) = (config.get(k), p.get(k));
            !(!kind.starts_with("plugin:") && HARMLESS.contains(&k.as_str())
                || new == old
                || new.is_some_and(|v| v == MASK)
                || empty(new) && empty(old))
        });
        if moved && let Some(o) = config.as_object() {
            for (name, value) in o {
                if value == MASK {
                    return Err(Error::field(
                        name,
                        "enter this value again, because a setting that decides where it is sent has changed",
                    ));
                }
            }
        }
    }
    let sealed = outbox::seal_config(app, id, kind, config, previous)?;
    validate_channel(app, kind, &outbox::open_config(app, id, kind, sealed.clone())?)?;
    Ok(sealed)
}

#[derive(Deserialize)]
pub struct NewChannel {
    name: String,
    kind: String,
    config: Value,
    #[serde(default = "enabled")]
    enabled: bool,
    #[serde(default)]
    allow_private: bool,
}

fn enabled() -> bool {
    true
}

/// Private addresses are approved by administrators, for channels as for monitors.
fn guard_private(org: &Org, private: bool) -> Result<()> {
    if private && org.role < Role::Admin {
        return Err(Error::Forbidden(
            "only administrators can change channels that reach private addresses".into(),
        ));
    }
    Ok(())
}

async fn channel(app: &App, org: &str, id: &str) -> Result<(NotificationChannel, Value)> {
    app.db
        .opt("SELECT * FROM channels WHERE org_id = ? AND id = ?", params![org, id], |r| {
            Ok((channel_row(r)?, r.json("config")?))
        })
        .await?
        .ok_or(Error::NotFound("channel"))
}

pub async fn create_channel(
    State(app): State<App>,
    org: Org,
    Body(b): Body<NewChannel>,
) -> ApiResult<(StatusCode, Json<NotificationChannel>)> {
    org.require(Scope::NotificationsWrite)?;
    guard_private(&org, b.allow_private)?;
    let id = new_id("chn");
    let name = valid_name(&b.name, 120)?;
    let config = seal(&app, &id, &b.kind, b.config, None)?;
    app.db
        .exec(
            "INSERT INTO channels (id, org_id, name, kind, config, enabled, allow_private, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            params![&id, &org.id, name, &b.kind, json(&config), b.enabled, b.allow_private, now_ms()],
        )
        .await?;
    org.audit(&app.db, "channel.created", &id, json!({ "kind": b.kind })).await?;
    app.changed(&org.id, "channels", Some(&id));
    Ok((StatusCode::CREATED, Json(channel(&app, &org.id, &id).await?.0)))
}

#[derive(Deserialize)]
pub struct UpdateChannel {
    name: Option<String>,
    kind: Option<String>,
    config: Option<Value>,
    enabled: Option<bool>,
    allow_private: Option<bool>,
}

pub async fn update_channel(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Body(b): Body<UpdateChannel>,
) -> ApiResult<Json<NotificationChannel>> {
    org.require(Scope::NotificationsWrite)?;
    let (c, stored) = channel(&app, &org.id, &id).await?;
    if b.kind.is_some_and(|k| k != c.kind) {
        return Err(Error::field("kind", "cannot be changed; create a new channel").into());
    }
    let private = b.allow_private.unwrap_or(c.allow_private);
    if b.config.is_some() || private != c.allow_private {
        guard_private(&org, private || c.allow_private)?;
    }
    let config = match b.config {
        Some(new) => seal(&app, &id, &c.kind, new, Some(&stored))?,
        None => stored,
    };
    app.db
        .exec(
            "UPDATE channels SET name = ?, config = ?, enabled = ?, allow_private = ? WHERE id = ?",
            params![
                valid_name(&b.name.unwrap_or(c.name), 120)?,
                json(&config),
                b.enabled.unwrap_or(c.enabled),
                private,
                &id
            ],
        )
        .await?;
    org.audit(&app.db, "channel.updated", &id, Value::Null).await?;
    app.changed(&org.id, "channels", Some(&id));
    Ok(Json(channel(&app, &org.id, &id).await?.0))
}

pub async fn delete_channel(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    org.require(Scope::NotificationsWrite)?;
    let (c, _) = channel(&app, &org.id, &id).await?;
    let mut tx = app.db.begin().await?;
    tx.exec("DELETE FROM channels WHERE id = ?", params![&id]).await?;
    tx.exec(
        "UPDATE deliveries SET status = 'cancelled' WHERE channel_id = ? AND status = 'pending'",
        params![&id],
    )
    .await?;
    // Rules keep working with their remaining channels.
    let rules = tx
        .all(
            "SELECT * FROM rules WHERE org_id = ? AND config LIKE ?",
            params![&org.id, format!("%\"{id}\"%")],
            rule_row,
        )
        .await?;
    for mut r in rules {
        for s in &mut r.config.steps {
            s.channel_ids.retain(|c| *c != id);
        }
        r.config.steps.retain(|s| !s.channel_ids.is_empty());
        tx.exec("UPDATE rules SET config = ? WHERE id = ?", params![json(&r.config), &r.id]).await?;
    }
    tx.commit().await?;
    org.audit(&app.db, "channel.deleted", &id, json!({ "name": c.name })).await?;
    app.changed(&org.id, "channels", Some(&id));
    Ok(StatusCode::NO_CONTENT)
}

async fn send_test(
    app: &App,
    org: &Org,
    kind: &str,
    config: &Value,
    allow_private: bool,
) -> ApiResult<Json<Value>> {
    app.limiter.check(&format!("channel-test:{}", org.id), 15, Duration::from_secs(60))?;
    let mut e = Event::new(EventKind::Test, &org.id, "test", "Test notification from Monitorly");
    e.message = format!("{} sent this test. Alerts will arrive here in the same way.", org.auth.user.name);
    e.url = Some(app.link("/notifications"));
    let m = Message { event: e, grouped: vec![], reminder: false, instance_name: "Monitorly".into() };
    Ok(Json(match outbox::send(app, kind, config, allow_private, &m).await {
        Ok(()) => json!({ "ok": true, "message": "The test message was sent." }),
        Err(e) => json!({ "ok": false, "message": e.message }),
    }))
}

pub async fn test_channel(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    org.require(Scope::NotificationsWrite)?;
    let (c, stored) = channel(&app, &org.id, &id).await?;
    let config = outbox::open_config(&app, &id, &c.kind, stored)?;
    let result = send_test(&app, &org, &c.kind, &config, c.allow_private).await?;
    if result.0["ok"] == true {
        app.db
            .exec(
                "UPDATE channels SET last_success_at = ?, last_error = NULL WHERE id = ?",
                params![now_ms(), &id],
            )
            .await?;
    } else {
        let error = clip(result.0["message"].as_str().unwrap_or_default(), 500);
        app.db.exec("UPDATE channels SET last_error = ? WHERE id = ?", params![error, &id]).await?;
    }
    app.changed(&org.id, "channels", Some(&id));
    Ok(result)
}

#[derive(Deserialize)]
pub struct TestChannel {
    kind: String,
    config: Value,
    #[serde(default)]
    allow_private: bool,
}

pub async fn test_unsaved(
    State(app): State<App>,
    org: Org,
    Body(b): Body<TestChannel>,
) -> ApiResult<Json<Value>> {
    org.require(Scope::NotificationsWrite)?;
    guard_private(&org, b.allow_private)?;
    validate_channel(&app, &b.kind, &b.config)?;
    send_test(&app, &org, &b.kind, &b.config, b.allow_private).await
}

fn rule_row(r: &Row) -> Result<NotificationRule> {
    Ok(NotificationRule {
        id: r.text("id")?,
        name: r.text("name")?,
        enabled: r.bool("enabled")?,
        config: r.json("config")?,
        created_at: r.int("created_at")?,
    })
}

pub async fn rules(State(app): State<App>, org: Org) -> ApiResult<Json<Page<NotificationRule>>> {
    org.require(Scope::NotificationsRead)?;
    let list =
        app.db.all("SELECT * FROM rules WHERE org_id = ? ORDER BY id", params![&org.id], rule_row).await?;
    Ok(Json(list.into()))
}

async fn validate_rule(app: &App, org: &str, c: &RuleConfig) -> Result<()> {
    if c.events.is_empty() {
        return Err(Error::field("events", "select at least one event"));
    }
    if c.steps.is_empty() || c.steps.iter().any(|s| s.channel_ids.is_empty()) {
        return Err(Error::field("steps", "every step needs at least one channel"));
    }
    if c.steps.len() > 10 || c.steps.iter().any(|s| s.delay_secs > 7 * 86_400) {
        return Err(Error::field("steps", "at most 10 steps within 7 days are allowed"));
    }
    if !c.steps.is_sorted_by_key(|s| s.delay_secs) {
        return Err(Error::field("steps", "must be ordered by their delay"));
    }
    if c.repeat_secs != 0 && c.repeat_secs < 60 {
        return Err(Error::field("repeat_secs", "must be 0 or at least 60"));
    }
    if c.group_secs > 3600 {
        return Err(Error::field("group_secs", "must be at most 3600"));
    }
    if let Some(q) = &c.quiet_hours {
        time::validate_windows(&q.windows, &q.timezone)?;
    }
    let mut ids: Vec<String> = c.steps.iter().flat_map(|s| s.channel_ids.clone()).collect();
    ids.sort();
    ids.dedup();
    let (marks, mut args) = repo::in_list(&ids);
    args.insert(0, org.into());
    let n = app
        .db
        .count(&format!("SELECT COUNT(*) AS n FROM channels WHERE org_id = ? AND id IN ({marks})"), args)
        .await?;
    if n != ids.len() as i64 {
        return Err(Error::field("steps", "contains an unknown channel"));
    }
    if let RuleScope::Monitors(m) = &c.scope {
        repo::own_monitors(&app.db, org, m)
            .await
            .map_err(|_| Error::field("scope", "contains an unknown monitor"))?;
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct RuleBody {
    name: Option<String>,
    enabled: Option<bool>,
    config: Option<RuleConfig>,
}

pub async fn create_rule(
    State(app): State<App>,
    org: Org,
    Body(b): Body<RuleBody>,
) -> ApiResult<(StatusCode, Json<NotificationRule>)> {
    org.require(Scope::NotificationsWrite)?;
    let r = NotificationRule {
        id: new_id("rul"),
        name: valid_name(&b.name.unwrap_or_default(), 120)?,
        enabled: b.enabled.unwrap_or(true),
        config: b.config.unwrap_or_default(),
        created_at: now_ms(),
    };
    validate_rule(&app, &org.id, &r.config).await?;
    app.db
        .exec(
            "INSERT INTO rules (id, org_id, name, enabled, config, created_at) VALUES (?, ?, ?, ?, ?, ?)",
            params![&r.id, &org.id, &r.name, r.enabled, json(&r.config), r.created_at],
        )
        .await?;
    org.audit(&app.db, "rule.created", &r.id, Value::Null).await?;
    app.changed(&org.id, "rules", Some(&r.id));
    Ok((StatusCode::CREATED, Json(r)))
}

pub async fn update_rule(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Body(b): Body<RuleBody>,
) -> ApiResult<Json<NotificationRule>> {
    org.require(Scope::NotificationsWrite)?;
    let mut r = app
        .db
        .opt("SELECT * FROM rules WHERE org_id = ? AND id = ?", params![&org.id, &id], rule_row)
        .await?
        .ok_or(Error::NotFound("rule"))?;
    r.name = valid_name(&b.name.unwrap_or(r.name), 120)?;
    r.enabled = b.enabled.unwrap_or(r.enabled);
    if let Some(c) = b.config {
        validate_rule(&app, &org.id, &c).await?;
        r.config = c;
    }
    app.db
        .exec(
            "UPDATE rules SET name = ?, enabled = ?, config = ? WHERE id = ?",
            params![&r.name, r.enabled, json(&r.config), &id],
        )
        .await?;
    org.audit(&app.db, "rule.updated", &id, Value::Null).await?;
    app.changed(&org.id, "rules", Some(&id));
    Ok(Json(r))
}

pub async fn delete_rule(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    org.require(Scope::NotificationsWrite)?;
    if app.db.exec("DELETE FROM rules WHERE org_id = ? AND id = ?", params![&org.id, &id]).await? == 0 {
        return Err(Error::NotFound("rule").into());
    }
    app.db
        .exec(
            "UPDATE deliveries SET status = 'cancelled' WHERE rule_id = ? AND status = 'pending'",
            params![&id],
        )
        .await?;
    org.audit(&app.db, "rule.deleted", &id, Value::Null).await?;
    app.changed(&org.id, "rules", Some(&id));
    Ok(StatusCode::NO_CONTENT)
}

fn delivery_row(r: &Row) -> Result<Delivery> {
    Ok(Delivery {
        id: r.text("id")?,
        channel_id: r.text("channel_id")?,
        channel_name: r.opt_text("channel_name")?.unwrap_or_else(|| "Deleted channel".into()),
        rule_id: r.opt_text("rule_id")?,
        event_kind: r.text("event_kind")?,
        subject: r.text("subject")?,
        title: r.text("title")?,
        status: Some(r.text("status")?).filter(|s| s != "sending").unwrap_or_else(|| "pending".into()),
        attempts: r.int("attempts")?,
        last_error: r.opt_text("last_error")?,
        created_at: r.int("created_at")?,
        not_before: r.int("not_before")?,
        sent_at: r.opt_int("sent_at")?,
    })
}

const DELIVERIES: &str = "SELECT d.id AS id, d.channel_id AS channel_id, c.name AS channel_name, d.rule_id AS rule_id, d.event_kind AS event_kind, \
     d.subject AS subject, d.title AS title, d.status AS status, d.attempts AS attempts, d.last_error AS last_error, d.created_at AS created_at, \
     d.not_before AS not_before, d.sent_at AS sent_at FROM deliveries d LEFT JOIN channels c ON c.id = d.channel_id WHERE d.org_id = ?";

#[derive(Deserialize)]
pub struct DeliveryFilter {
    status: Option<String>,
    channel: Option<String>,
    cursor: Option<String>,
    limit: Option<u32>,
}

pub async fn deliveries(
    State(app): State<App>,
    org: Org,
    Query(f): Query<DeliveryFilter>,
) -> ApiResult<Json<Page<Delivery>>> {
    org.require(Scope::NotificationsRead)?;
    let paging = Paging { cursor: f.cursor, limit: f.limit };
    let (mut sql, mut args) = (DELIVERIES.to_owned(), params![&org.id]);
    for (clause, value) in
        [("d.status = ?", f.status), ("d.channel_id = ?", f.channel), ("d.id < ?", paging.cursor.clone())]
    {
        if let Some(v) = value.filter(|v| !v.is_empty()) {
            sql.push_str(&format!(" AND {clause}"));
            args.push(v.into());
        }
    }
    sql.push_str(" ORDER BY d.id DESC LIMIT ?");
    args.push((paging.limit() + 1).into());
    let rows = app.db.all(&sql, args, delivery_row).await?;
    Ok(Json(paging.page(rows, |d| d.id.clone())))
}

pub async fn retry(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<Json<Delivery>> {
    org.require(Scope::NotificationsWrite)?;
    let n = app
        .db
        .exec(
            "UPDATE deliveries SET status = 'pending', attempts = 0, not_before = ? WHERE org_id = ? AND id = ? AND status IN ('failed', 'cancelled')",
            params![now_ms(), &org.id, &id],
        )
        .await?;
    let d = app
        .db
        .opt(&format!("{DELIVERIES} AND d.id = ?"), params![&org.id, &id], delivery_row)
        .await?
        .ok_or(Error::NotFound("delivery"))?;
    if n == 0 {
        return Err(Error::Conflict("only failed or cancelled deliveries can be sent again".into()).into());
    }
    app.outbox.notify_one();
    Ok(Json(d))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_schema_becomes_a_form() {
        let f = schema_fields(&json!({
            "type": "object",
            "required": ["topic"],
            "properties": {
                "topic": { "type": "string", "title": "Topic" },
                "token": { "type": "string", "format": "password" },
                "priority": { "type": "string", "enum": ["low", "high"], "default": "low" },
            },
        }));
        let by = |n: &str| f.iter().find(|x| x["name"] == n).unwrap().clone();
        assert_eq!(
            (by("topic")["label"].clone(), by("topic")["required"].clone()),
            (json!("Topic"), json!(true))
        );
        assert_eq!(
            (by("token")["type"].clone(), by("token")["sensitive"].clone()),
            (json!("password"), json!(true))
        );
        assert_eq!(by("priority")["options"], json!(["low", "high"]));
    }
}
