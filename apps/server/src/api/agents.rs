//! Agents: management and the WebSocket they connect to.

use std::time::Duration;

use axum::{
    Json,
    extract::{
        Path, State,
        ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, StatusCode},
    response::Response,
};
use futures_util::{SinkExt, StreamExt};
use monitorly_core::{
    Error, Result,
    agent::{AgentMessage, HostMetrics, PROTOCOL_VERSION, ServerMessage},
    model::{Agent, Page},
    new_id, now_ms,
    permission::Scope,
};
use monitorly_db::{Row, clip, json, params};
use monitorly_security::token;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{monitors::Range, orgs::valid_name};
use crate::{
    auth::Org,
    http::{ApiResult, Body, ClientIp, Query, bearer},
    services::agents,
    state::App,
};

/// What an agent reports about itself.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Info {
    version: String,
    hostname: String,
    os: String,
    arch: String,
    allowed_kinds: Vec<String>,
    scripts: Vec<String>,
}

pub async fn query(app: &App, org: &str, id: Option<&str>) -> Result<Vec<Agent>> {
    let (mut sql, mut args) = ("SELECT * FROM agents WHERE org_id = ?".to_owned(), params![org]);
    if let Some(id) = id {
        sql.push_str(" AND id = ?");
        args.push(id.into());
    }
    sql.push_str(" ORDER BY name");
    app.db
        .all(&sql, args, |r: &Row| {
            let id = r.text("id")?;
            let i: Info = r.json("info")?;
            Ok(Agent {
                online: app.agents.is_online(&id),
                id,
                name: r.text("name")?,
                location: r.text("location")?,
                enabled: r.bool("enabled")?,
                version: i.version,
                hostname: i.hostname,
                os: i.os,
                arch: i.arch,
                allowed_kinds: i.allowed_kinds,
                scripts: i.scripts,
                last_ip: r.text("last_ip")?,
                last_seen_at: r.opt_int("last_seen_at")?,
                last_metrics: r.opt_text("last_metrics")?.and_then(|m| serde_json::from_str(&m).ok()),
                created_at: r.int("created_at")?,
            })
        })
        .await
}

async fn get(app: &App, org: &str, id: &str) -> Result<Agent> {
    query(app, org, Some(id)).await?.pop().ok_or(Error::NotFound("agent"))
}

pub async fn list(State(app): State<App>, org: Org) -> ApiResult<Json<Page<Agent>>> {
    org.require(Scope::AgentsRead)?;
    Ok(Json(query(&app, &org.id, None).await?.into()))
}

#[derive(Deserialize)]
pub struct AgentBody {
    name: Option<String>,
    location: Option<String>,
    enabled: Option<bool>,
}

pub async fn create(
    State(app): State<App>,
    org: Org,
    Body(b): Body<AgentBody>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    org.require(Scope::AgentsWrite)?;
    let name = valid_name(&b.name.unwrap_or_default(), 120)?;
    let id = new_id("agt");
    let t = token::generate("mag");
    app.db
        .exec(
            "INSERT INTO agents (id, org_id, name, location, enabled, token_hash, info, last_ip, created_at) VALUES (?, ?, ?, ?, ?, ?, '{}', '', ?)",
            params![&id, &org.id, &name, clip(b.location.unwrap_or_default().trim(), 120), b.enabled.unwrap_or(true), t.hash, now_ms()],
        )
        .await?;
    app.agents.set_name(&id, Some(&name));
    org.audit(&app.db, "agent.created", &id, json!({ "name": name })).await?;
    app.changed(&org.id, "agents", Some(&id));
    Ok((StatusCode::CREATED, Json(json!({ "agent": get(&app, &org.id, &id).await?, "token": t.plain }))))
}

pub async fn update(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Body(b): Body<AgentBody>,
) -> ApiResult<Json<Agent>> {
    org.require(Scope::AgentsWrite)?;
    let a = get(&app, &org.id, &id).await?;
    let name = valid_name(&b.name.unwrap_or(a.name), 120)?;
    let enabled = b.enabled.unwrap_or(a.enabled);
    app.db
        .exec(
            "UPDATE agents SET name = ?, location = ?, enabled = ? WHERE id = ?",
            params![&name, clip(b.location.unwrap_or(a.location).trim(), 120), enabled, &id],
        )
        .await?;
    app.agents.set_name(&id, Some(&name));
    if !enabled {
        app.agents.disconnect(&id, "this agent was disabled");
    }
    org.audit(&app.db, "agent.updated", &id, json!({ "enabled": enabled })).await?;
    app.changed(&org.id, "agents", Some(&id));
    Ok(Json(get(&app, &org.id, &id).await?))
}

