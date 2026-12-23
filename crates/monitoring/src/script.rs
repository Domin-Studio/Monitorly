//! Scripts the machine's operator declared. The server only ever names one.

use std::{
    process::Stdio,
    time::{Duration, Instant},
};

use monitorly_core::check::{CheckOutcome, CheckStatus, FailureKind, ScriptCheck};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::Command,
};

use crate::{
    Run,
    net::{self, Fail, Result, clip, within},
};

const MAX_OUTPUT: usize = 16 * 1024;

/// Kills the script together with everything it started, unless it finished on its own.
struct Tree(Option<u32>);

impl Drop for Tree {
    fn drop(&mut self) {
        let Some(pid) = self.0 else { return };
        #[cfg(unix)]
        if let Some(pid) = i32::try_from(pid).ok().and_then(rustix::process::Pid::from_raw) {
            // The script leads its own process group, see `spawn` below.
            let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let _ = std::process::Command::new("taskkill.exe")
                .args(["/T", "/F", "/PID", &pid.to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .status();
        }
    }
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Keeps the first [`MAX_OUTPUT`] bytes in `out` and drains the rest so that the script never blocks.
async fn capture(mut stream: impl AsyncRead + Unpin, out: &mut Vec<u8>) {
    let mut buf = [0; 4096];
    while let Ok(n @ 1..) = stream.read(&mut buf).await {
        let room = MAX_OUTPUT - out.len();
        out.extend_from_slice(&buf[..n.min(room)]);
    }
}

pub(crate) async fn check(run: &Run<'_>, c: &ScriptCheck) -> Result<CheckOutcome> {
    let script = run.local.scripts.get(&c.name).ok_or_else(|| {
        Fail::blocked(format!("Script `{}` is not declared on this machine", clip(&c.name, 80)))
    })?;
    let (program, args) = script
        .command
        .split_first()
        .filter(|(p, _)| !p.is_empty())
        .ok_or_else(|| Fail::new(FailureKind::Internal, "The script has no command"))?;
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    // The agent's own settings, including its token, are none of the script's business.
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().to_uppercase().starts_with("MONITORLY_") {
            cmd.env_remove(key);
        }
    }
    cmd.envs(&script.env);
    #[cfg(unix)]
    cmd.process_group(0);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    run.stage("running the script");
    let started = Instant::now();
    // Slightly less than the check's deadline, so that the output so far can still be reported.
    let limit = run.remaining().saturating_sub(Duration::from_millis(50));
    let limit = script.timeout_secs.map_or(limit, |s| limit.min(Duration::from_secs(s)));
    let mut child = cmd.spawn().map_err(|e| {
        Fail::new(FailureKind::Internal, format!("Could not start the script: {}", clip(&e.to_string(), 120)))
    })?;
    let mut tree = Tree(child.id());
    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(Fail::new(FailureKind::Internal, "Could not read the script's output"));
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let exit = {
        let drain = async { tokio::join!(capture(stdout, &mut out), capture(stderr, &mut err)) };
        tokio::pin!(drain);
        let finished = within(limit, async {
            tokio::select! {
                exit = child.wait() => {
                    // A background process may hold the pipes open long after the script has ended.
                    let _ = within(Duration::from_millis(500), &mut drain).await;
                    exit
                }
                _ = &mut drain => child.wait().await,
            }
        });
        finished.await
    };
    let latency = started.elapsed();
    let text = |b: &[u8]| String::from_utf8_lossy(b).trim().to_owned();
    let (out, err) = (text(&out), text(&err));
    let output = if out.is_empty() { &err } else { &out };
    let first = clip(output.lines().next().unwrap_or_default(), 200);
    let mut details = std::collections::BTreeMap::new();
    if !output.is_empty() {
        details.insert("output".to_owned(), output.chars().take(4000).collect::<String>().into());
    }
    let Some(exit) = exit else {
        drop(tree);
        let message = format!("The script was stopped after {}", net::seconds(limit));
        return Err(Fail::new(FailureKind::Timeout, message).with_all(details));
    };
    tree.0 = None;
    let exit =
        exit.map_err(|_| Fail::new(FailureKind::Internal, "The script's exit code could not be read"))?;
    let or = |fallback: String| if first.is_empty() { fallback } else { first.clone() };
    let failed = Some(FailureKind::JobFailed);
    let (status, kind, message) = match exit.code() {
        Some(0) => (CheckStatus::Up, None, or("The script succeeded".into())),
        Some(1) => (CheckStatus::Degraded, failed, or("The script reported a warning".into())),
        Some(code) => (CheckStatus::Down, failed, or(format!("The script failed with exit code {code}"))),
        None => (CheckStatus::Down, failed, or("The script was terminated by a signal".into())),
    };
    if let Some(code) = exit.code() {
        details.insert("exit_code".into(), code.into());
    }
    Ok(net::outcome(status, kind, Some(latency), message, details))
}
