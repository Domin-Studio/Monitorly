//! Heartbeats from scripts and scheduled jobs.

use std::{ffi::OsString, path::PathBuf, time::Duration};

use anyhow::{Context, Result, bail};
use clap::Args;
use monitorly_core::now_ms;
use monitorly_security::token::sign;
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};
use url::Url;

use crate::api::{api_error, endpoint, http_client, unreachable};

#[derive(Args, Clone)]
pub struct Auth {
    /// Heartbeat token of the monitor. Prefer the environment variable: arguments are visible to
    /// other users
    #[arg(long, env = "MONITORLY_HEARTBEAT_TOKEN", hide_env_values = true)]
    token: Option<String>,
    /// File that contains the heartbeat token
    #[arg(long, value_name = "FILE", conflicts_with = "token")]
    token_file: Option<PathBuf>,
    /// Sign requests with this secret, for monitors that require signatures
    #[arg(long, env = "MONITORLY_HEARTBEAT_SECRET", hide_env_values = true, value_name = "SECRET")]
    signing_secret: Option<String>,
}

pub struct Sender {
    client: Client,
    server: Url,
    monitor: String,
    token: String,
    secret: Option<String>,
}

impl Sender {
    pub fn new(server: Url, monitor: &str, auth: &Auth) -> Result<Self> {
        let token = match (&auth.token_file, &auth.token) {
            (Some(f), _) => {
                std::fs::read_to_string(f).with_context(|| format!("could not read {}", f.display()))?
            }
            (None, Some(t)) => t.clone(),
            (None, None) => bail!("no heartbeat token; set MONITORLY_HEARTBEAT_TOKEN or use --token-file"),
        };
        let secret = auth.signing_secret.as_ref().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
        Ok(Self {
            client: http_client()?,
            server,
            monitor: monitor.to_owned(),
            token: token.trim().to_owned(),
            secret,
        })
    }

    /// Sends one event, repeating it when the failure is likely to be temporary.
    pub async fn send(&self, phase: &str, body: &Value, attempts: u32, limit: Duration) -> Result<Value> {
        let url = endpoint(&self.server, &["heartbeat", &self.monitor, phase]);
        let body = body.to_string();
        let mut n = 1;
        loop {
            let mut req = self
                .client
                .post(url.clone())
                .timeout(limit)
                .bearer_auth(&self.token)
                .header("content-type", "application/json")
                .body(body.clone());
            if let Some(s) = &self.secret {
                let ts = now_ms();
                req = req
                    .header("x-monitorly-timestamp", ts.to_string())
                    .header("x-monitorly-signature", sign(s.as_bytes(), ts, body.as_bytes()));
            }
            let (error, temporary) = match req.send().await {
                Err(e) => (unreachable(&self.server, &e), true),
                Ok(r) => {
                    let status = r.status();
                    let data = r.bytes().await.unwrap_or_default();
                    if status.is_success() {
                        return Ok(serde_json::from_slice(&data).unwrap_or_default());
                    }
                    let temporary = status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS;
                    let e = if status == StatusCode::UNAUTHORIZED {
                        anyhow::anyhow!("the server does not accept this heartbeat token or signature")
                    } else {
                        api_error(&self.server, status, &data)
                    };
                    (e, temporary)
                }
            };
            if !temporary || n >= attempts {
                return Err(error);
            }
            tokio::time::sleep(Duration::from_secs(u64::from(n))).await;
            n += 1;
        }
    }
}

/// Runs `command` and reports it. The job matters more than its monitoring: whatever goes wrong with
/// Monitorly is a warning, and the exit code is always the job's own.
pub async fn run(sender: Result<Sender>, command: &[OsString]) -> i32 {
    let warn = |e: anyhow::Error| eprintln!("monitorly: heartbeat not sent: {e:#}");
    let sender = match sender {
        Ok(s) => Some(s),
        Err(e) => {
            warn(e);
            None
        }
    };
    let started = std::time::Instant::now();
    // Sent alongside the job, so that a slow network does not delay it.
    let start = async {
        if let Some(s) = &sender
            && let Err(e) = s.send("start", &json!({}), 1, Duration::from_secs(5)).await
        {
            warn(e);
        }
    };
    let ((), result) = tokio::join!(start, execute(command));
    let (code, message) = match result {
        Ok(c) => (c, String::new()),
        Err(e) => {
            let program = command.first().map(|c| c.to_string_lossy().into_owned()).unwrap_or_default();
            let m = format!("could not start {program}: {e}");
            eprintln!("monitorly: {m}");
            // The codes a shell uses for "not found" and "cannot execute".
            (if e.kind() == std::io::ErrorKind::NotFound { 127 } else { 126 }, m)
        }
    };
    if let Some(s) = &sender {
        let mut body = json!({
            "duration_ms": i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX),
            "exit_code": code,
        });
        if !message.is_empty() {
            body["message"] = message.into();
        }
        let phase = if code == 0 { "success" } else { "fail" };
        if let Err(e) = s.send(phase, &body, 3, Duration::from_secs(10)).await {
            warn(e);
        }
    }
    code
}

#[cfg(unix)]
async fn execute(command: &[OsString]) -> std::io::Result<i32> {
    use std::os::unix::process::ExitStatusExt;
    use tokio::signal::unix::{SignalKind, signal};

    let mut child = spawn(command)?;
    // A terminal delivers Ctrl-C to the job directly; this process only has to outlive it. SIGTERM
    // reaches this process alone, so it is passed on.
    let (mut int, mut term) = (signal(SignalKind::interrupt())?, signal(SignalKind::terminate())?);
    let status = loop {
        tokio::select! {
            s = child.wait() => break s?,
            _ = int.recv() => {}
            _ = term.recv() => {
                let pid = child.id().and_then(|p| i32::try_from(p).ok()).and_then(rustix::process::Pid::from_raw);
                if let Some(pid) = pid {
                    let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
                }
            }
        }
    };
    Ok(status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or(0)))
}

#[cfg(windows)]
async fn execute(command: &[OsString]) -> std::io::Result<i32> {
    let mut child = spawn(command)?;
    // The console delivers Ctrl-C to the job as well; this process only has to outlive it.
    let mut int = tokio::signal::windows::ctrl_c()?;
    loop {
        tokio::select! {
            s = child.wait() => return Ok(s?.code().unwrap_or(1)),
            _ = int.recv() => {}
        }
    }
}

fn spawn(command: &[OsString]) -> std::io::Result<tokio::process::Child> {
    let (program, args) =
        command.split_first().ok_or_else(|| std::io::Error::other("no command was given"))?;
    tokio::process::Command::new(program)
        .args(args)
        // The job has no use for the credential.
        .env_remove("MONITORLY_HEARTBEAT_TOKEN")
        .env_remove("MONITORLY_HEARTBEAT_SECRET")
        .spawn()
}