pub async fn delete(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    org.require(Scope::AgentsWrite)?;
    let a = get(&app, &org.id, &id).await?;
    let used = app
        .db
        .all(
            "SELECT name FROM monitors WHERE org_id = ? AND settings LIKE ? ORDER BY name LIMIT 5",
            params![&org.id, format!("%\"{id}\"%")],
            |r| r.text("name"),
        )
        .await?;
    if !used.is_empty() {
        return Err(Error::Conflict(format!("this agent still runs checks for {}", used.join(", "))).into());
    }
    app.db.exec("DELETE FROM agents WHERE org_id = ? AND id = ?", params![&org.id, &id]).await?;
    app.db.exec("DELETE FROM agent_metrics WHERE agent_id = ?", params![&id]).await?;
    app.agents.disconnect(&id, "this agent was removed");
    app.agents.set_name(&id, None);
    org.audit(&app.db, "agent.deleted", &id, json!({ "name": a.name })).await?;
    app.changed(&org.id, "agents", Some(&id));
    Ok(StatusCode::NO_CONTENT)
}

pub async fn rotate_token(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    org.require(Scope::AgentsWrite)?;
    get(&app, &org.id, &id).await?;
    let t = token::generate("mag");
    app.db.exec("UPDATE agents SET token_hash = ? WHERE id = ?", params![t.hash, &id]).await?;
    app.agents.disconnect(&id, "the token was replaced");
    org.audit(&app.db, "agent.token_rotated", &id, Value::Null).await?;
    Ok(Json(json!({ "token": t.plain })))
}

pub async fn metrics(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Query(q): Query<Range>,
) -> ApiResult<Json<Vec<HostMetrics>>> {
    org.require(Scope::AgentsRead)?;
    get(&app, &org.id, &id).await?;
    let (from, to) = q.bounds()?;
    // One sample per slot is picked in SQL, so long ranges stay cheap.
    let step = ((to - from) / 390).max(1);
    let bucket = app.db.dialect().bucket("at", step);
    let rows = app
        .db
        .all(
            &format!(
                "SELECT m.metrics AS metrics FROM agent_metrics m JOIN (SELECT MAX(at) AS last_at, {bucket} AS bucket_key FROM agent_metrics \
                 WHERE agent_id = ? AND at >= ? AND at < ? GROUP BY bucket_key) b ON b.last_at = m.at WHERE m.agent_id = ? ORDER BY m.at LIMIT 400"
            ),
            params![&id, from, to, &id],
            |r| r.json("metrics"),
        )
        .await?;
    Ok(Json(rows))
}

struct Identity {
    id: String,
    org: String,
    name: String,
}

