//! Live updates, health checks, metrics and the dashboard's static files.

use std::{fmt::Write, net::SocketAddr, sync::atomic::Ordering, time::Duration};

use axum::{
    extract::{
        ConnectInfo, State,
        ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use monitorly_core::{Error, event::LiveMessage, now_ms, permission::Scope};
use monitorly_db::{json, params};
use rust_embed::RustEmbed;
use serde::Deserialize;
use tokio::sync::broadcast::error::RecvError;

use crate::{
    auth::{Auth, Credential, Org},
    http::{ApiResult, Query, bearer},
    state::App,
};

#[derive(Deserialize)]
pub struct LiveQuery {
    org: String,
}

pub async fn live(
    State(app): State<App>,
    auth: Auth,
    Query(q): Query<LiveQuery>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> ApiResult<Response> {
    // Browsers do not apply the same-origin policy to WebSockets.
    if let Some(o) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        let authority = o.split_once("://").map(|(_, h)| h).unwrap_or_default();
        let host = headers.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or_default();
        let public = app.settings().public_url.clone();
        if !authority.eq_ignore_ascii_case(host) && !o.eq_ignore_ascii_case(&public) {
            return Err(Error::Forbidden("this origin may not connect".into()).into());
        }
    }
    let org = Org::resolve(&app, auth, q.org).await?;
    org.require(Scope::MonitorsRead)?;
    Ok(ws.on_upgrade(move |socket| push(app, org, socket)))
}

/// An API token only sees what its scopes would let it fetch.
fn visible(org: &Org, m: &LiveMessage) -> bool {
    org.allows(match m {
        LiveMessage::MonitorResult { .. } | LiveMessage::Event { .. } => Scope::MonitorsRead,
        LiveMessage::AgentMetrics { .. } => Scope::AgentsRead,
        LiveMessage::Changed { collection, .. } => match collection.as_str() {
            "agents" => Scope::AgentsRead,
            "automations" => Scope::AutomationsRead,
            "channels" | "deliveries" | "rules" => Scope::NotificationsRead,
            "incidents" | "maintenance" => Scope::IncidentsRead,
            "providers" => Scope::ProvidersRead,
            "status-pages" => Scope::StatusPagesRead,
            _ => Scope::MonitorsRead,
        },
    })
}

async fn push(app: App, org: Org, mut socket: WebSocket) {
    let mut rx = app.live.subscribe();
    let mut tick = tokio::time::interval(Duration::from_secs(30));
    tick.tick().await;
    loop {
        tokio::select! {
            m = rx.recv() => match m {
                Ok((id, m)) if id == org.id && visible(&org, &m) => {
                    if socket.send(Message::Text(json(&m).into())).await.is_err() {
                        return;
                    }
                }
                Ok(_) => {}
                // The client missed messages. Reconnecting makes it fetch the current state.
                Err(RecvError::Lagged(_)) | Err(RecvError::Closed) => break,
            },
            m = socket.recv() => match m {
                Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                Some(Ok(_)) => {}
            },
            _ = tick.tick() => {
                // Access can end while the connection is open.
                let member = app
                    .db
                    .count(
                        "SELECT COUNT(*) AS n FROM members m JOIN users u ON u.id = m.user_id WHERE m.org_id = ? AND m.user_id = ? AND u.disabled = 0",
                        params![&org.id, &org.auth.user.id],
                    )
                    .await;
                let session = match org.auth.session() {
                    Ok(id) => app.db.count("SELECT COUNT(*) AS n FROM sessions WHERE id = ?", params![id]).await,
                    Err(_) => match &org.auth.credential {
                        Credential::ApiToken { id, .. } => {
                            app.db
                                .count(
                                    "SELECT COUNT(*) AS n FROM api_tokens WHERE id = ? AND (expires_at IS NULL OR expires_at > ?)",
                                    params![id, now_ms()],
                                )
                                .await
                        }
                        Credential::Session { .. } => Ok(0),
                    },
                };
                if matches!((member, session), (Ok(0), _) | (_, Ok(0))) {
                    break;
                }
                if socket.send(Message::Ping(vec![].into())).await.is_err() {
                    return;
                }
            }
            () = app.shutdown.cancelled() => break,
        }
    }
    let _ = socket.send(Message::Close(Some(CloseFrame { code: 1012, reason: "reconnect".into() }))).await;
}

pub async fn healthz() -> &'static str {
    "ok"
}

pub async fn readyz(State(app): State<App>) -> (StatusCode, String) {
    // The scheduler wakes at least once a second; a large lag means it is stuck or overloaded.
    let lag = app.engine.lag_ms.load(Ordering::Relaxed);
    match tokio::time::timeout(Duration::from_secs(5), app.db.ping()).await {
        Ok(Ok(())) if lag < 120_000 => (StatusCode::OK, "ready".into()),
        Ok(Ok(())) => (StatusCode::SERVICE_UNAVAILABLE, format!("checks are {} seconds behind", lag / 1000)),
        _ => (StatusCode::SERVICE_UNAVAILABLE, "the database is not reachable".into()),
    }
}

pub async fn metrics(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let authorised = match &app.config.metrics_token {
        Some(t) => bearer(&headers)
            .is_some_and(|b| monitorly_security::token::constant_time_eq(b.as_bytes(), t.as_bytes())),
        // A proxy on this machine also connects from loopback, but it adds forwarding headers.
        None => {
            peer.ip().to_canonical().is_loopback()
                && !headers.contains_key("x-forwarded-for")
                && !headers.contains_key("forwarded")
        }
    };
    if !authorised {
        return Err(Error::Unauthenticated.into());
    }
    let mut out = String::new();
    let mut metric = |name: &str, kind: &str, help: &str, value: f64| {
        let _ = writeln!(
            out,
            "# HELP monitorly_{name} {help}\n# TYPE monitorly_{name} {kind}\nmonitorly_{name} {value}"
        );
    };
    let n = |v: usize| v as f64;
    metric(
        "uptime_seconds",
        "gauge",
        "Seconds since the server started.",
        app.started.elapsed().as_secs_f64(),
    );
    metric("monitors", "gauge", "Monitors known to the scheduler.", n(app.engine.len()));
    metric("checks_running", "gauge", "Checks running now.", n(app.engine.running.load(Ordering::Relaxed)));
    metric(
        "checks_waiting",
        "gauge",
        "Checks waiting for a free slot.",
        n(app.engine.waiting.load(Ordering::Relaxed)),
    );
    metric(
        "checks_skipped_total",
        "counter",
        "Checks skipped because the machine ran out of network ports or files.",
        n(app.engine.starved.load(Ordering::Relaxed)),
    );
    metric(
        "scheduler_lag_ms",
        "gauge",
        "How late the latest check started.",
        app.engine.lag_ms.load(Ordering::Relaxed) as f64,
    );
    metric(
        "writer_queue",
        "gauge",
        "Results waiting to be stored.",
        n(app.writer.queued.load(Ordering::Relaxed)),
    );
    metric(
        "results_written_total",
        "counter",
        "Results stored.",
        app.writer.written.load(Ordering::Relaxed) as f64,
    );
    metric(
        "results_dropped_total",
        "counter",
        "Results lost because the database could not keep up.",
        app.writer.dropped.load(Ordering::Relaxed) as f64,
    );
    metric("agents_online", "gauge", "Connected agents.", n(app.agents.online()));
    let pending =
        app.db.count("SELECT COUNT(*) AS n FROM deliveries WHERE status = 'pending'", vec![]).await?;
    metric("deliveries_pending", "gauge", "Notifications waiting to be sent.", pending as f64);
    let by_status = app
        .db
        .all("SELECT status, COUNT(*) AS n FROM monitors GROUP BY status", vec![], |r| {
            Ok((r.text("status")?, r.int("n")?))
        })
        .await?;
    out.push_str("# HELP monitorly_monitors_by_status Monitors per status.\n# TYPE monitorly_monitors_by_status gauge\n");
    for (s, n) in by_status {
        let _ = writeln!(out, "monitorly_monitors_by_status{{status=\"{s}\"}} {n}");
    }
    Ok(([(header::CONTENT_TYPE, "text/plain; version=0.0.4")], out).into_response())
}

#[derive(RustEmbed)]
#[folder = "../dashboard/dist"]
struct Dashboard;

/// Serves the embedded dashboard. Unknown paths get the page itself, which has its own router.
pub async fn dashboard(method: Method, uri: Uri) -> Response {
    if !matches!(method, Method::GET | Method::HEAD) {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let path = uri.path().trim_start_matches('/');
    let (name, file) = match Dashboard::get(path).filter(|_| !path.is_empty()) {
        Some(f) => (path, Some(f)),
        None if path.starts_with("app/") => return StatusCode::NOT_FOUND.into_response(),
        None => ("index.html", Dashboard::get("index.html")),
    };
    let Some(file) = file else {
        return (
            StatusCode::NOT_FOUND,
            "This build contains no dashboard. Run `pnpm build` in apps/dashboard and compile again.",
        )
            .into_response();
    };
    let kind = mime_guess::from_path(name).first_or_octet_stream();
    let kind = if kind.type_() == "text" { format!("{kind}; charset=utf-8") } else { kind.to_string() };
    // Bundled files have a hash in their name.
    let cache = if name.starts_with("app/") { "public, max-age=31536000, immutable" } else { "no-cache" };
    ([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, cache.to_owned())], file.data).into_response()
}
