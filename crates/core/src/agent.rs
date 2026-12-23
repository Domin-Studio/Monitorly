//! JSON messages exchanged over the agent WebSocket (`GET /api/v1/agent/connect`).
//!
//! The server owns the schedule; an agent only executes the checks it is handed, and only when its
//! *local* policy allows them. There is deliberately no "run this command" message.

use serde::{Deserialize, Serialize};

use crate::{
    Millis,
    check::{CheckOutcome, CheckSpec},
};

pub const PROTOCOL_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentMessage {
    /// First message after connecting.
    Hello {
        protocol: u32,
        version: String,
        hostname: String,
        os: String,
        arch: String,
        /// Check kinds the local policy permits.
        allowed_kinds: Vec<String>,
        /// Script names (never their commands) available for `script` checks.
        scripts: Vec<String>,
    },
    Result {
        task_id: String,
        monitor_id: String,
        started_at: Millis,
        outcome: CheckOutcome,
    },
    /// Sent every 30 seconds, buffered while disconnected.
    Metrics(HostMetrics),
    Pong {
        nonce: u64,
    },
}

#[allow(clippy::large_enum_variant)] // Messages are short-lived; boxing would only add noise.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    Welcome {
        agent_id: String,
        name: String,
        server_version: String,
    },
    Run {
        task_id: String,
        monitor_id: String,
        timeout_ms: u64,
        spec: CheckSpec,
    },
    Ping {
        nonce: u64,
    },
    /// The connection is about to close; `retry` is false when the token was revoked.
    Goodbye {
        reason: String,
        retry: bool,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HostMetrics {
    pub at: Millis,
    pub cpu_pct: f64,
    pub memory_used: u64,
    pub memory_total: u64,
    pub swap_used: u64,
    pub swap_total: u64,
    pub load1: f64,
    pub net_rx_bps: f64,
    pub net_tx_bps: f64,
    pub uptime_secs: u64,
    pub disks: Vec<DiskMetrics>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DiskMetrics {
    pub mount: String,
    pub used: u64,
    pub total: u64,
}