pub async fn connect(
    State(app): State<App>,
    ip: ClientIp,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> ApiResult<Response> {
    app.limiter.check(&format!("agent:{ip}"), 60, Duration::from_secs(60))?;
    let t = bearer(&headers).ok_or(Error::Unauthenticated)?;
    let me = app
        .db
        .opt(
            "SELECT id, org_id, name FROM agents WHERE token_hash = ? AND enabled = 1",
            params![token::hash(t)],
            |r| Ok(Identity { id: r.text("id")?, org: r.text("org_id")?, name: r.text("name")? }),
        )
        .await?
        .ok_or(Error::Unauthenticated)?;
    let ip = ip.to_string();
    Ok(ws.max_message_size(2 * 1024 * 1024).on_upgrade(move |socket| serve(app, me, ip, socket)))
}

fn text(m: &ServerMessage) -> Message {
    Message::Text(json(m).into())
}

async fn goodbye(mut socket: WebSocket, reason: &str) {
    let _ = socket.send(text(&ServerMessage::Goodbye { reason: reason.into(), retry: false })).await;
    let _ =
        socket.send(Message::Close(Some(CloseFrame { code: 1008, reason: reason.to_owned().into() }))).await;
}

async fn hello(socket: &mut WebSocket) -> Option<(u32, Info)> {
    let first = tokio::time::timeout(Duration::from_secs(10), socket.recv()).await.ok()??.ok()?;
    let Message::Text(t) = first else { return None };
    match serde_json::from_str(&t).ok()? {
        AgentMessage::Hello { protocol, version, hostname, os, arch, mut allowed_kinds, mut scripts } => {
            allowed_kinds.truncate(100);
            scripts.truncate(200);
            let short = |s: String| clip(&s, 120);
            Some((
                protocol,
                Info {
                    version: short(version),
                    hostname: short(hostname),
                    os: short(os),
                    arch: short(arch),
                    allowed_kinds: allowed_kinds.into_iter().map(short).collect(),
                    scripts: scripts.into_iter().map(short).collect(),
                },
            ))
        }
        _ => None,
    }
}

async fn serve(app: App, me: Identity, ip: String, mut socket: WebSocket) {
    let Some((protocol, info)) = hello(&mut socket).await else {
        return goodbye(socket, "the first message must be a hello").await;
    };
    if protocol != PROTOCOL_VERSION {
        return goodbye(
            socket,
            &format!("protocol {protocol} is not supported; this server speaks {PROTOCOL_VERSION}"),
        )
        .await;
    }
    let saved = app
        .db
        .exec(
            "UPDATE agents SET info = ?, last_ip = ?, last_seen_at = ? WHERE id = ?",
            params![json(&info), &ip, now_ms(), &me.id],
        )
        .await;
    if let Err(e) = saved {
        // Dropping the socket makes the agent retry.
        tracing::warn!(error = %e, agent = %me.id, "agent could not be registered");
        return;
    }
    let welcome = ServerMessage::Welcome {
        agent_id: me.id.clone(),
        name: me.name.clone(),
        server_version: env!("CARGO_PKG_VERSION").into(),
    };
    if socket.send(text(&welcome)).await.is_err() {
        return;
    }
    let (serial, mut outgoing) = app.agents.attach(&me.id);
    tracing::info!(agent = %me.id, name = %me.name, version = %info.version, "agent connected");
    agents::connected(&app, &me.id, &me.org).await;

    let (mut tx, mut rx) = socket.split();
    let mut ping = tokio::time::interval(Duration::from_secs(25));
    let mut heard = tokio::time::Instant::now();
    loop {
        tokio::select! {
            m = outgoing.recv() => {
                // Closed queue: a newer connection of the same agent took over, or access was withdrawn.
                let Some(m) = m else { break };
                let last = matches!(m, ServerMessage::Goodbye { .. });
                if tx.send(text(&m)).await.is_err() || last {
                    break;
                }
            }
            _ = ping.tick() => {
                if heard.elapsed() > Duration::from_secs(80) || tx.send(text(&ServerMessage::Ping { nonce: serial })).await.is_err() {
                    break;
                }
            }
            m = rx.next() => {
                let Some(Ok(m)) = m else { break };
                heard = tokio::time::Instant::now();
                match m {
                    Message::Text(t) => handle(&app, &me, &t).await,
                    Message::Close(_) => break,
                    _ => {}
                }
            }
            () = app.shutdown.cancelled() => {
                let bye = ServerMessage::Goodbye { reason: "the server is restarting".into(), retry: true };
                let _ = tx.send(text(&bye)).await;
                break;
            }
        }
    }
    let _ = tx.close().await;
    if app.agents.detach(&me.id, serial) {
        tracing::info!(agent = %me.id, "agent disconnected");
        app.spawn(agents::disconnected(app.clone(), me.id, me.org));
    }
}

async fn handle(app: &App, me: &Identity, t: &str) {
    let result = match serde_json::from_str(t) {
        Ok(AgentMessage::Result { task_id, monitor_id, started_at, outcome }) => {
            agents::result(app, &me.id, &me.org, &task_id, &monitor_id, started_at, outcome).await
        }
        Ok(AgentMessage::Metrics(m)) => agents::metrics(app, &me.id, &me.org, m).await,
        Ok(AgentMessage::Pong { .. } | AgentMessage::Hello { .. }) => Ok(()),
        Err(e) => {
            tracing::debug!(agent = %me.id, error = %e, "unreadable message");
            Ok(())
        }
    };
    if let Err(e) = result {
        tracing::warn!(agent = %me.id, error = %e, "agent message could not be processed");
    }
}
