//! A small status file, so that `status` and `healthcheck` need no open port.

use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use monitorly_core::{Millis, now_ms};
use serde::{Deserialize, Serialize};

/// The file is rewritten every 30 seconds; older than this means the agent is gone or stuck.
pub const STALE_MS: i64 = 90_000;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub pid: u32,
    pub version: String,
    pub server: String,
    pub agent_name: Option<String>,
    pub connected: bool,
    /// When `connected` last changed.
    pub since: Millis,
    pub last_error: Option<String>,
    pub running: usize,
    pub waiting: usize,
    pub completed: u64,
    pub refused: u64,
    pub dropped: u64,
    pub started_at: Millis,
    pub updated_at: Millis,
    pub stopped: bool,
}

pub fn file(dir: &Path) -> PathBuf {
    dir.join("status.json")
}

impl State {
    pub fn write(&self, dir: &Path) -> Result<()> {
        let path = file(dir);
        fs::create_dir_all(dir).with_context(|| format!("could not create {}", dir.display()))?;
        let tmp = dir.join(".status.json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(self)?)
            .and_then(|()| fs::rename(&tmp, &path))
            .with_context(|| format!("could not write {}", path.display()))
    }

    pub fn read(dir: &Path) -> Result<Self> {
        let path = file(dir);
        let data = fs::read(&path)
            .with_context(|| format!("no agent status at {}; is the agent running?", path.display()))?;
        serde_json::from_slice(&data).with_context(|| format!("{} is not readable", path.display()))
    }

    /// `Err` explains why the agent is not healthy.
    pub fn health(&self, now: Millis) -> Result<(), String> {
        if self.stopped {
            return Err("the agent was stopped".into());
        }
        if now - self.updated_at > STALE_MS {
            return Err(format!("the agent has not reported for {} s", (now - self.updated_at) / 1000));
        }
        if !self.connected {
            let why = self.last_error.as_deref().unwrap_or("still connecting");
            return Err(format!("not connected to {}: {why}", self.server));
        }
        Ok(())
    }

    pub fn describe(&self) -> String {
        let now = now_ms();
        let ago = |t: Millis| duration((now - t).max(0) / 1000);
        let state = match self.health(now) {
            Ok(()) => format!("connected for {}", ago(self.since)),
            Err(e) => e,
        };
        let mut rows = vec![
            ("Status", state),
            ("Server", self.server.clone()),
            ("Agent", self.agent_name.clone().unwrap_or_else(|| "not known yet".into())),
            ("Version", self.version.clone()),
            ("Process", format!("{}, started {} ago", self.pid, ago(self.started_at))),
            (
                "Checks",
                format!("{} completed, {} refused, {} running", self.completed, self.refused, self.running),
            ),
            ("Unsent", format!("{} waiting, {} discarded", self.waiting, self.dropped)),
        ];
        if let Some(e) = self.last_error.as_ref().filter(|_| self.connected) {
            rows.push(("Last error", e.clone()));
        }
        rows.iter().map(|(k, v)| format!("{k:<11} {v}\n")).collect()
    }
}

fn duration(secs: i64) -> String {
    match secs {
        0..60 => format!("{secs} s"),
        60..3_600 => format!("{} min", secs / 60),
        3_600..172_800 => format!("{} h {} min", secs / 3_600, secs % 3_600 / 60),
        _ => format!("{} days", secs / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_needs_a_fresh_connected_state() {
        let dir = tempfile::tempdir().unwrap();
        assert!(State::read(dir.path()).unwrap_err().to_string().contains("is the agent running"));
        let now = now_ms();
        let s = State { connected: true, updated_at: now, ..State::default() };
        s.write(dir.path()).unwrap();
        s.write(dir.path()).unwrap();
        let s = State::read(dir.path()).unwrap();
        assert!(s.health(now).is_ok());
        assert!(s.health(now + STALE_MS + 1).is_err());
        assert!(State { stopped: true, ..s.clone() }.health(now).is_err());
        let e = State { connected: false, last_error: Some("refused".into()), ..s }.health(now);
        assert!(e.unwrap_err().contains("refused"));
        assert_eq!(duration(3_700), "1 h 1 min");
    }
}
