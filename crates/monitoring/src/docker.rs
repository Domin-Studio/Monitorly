//! Docker container state through the Engine API.
//!
//! The endpoint comes from the machine's operator, not from the monitor, so it is not subject to the
//! network policy.

use std::time::Instant;

use bytes::Bytes;
use http_body_util::{BodyExt, Empty, Limited};
use hyper::{Request, header};
use hyper_util::rt::TokioIo;
use monitorly_core::check::{CheckOutcome, CheckStatus, DockerCheck, FailureKind};
use serde_json::Value;
use tokio::net::TcpStream;

use crate::{
    Run,
    net::{self, BoxIo, Fail, Result, clip},
};

fn unreachable(why: &str) -> Fail {
    Fail::new(FailureKind::Internal, format!("Could not reach Docker: {why}"))
}

async fn open(endpoint: &str) -> Result<BoxIo> {
    let io = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::NotFound => unreachable("the socket does not exist; is Docker running?"),
        std::io::ErrorKind::PermissionDenied => {
            unreachable("permission denied; add this user to the docker group")
        }
        _ => unreachable(&clip(&e.to_string(), 120)),
    };
    if let Some(addr) = endpoint.strip_prefix("http://").or_else(|| endpoint.strip_prefix("tcp://")) {
        let addr = addr.trim_end_matches('/');
        let addr = if addr.rsplit(':').next().is_some_and(|p| p.parse::<u16>().is_ok()) {
            addr.to_owned()
        } else {
            format!("{addr}:2375")
        };
        return Ok(Box::new(TcpStream::connect(addr).await.map_err(io)?));
    }
    if endpoint.starts_with("https://") {
        return Err(unreachable("https endpoints are not supported; use the local socket"));
    }
    #[cfg(windows)]
    {
        let path = endpoint.strip_prefix("npipe://").unwrap_or(endpoint).replace('/', "\\");
        let pipe = tokio::net::windows::named_pipe::ClientOptions::new().open(path).map_err(io)?;
        Ok(Box::new(pipe))
    }
    #[cfg(not(windows))]
    {
        let path = endpoint.strip_prefix("unix://").unwrap_or(endpoint);
        Ok(Box::new(tokio::net::UnixStream::connect(path).await.map_err(io)?))
    }
}

pub(crate) async fn check(run: &Run<'_>, c: &DockerCheck) -> Result<CheckOutcome> {
    let endpoint = run.local.docker.as_deref().map(str::trim).filter(|e| !e.is_empty());
    let endpoint = endpoint.ok_or_else(|| Fail::blocked("Docker checks are not enabled on this machine"))?;
    // The name becomes part of a request path.
    let name = c.container.trim().trim_start_matches('/');
    if name.is_empty()
        || !name.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
        || name.starts_with('.')
    {
        return Err(Fail::protocol(format!("`{}` is not a container name", clip(&c.container, 80))));
    }
    run.stage("waiting for Docker");
    let started = Instant::now();
    let stream = open(endpoint).await?;
    let failed = |e: hyper::Error| unreachable(&clip(&e.to_string(), 120));
    let (mut tx, conn) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await.map_err(failed)?;
    let request = Request::get(format!("/containers/{name}/json"))
        .header(header::HOST, "docker")
        .body(Empty::<Bytes>::new())
        .map_err(|e| unreachable(&e.to_string()))?;
    let exchange = async {
        let response = tx.send_request(request).await.map_err(failed)?;
        let status = response.status().as_u16();
        let body = Limited::new(response.into_body(), 4 << 20).collect().await;
        Ok::<_, Fail>((status, body.map_err(|_| unreachable("the answer was cut off"))?.to_bytes()))
    };
    tokio::pin!(exchange, conn);
    let (status, body) = tokio::select! {
        done = &mut exchange => done?,
        // The connection may end first; the response is then already buffered or lost.
        _ = &mut conn => exchange.await?,
    };
    match status {
        200 => {}
        404 => return Err(Fail::new(FailureKind::Status, format!("There is no container named {name}"))),
        403 => return Err(unreachable("the endpoint does not allow reading containers")),
        _ => return Err(unreachable(&format!("it answered with status {status}"))),
    }
    let v: Value = serde_json::from_slice(&body).map_err(|_| unreachable("the answer is not valid JSON"))?;
    judge(c, name, &v).map(|mut o| {
        o.latency_ms = Some(net::ms(started.elapsed()));
        o
    })
}

fn judge(c: &DockerCheck, name: &str, v: &Value) -> Result<CheckOutcome> {
    let state = &v["State"];
    let status = state["Status"].as_str().ok_or_else(|| unreachable("the answer has no container state"))?;
    let health = state["Health"]["Status"].as_str().filter(|h| *h != "none" && !h.is_empty());
    let exit = state["ExitCode"].as_i64();
    let mut details = std::collections::BTreeMap::from([("state".to_owned(), Value::from(clip(status, 40)))]);
    for (key, value) in [
        ("health", health.map(Value::from)),
        ("image", v["Config"]["Image"].as_str().map(|s| clip(s, 200).into())),
        ("restart_count", v["RestartCount"].as_i64().map(Value::from)),
        (
            "started_at",
            state["StartedAt"].as_str().and_then(|s| {
                let at = chrono::DateTime::parse_from_rfc3339(s).ok()?.timestamp_millis();
                (at > 0).then(|| at.into())
            }),
        ),
        ("exit_code", exit.filter(|_| status == "exited" || status == "dead").map(Value::from)),
    ] {
        if let Some(value) = value {
            details.insert(key.into(), value);
        }
    }
    let problem = if status != "running" {
        Some(match exit {
            Some(code) if status == "exited" => format!("Container {name} has exited with code {code}"),
            _ => format!("Container {name} is {}", clip(status, 40)),
        })
    } else if c.require_healthy && health == Some("unhealthy") {
        Some(format!("Container {name} is unhealthy"))
    } else {
        None
    };
    Ok(match (problem, health) {
        (Some(message), _) => {
            net::outcome(CheckStatus::Down, Some(FailureKind::Status), None, message, details)
        }
        (None, Some(health)) => net::outcome(
            CheckStatus::Up,
            None,
            None,
            format!("Container {name} is running ({health})"),
            details,
        ),
        (None, None) => {
            net::outcome(CheckStatus::Up, None, None, format!("Container {name} is running"), details)
        }
    })
}
