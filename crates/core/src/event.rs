//! Events flow from the engine to live dashboards, notification rules and automations.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Millis, new_id, now_ms};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EventKind {
    #[serde(rename = "monitor.down")]
    MonitorDown,
    #[serde(rename = "monitor.up")]
    MonitorUp,
    /// Slow responses or another soft threshold.
    #[serde(rename = "monitor.degraded")]
    MonitorDegraded,
    #[serde(rename = "certificate.expiring")]
    CertificateExpiring,
    #[serde(rename = "domain.expiring")]
    DomainExpiring,
    #[serde(rename = "heartbeat.missed")]
    HeartbeatMissed,
    #[serde(rename = "heartbeat.failed")]
    HeartbeatFailed,
    #[serde(rename = "agent.offline")]
    AgentOffline,
    #[serde(rename = "agent.online")]
    AgentOnline,
    #[serde(rename = "incident.created")]
    IncidentCreated,
    #[serde(rename = "incident.updated")]
    IncidentUpdated,
    #[serde(rename = "incident.resolved")]
    IncidentResolved,
    #[serde(rename = "maintenance.scheduled")]
    MaintenanceScheduled,
    #[serde(rename = "maintenance.started")]
    MaintenanceStarted,
    #[serde(rename = "maintenance.completed")]
    MaintenanceCompleted,
    #[serde(rename = "provider.incident")]
    ProviderIncident,
    #[serde(rename = "provider.maintenance")]
    ProviderMaintenance,
    #[serde(rename = "provider.resolved")]
    ProviderResolved,
    #[serde(rename = "test")]
    Test,
}

impl EventKind {
    pub const ALL: &'static [EventKind] = &[
        Self::MonitorDown,
        Self::MonitorUp,
        Self::MonitorDegraded,
        Self::CertificateExpiring,
        Self::DomainExpiring,
        Self::HeartbeatMissed,
        Self::HeartbeatFailed,
        Self::AgentOffline,
        Self::AgentOnline,
        Self::IncidentCreated,
        Self::IncidentUpdated,
        Self::IncidentResolved,
        Self::MaintenanceScheduled,
        Self::MaintenanceStarted,
        Self::MaintenanceCompleted,
        Self::ProviderIncident,
        Self::ProviderMaintenance,
        Self::ProviderResolved,
        Self::Test,
    ];

    pub fn as_str(self) -> String {
        match serde_json::to_value(self) {
            Ok(Value::String(s)) => s,
            _ => String::new(),
        }
    }

    /// Recovery events close what an earlier event opened.
    pub fn is_recovery(self) -> bool {
        matches!(
            self,
            Self::MonitorUp
                | Self::AgentOnline
                | Self::IncidentResolved
                | Self::MaintenanceCompleted
                | Self::ProviderResolved
        )
    }

    pub fn severity(self) -> Severity {
        match self {
            Self::MonitorDown | Self::HeartbeatMissed | Self::HeartbeatFailed | Self::AgentOffline => {
                Severity::Critical
            }
            Self::MonitorDegraded
            | Self::CertificateExpiring
            | Self::DomainExpiring
            | Self::IncidentCreated
            | Self::ProviderIncident => Severity::Warning,
            _ => Severity::Info,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Warning,
    Critical,
}

/// The single event shape used by notifications, webhooks, automations and plugins.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub id: String,
    pub kind: EventKind,
    pub org_id: String,
    pub at: Millis,
    pub severity: Severity,
    /// Short headline, e.g. `API gateway is down`.
    pub title: String,
    /// One or two sentences of detail.
    pub message: String,
    #[serde(default)]
    pub monitor: Option<EventMonitor>,
    #[serde(default)]
    pub incident_id: Option<String>,
    /// Groups events about the same problem; used for deduplication and for closing alerts.
    pub subject: String,
    /// Link into the dashboard.
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub data: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EventMonitor {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub target: String,
    #[serde(default)]
    pub group_id: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

impl Event {
    pub fn new(kind: EventKind, org_id: &str, subject: &str, title: impl Into<String>) -> Self {
        Self {
            id: new_id("evt"),
            kind,
            org_id: org_id.to_owned(),
            at: now_ms(),
            severity: kind.severity(),
            title: title.into(),
            message: String::new(),
            monitor: None,
            incident_id: None,
            subject: subject.to_owned(),
            url: None,
            data: Value::Null,
        }
    }
}

/// Messages pushed to dashboards over `GET /api/v1/live`.
#[allow(clippy::large_enum_variant)] // Messages are short-lived; boxing would only add noise.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LiveMessage {
    MonitorResult {
        monitor_id: String,
        location: String,
        at: Millis,
        /// Monitor status after this result was applied.
        status: String,
        check: crate::check::CheckStatus,
        latency_ms: Option<f64>,
        message: String,
    },
    Event {
        event: Event,
    },
    AgentMetrics {
        agent_id: String,
        metrics: crate::agent::HostMetrics,
    },
    /// Something in this collection changed; refetch it. E.g. `monitors`, `incidents`, `agents`.
    Changed {
        collection: String,
        id: Option<String>,
    },
}
