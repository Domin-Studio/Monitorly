//! Reports the start and the result of a job to a heartbeat monitor.
//!
//! Variables: `MONITORLY_URL`, `MONITORLY_MONITOR`, `MONITORLY_HEARTBEAT_TOKEN` and, for signed
//! reports, `MONITORLY_HEARTBEAT_SECRET`. Start it with `cargo run`.

use std::{
    env,
    error::Error,
    thread::sleep,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::Sha256;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn send(event: &str, details: &Value) -> Result<()> {
    let (url, monitor) = (env::var("MONITORLY_URL")?, env::var("MONITORLY_MONITOR")?);
    let token = env::var("MONITORLY_HEARTBEAT_TOKEN")?;
    let body = details.to_string();
    let mut request = ureq::post(format!("{}/api/v1/heartbeat/{monitor}/{event}", url.trim_end_matches('/')))
        .config()
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json");
    if let Ok(secret) = env::var("MONITORLY_HEARTBEAT_SECRET") {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
        let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes())?;
        mac.update(format!("{timestamp}.{body}").as_bytes());
        request = request
            .header("x-monitorly-timestamp", timestamp.to_string())
            .header("x-monitorly-signature", format!("v1={}", hex::encode(mac.finalize().into_bytes())));
    }
    request.send(&body)?;
    Ok(())
}

/// Sends one report. Monitoring must not break the job, so problems are only printed.
fn report(event: &str, details: Value) {
    for attempt in 1..=3 {
        match send(event, &details) {
            Ok(()) => return,
            Err(e) if attempt == 3 => eprintln!("The {event} report was not delivered: {e}"),
            Err(_) => sleep(Duration::from_secs(attempt)),
        }
    }
}

/// The job. Its result becomes the report.
fn job() -> Result<Value> {
    let total: u64 = (0..1_000_000).sum();
    Ok(json!({ "message": "Calculated a sum", "metadata": { "total": total } }))
}

fn main() -> Result<()> {
    report("start", json!({}));
    match job() {
        Ok(details) => {
            report("success", details);
            Ok(())
        }
        Err(e) => {
            report("fail", json!({ "message": e.to_string() }));
            Err(e)
        }
    }
}
