//! Live data the server hands to the renderer. Contains only what is safe to publish.

use std::collections::BTreeMap;

use monitorly_core::{Millis, model::MonitorStatus};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PageData {
    pub generated_at: Millis,
    pub monitors: BTreeMap<String, PublicMonitor>,
    /// Newest first; includes resolved incidents within the history window.
    pub incidents: Vec<PublicIncident>,
    pub maintenance: Vec<PublicMaintenance>,
    pub announcements: Vec<PublicAnnouncement>,
    /// Plugin block output keyed by block ID.
    pub plugin_blocks: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicMonitor {
    pub id: String,
    pub name: String,
    pub status: MonitorStatus,
    pub latency_ms: Option<f64>,
    /// Oldest first, one entry per day, up to 365.
    pub days: Vec<DayUptime>,
    /// Uptime percentage per period in days (1, 7, 30, 90, 365).
    pub uptime: BTreeMap<u16, Option<f64>>,
    /// Oldest first.
    pub latency: Vec<LatencyPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DayUptime {
    /// `YYYY-MM-DD`.
    pub date: String,
    /// `None` without data.
    pub uptime_pct: Option<f64>,
    pub downtime_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LatencyPoint {
    pub at: Millis,
    pub avg_ms: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicIncident {
    pub id: String,
    pub title: String,
    pub status: String,
    pub severity: String,
    pub started_at: Millis,
    pub resolved_at: Option<Millis>,
    pub monitors: Vec<String>,
    /// Newest first.
    pub updates: Vec<PublicUpdate>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicUpdate {
    pub status: String,
    pub message: String,
    pub at: Millis,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicMaintenance {
    pub id: String,
    pub title: String,
    pub description: String,
    pub status: String,
    pub starts_at: Millis,
    pub ends_at: Millis,
    pub monitors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicAnnouncement {
    pub provider_id: String,
    pub provider: String,
    pub kind: String,
    pub title: String,
    pub state: String,
    pub url: Option<String>,
    pub starts_at: Millis,
    pub ends_at: Option<Millis>,
}
