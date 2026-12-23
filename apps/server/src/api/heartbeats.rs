//! The heartbeat API that jobs and scripts call.

use std::time::Duration;

use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, header},
};
use monitorly_core::{Error, Result, check::CheckSpec, model::HeartbeatPhase, new_id, now_ms};
use monitorly_db::{clip, json, params};
use monitorly_security::token;
use serde::Deserialize;
use serde_json::{Value, json};

use super::monitors::signing_context;
use crate::{
    http::{ApiResult, ClientIp, bearer, user_agent},
    services::engine,
    state::App,
};

const MAX_METADATA: usize = 8 * 1024;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Beat {
    duration_ms: Option<i64>,
    exit_code: Option<i64>,
    message: String,
    metadata: Value,
}

/// JSON, or plain text which becomes the message, so `my-job 2>&1 | curl --data-binary @-` works.
fn parse(headers: &HeaderMap, body: &[u8]) -> Result<Beat> {
    let text = String::from_utf8_lossy(body);
    let text = text.trim();
    if text.is_empty() {
        return Ok(Beat::default());
    }
    let declared =
        headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|v| v.contains("json"));
    if declared || text.starts_with('{') {
        return serde_json::from_str(text)
            .map_err(|e| Error::field("body", format!("is not valid JSON: {e}")));
    }
    Ok(Beat { message: text.to_owned(), ..Beat::default() })
}

pub async fn success(
    state: State<App>,
    id: Path<String>,
    ip: ClientIp,
    h: HeaderMap,
    b: Bytes,
) -> ApiResult<Json<Value>> {
    receive(state.0, id.0, HeartbeatPhase::Success, ip, h, b).await
}

pub async fn start(
    state: State<App>,
    id: Path<String>,
    ip: ClientIp,
    h: HeaderMap,
    b: Bytes,
) -> ApiResult<Json<Value>> {
    receive(state.0, id.0, HeartbeatPhase::Start, ip, h, b).await
}

pub async fn fail(
    state: State<App>,
    id: Path<String>,
    ip: ClientIp,
    h: HeaderMap,
    b: Bytes,
) -> ApiResult<Json<Value>> {
    receive(state.0, id.0, HeartbeatPhase::Fail, ip, h, b).await
}

async fn receive(
    app: App,
    id: String,
    phase: HeartbeatPhase,
    ip: ClientIp,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<Json<Value>> {
    let now = now_ms();
    let minute = Duration::from_secs(60);
    let Some(t) = bearer(&headers) else { return Err(Error::Unauthenticated.into()) };
    let token_id = app
        .db
        .opt(
            "SELECT id FROM heartbeat_tokens WHERE token_hash = ? AND monitor_id = ? AND (expires_at IS NULL OR expires_at > ?)",
            params![token::hash(t), &id, now],
            |r| r.text("id"),
        )
        .await?;
    // The same answer for an unknown monitor and a wrong token.
    let Some(token_id) = token_id else {
        app.limiter.check(&format!("badbeat:{ip}"), 30, minute)?;
        return Err(Error::Unauthenticated.into());
    };
    app.limiter.check(&format!("beat:{id}"), 120, minute)?;
    let (spec, secret) = app
        .db
        .opt("SELECT spec, signing_secret FROM monitors WHERE id = ?", params![&id], |r| {
            Ok((r.json::<CheckSpec>("spec")?, r.opt_text("signing_secret")?))
        })
        .await?
        .ok_or(Error::NotFound("monitor"))?;
    let CheckSpec::Heartbeat(spec) = spec else { return Err(Error::NotFound("monitor").into()) };
    let header_text = |n: &str| headers.get(n).and_then(|v| v.to_str().ok());
    let signed = match (header_text("x-monitorly-signature"), header_text("x-monitorly-timestamp")) {
        (Some(signature), Some(at)) => {
            let secret = app.vault.decrypt(&secret.unwrap_or_default(), &signing_context(&id))?;
            let valid = at
                .parse()
                .is_ok_and(|at| token::verify_signature(secret.as_bytes(), at, &body, signature, now));
            if !valid {
                return Err(Error::Forbidden(
                    "the signature is not valid or the timestamp is more than five minutes off".into(),
                )
                .into());
            }
            true
        }
        _ if spec.require_signature => {
            return Err(Error::Forbidden("this monitor only accepts signed heartbeats".into()).into());
        }
        _ => false,
    };
    let mut b = parse(&headers, &body)?;
    if b.duration_ms.is_some_and(|d| !(0..=366 * 86_400_000).contains(&d)) {
        return Err(Error::field("duration_ms", "is out of range").into());
    }
    if !(b.metadata.is_null() || b.metadata.is_object()) || json(&b.metadata).len() > MAX_METADATA {
        return Err(Error::field("metadata", "must be an object of at most 8 KiB").into());
    }
    let mut phase = phase;
    if phase == HeartbeatPhase::Success && b.exit_code.is_some_and(|c| c != 0) {
        phase = HeartbeatPhase::Fail;
    }
    b.message = clip(&b.message, 500);
    if b.duration_ms.is_none() && phase != HeartbeatPhase::Start {
        b.duration_ms = engine::run_time(&app, &id, now).await;
    }
    if phase == HeartbeatPhase::Fail
        && b.message.is_empty()
        && let Some(c) = b.exit_code
    {
        b.message = format!("The job ended with exit code {c}");
    }
    app.db
        .exec(
            "INSERT INTO heartbeats (id, monitor_id, phase, at, duration_ms, exit_code, message, metadata, ip, user_agent, signed) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                new_id("hbe"),
                &id,
                phase.as_str(),
                now,
                b.duration_ms,
                b.exit_code,
                &b.message,
                json(&b.metadata),
                ip.to_string(),
                user_agent(&headers),
                signed
            ],
        )
        .await?;
    app.db.exec("UPDATE heartbeat_tokens SET last_used_at = ? WHERE id = ?", params![now, token_id]).await?;
    let r = engine::heartbeat(&app, &id, phase, now, b.duration_ms, &b.message).await?;
    Ok(Json(json!({ "ok": true, "status": r.status, "next_expected_at": r.next_expected_at })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bodies() {
        let none = HeaderMap::new();
        assert_eq!(parse(&none, b"").unwrap().message, "");
        assert_eq!(parse(&none, b"backup finished\n").unwrap().message, "backup finished");
        assert_eq!(parse(&none, br#"{"exit_code":3}"#).unwrap().exit_code, Some(3));
        let mut h = HeaderMap::new();
        h.insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
        assert!(parse(&h, b"oops").is_err());
    }
}
