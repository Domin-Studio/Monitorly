//! Resources as returned by the REST API. Secrets never appear in these types.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Millis, check::CheckSpec, event::EventKind, permission::Role};

/// Cursor page returned by every list endpoint.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Page<T> {
    pub data: Vec<T>,
    pub next_cursor: Option<String>,
}

impl<T> From<Vec<T>> for Page<T> {
    fn from(data: Vec<T>) -> Self {
        Self { data, next_cursor: None }
    }
}

macro_rules! text_enum {
    ($(#[$m:meta])* $name:ident { $($v:ident => $s:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name { $(#[serde(rename = $s)] $v),+ }
        impl $name {
            pub fn as_str(self) -> &'static str { match self { $(Self::$v => $s),+ } }
            pub fn parse(s: &str) -> Option<Self> { match s { $($s => Some(Self::$v),)+ _ => None } }
        }
    };
}

text_enum!(MonitorStatus {
    Pending => "pending",
    Up => "up",
    Degraded => "degraded",
    Down => "down",
    Maintenance => "maintenance",
    Paused => "paused",
});

text_enum!(
    /// How results from several locations combine into one status.
    Quorum { Any => "any", Majority => "majority", All => "all" }
);

text_enum!(IncidentStatus {
    Investigating => "investigating",
    Identified => "identified",
    Monitoring => "monitoring",
    Resolved => "resolved",
});

text_enum!(IncidentSeverity { Minor => "minor", Major => "major", Critical => "critical" });

text_enum!(MaintenanceStatus {
    Scheduled => "scheduled",
    InProgress => "in_progress",
    Completed => "completed",
    Cancelled => "cancelled",
});

text_enum!(HeartbeatPhase { Start => "start", Success => "success", Fail => "fail" });

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    pub email: String,
    pub name: String,
    pub email_verified: bool,
    pub totp_enabled: bool,
    /// Manages instance settings, plugins and registration policy.
    pub instance_admin: bool,
    pub disabled: bool,
    pub timezone: String,
    pub created_at: Millis,
    pub last_login_at: Option<Millis>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Organisation {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub created_at: Millis,
    /// The caller's role.
    pub role: Option<Role>,
    pub settings: OrgSettings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct OrgSettings {
    /// Raw check results; aggregates are kept according to the two settings below.
    pub raw_retention_days: u32,
    pub hourly_retention_days: u32,
    pub daily_retention_days: u32,
    pub auto_incidents: bool,
    /// Open an automatic incident only after a monitor has been down this long.
    pub auto_incident_delay_secs: u32,
    pub auto_resolve_incidents: bool,
    pub auto_incident_severity: IncidentSeverity,
    /// Dashboard layout: ordered widget identifiers with their sizes.
    pub overview_layout: Value,
    /// Colours of the dashboard for everyone who has not chosen their own: empty for the built-in ones,
    /// `preset:<name>` or the ID of a theme.
    pub dashboard_theme: String,
}

impl Default for OrgSettings {
    fn default() -> Self {
        Self {
            raw_retention_days: 14,
            hourly_retention_days: 120,
            daily_retention_days: 1100,
            auto_incidents: true,
            auto_incident_delay_secs: 0,
            auto_resolve_incidents: true,
            auto_incident_severity: IncidentSeverity::Major,
            overview_layout: Value::Null,
            dashboard_theme: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Member {
    pub user_id: String,
    pub email: String,
    pub name: String,
    pub role: Role,
    pub joined_at: Millis,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Invitation {
    pub id: String,
    pub email: String,
    pub role: Role,
    pub invited_by: String,
    pub created_at: Millis,
    pub expires_at: Millis,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub ip: String,
    pub user_agent: String,
    pub created_at: Millis,
    pub last_seen_at: Millis,
    pub expires_at: Millis,
    pub current: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiToken {
    pub id: String,
    pub name: String,
    /// First characters, to recognise a token.
    pub prefix: String,
    pub scopes: Vec<String>,
    pub created_by: String,
    pub created_at: Millis,
    pub expires_at: Option<Millis>,
    pub last_used_at: Option<Millis>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitorGroup {
    pub id: String,
    pub name: String,
    pub description: String,
    pub position: i64,
    pub created_at: Millis,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Monitor {
    pub id: String,
    pub org_id: String,
    pub name: String,
    pub description: String,
    pub group_id: Option<String>,
    pub tags: Vec<String>,
    pub spec: CheckSpec,
    pub settings: MonitorSettings,
    pub enabled: bool,
    pub status: MonitorStatus,
    pub status_since: Millis,
    pub last_check_at: Option<Millis>,
    pub last_latency_ms: Option<f64>,
    pub last_message: String,
    /// Facts from the latest check, e.g. `cert_expires_at`, `domain_expires_at`, `cpu_pct`.
    pub last_details: Value,
    pub created_at: Millis,
    pub updated_at: Millis,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MonitorSettings {
    pub interval_secs: u32,
    pub timeout_ms: u64,
    /// Immediate re-checks before a run counts as failed.
    pub retries: u32,
    pub retry_interval_secs: u32,
    /// Consecutive failed runs before the monitor is down.
    pub failure_threshold: u32,
    /// Consecutive successful runs before a down monitor recovers.
    pub recovery_threshold: u32,
    /// `server` for the main server, otherwise agent IDs.
    pub locations: Vec<String>,
    /// Locations that must agree before the monitor is down.
    pub quorum: Quorum,
    /// Degraded above this latency.
    pub latency_warn_ms: Option<f64>,
    /// Allow private, loopback and link-local targets. Requires organisation admin rights and the
    /// instance policy to permit it.
    pub allow_private: bool,
    /// Alerts are suppressed while any of these monitors is down.
    pub depends_on: Vec<String>,
    /// Restrict checks to a weekly window; empty means always.
    pub schedule: Vec<ScheduleWindow>,
    pub schedule_timezone: String,
    /// Providers whose incidents are related to this monitor.
    pub provider_links: Vec<ProviderLink>,
    /// `None` inherits the organisation setting.
    pub auto_incidents: Option<bool>,
}

impl Default for MonitorSettings {
    fn default() -> Self {
        Self {
            interval_secs: 60,
            timeout_ms: 10_000,
            retries: 1,
            retry_interval_secs: 5,
            failure_threshold: 1,
            recovery_threshold: 1,
            locations: vec!["server".into()],
            quorum: Quorum::Majority,
            latency_warn_ms: None,
            allow_private: false,
            depends_on: vec![],
            schedule: vec![],
            schedule_timezone: "UTC".into(),
            provider_links: vec![],
            auto_incidents: None,
        }
    }
}

/// A weekly time range. `days` uses 1 = Monday to 7 = Sunday; times are `HH:MM`.
/// A window whose `end` is not after `start` runs past midnight.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleWindow {
    pub days: Vec<u8>,
    pub start: String,
    pub end: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderLink {
    pub provider_id: String,
    /// Case-insensitive terms matched against affected components and regions; empty matches all.
    #[serde(default)]
    pub components: Vec<String>,
}

/// State of a monitor as seen from one location.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocationState {
    pub location: String,
    /// Agent name, or `Main server`.
    pub location_name: String,
    pub status: MonitorStatus,
    pub consecutive_failures: u32,
    pub consecutive_successes: u32,
    pub last_check_at: Option<Millis>,
    pub last_latency_ms: Option<f64>,
    pub last_message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckResult {
    pub monitor_id: String,
    pub location: String,
    pub at: Millis,
    pub status: crate::check::CheckStatus,
    pub latency_ms: Option<f64>,
    pub message: String,
    pub failure: Option<crate::check::FailureKind>,
    pub details: Value,
}

/// One aggregated time bucket.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SeriesPoint {
    pub at: Millis,
    pub checks: i64,
    pub failures: i64,
    pub avg_ms: Option<f64>,
    pub min_ms: Option<f64>,
    pub max_ms: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct UptimeStats {
    pub from: Millis,
    pub to: Millis,
    pub checks: i64,
    pub failures: i64,
    /// `None` when there is no data in the period.
    pub uptime_pct: Option<f64>,
    pub downtime_ms: i64,
    pub outages: i64,
    pub avg_ms: Option<f64>,
    pub min_ms: Option<f64>,
    pub max_ms: Option<f64>,
}

/// A stretch of time in one status; the basis for exact downtime figures.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusPeriod {
    pub monitor_id: String,
    pub status: MonitorStatus,
    pub started_at: Millis,
    pub ended_at: Option<Millis>,
    pub reason: String,
    /// Provider incident that overlapped this outage. Context only; never changes the status.
    pub provider_incident_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeartbeatRecord {
    pub id: String,
    pub monitor_id: String,
    pub phase: HeartbeatPhase,
    pub at: Millis,
    pub duration_ms: Option<i64>,
    pub exit_code: Option<i64>,
    pub message: String,
    pub metadata: Value,
    pub ip: String,
    pub user_agent: String,
    pub signed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeartbeatToken {
    pub id: String,
    pub monitor_id: String,
    pub prefix: String,
    pub created_at: Millis,
    pub last_used_at: Option<Millis>,
    /// Set during rotation: the old token keeps working until then.
    pub expires_at: Option<Millis>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Agent {
    pub id: String,
    pub name: String,
    pub location: String,
    pub enabled: bool,
    pub online: bool,
    pub version: String,
    pub hostname: String,
    pub os: String,
    pub arch: String,
    pub allowed_kinds: Vec<String>,
    pub scripts: Vec<String>,
    pub last_ip: String,
    pub last_seen_at: Option<Millis>,
    pub last_metrics: Option<crate::agent::HostMetrics>,
    pub created_at: Millis,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Secret {
    pub id: String,
    pub name: String,
    pub description: String,
    /// `value` is stored encrypted; `env` names an environment variable of the server.
    pub source: String,
    /// Set when the secret was created automatically for one monitor.
    pub monitor_id: Option<String>,
    pub version: i64,
    pub created_at: Millis,
    pub updated_at: Millis,
    pub last_used_at: Option<Millis>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Incident {
    pub id: String,
    pub title: String,
    pub status: IncidentStatus,
    pub severity: IncidentSeverity,
    /// `manual`, `automatic` or `automation`.
    pub origin: String,
    pub cause: String,
    pub monitor_ids: Vec<String>,
    /// Status pages that show this incident.
    pub status_page_ids: Vec<String>,
    pub started_at: Millis,
    pub acknowledged_at: Option<Millis>,
    pub acknowledged_by: Option<String>,
    pub resolved_at: Option<Millis>,
    pub updates: Vec<IncidentUpdate>,
    pub created_at: Millis,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IncidentUpdate {
    pub id: String,
    pub status: IncidentStatus,
    pub message: String,
    pub public: bool,
    pub author: String,
    pub at: Millis,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Maintenance {
    pub id: String,
    pub title: String,
    pub description: String,
    pub status: MaintenanceStatus,
    pub starts_at: Millis,
    pub ends_at: Millis,
    /// `none`, `daily`, `weekly` or `monthly`.
    pub recurrence: String,
    /// Repetitions keep the local time in this zone when the clocks change.
    pub timezone: String,
    /// The window as planned. Starting early or ending early moves this occurrence, not later ones.
    #[serde(skip)]
    pub planned: (Millis, Millis),
    /// Day of the month for monthly repetition, kept through shorter months.
    #[serde(skip)]
    pub repeat_day: i64,
    /// `manual` or `automation`.
    #[serde(skip)]
    pub origin: String,
    pub monitor_ids: Vec<String>,
    pub status_page_ids: Vec<String>,
    pub notify_subscribers: bool,
    pub created_at: Millis,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationChannel {
    pub id: String,
    pub name: String,
    /// `email`, `discord`, `slack`, `teams`, `telegram`, `mattermost`, `ntfy`, `gotify`, `pushover`,
    /// `pagerduty`, `webhook`, `http` or `plugin:<id>`.
    pub kind: String,
    /// Sensitive fields are returned as the mask.
    pub config: Value,
    pub enabled: bool,
    /// Lets the channel reach private addresses. Only administrators can switch this on.
    pub allow_private: bool,
    pub created_at: Millis,
    pub last_success_at: Option<Millis>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationRule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub config: RuleConfig,
    pub created_at: Millis,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RuleConfig {
    pub events: Vec<EventKind>,
    pub scope: RuleScope,
    pub min_severity: crate::event::Severity,
    /// Escalation. The first step normally has `delay_secs = 0`; later steps are cancelled when the
    /// problem is resolved or acknowledged.
    pub steps: Vec<RuleStep>,
    /// Repeat the last step at this interval while the problem persists; 0 disables repeats.
    pub repeat_secs: u32,
    /// Combine alerts for one channel that occur within this many seconds.
    pub group_secs: u32,
    pub quiet_hours: Option<QuietHours>,
    /// Also tell the notified channels when the problem is over.
    pub notify_recovery: bool,
}

impl Default for RuleConfig {
    fn default() -> Self {
        Self {
            events: vec![
                EventKind::MonitorDown,
                EventKind::MonitorUp,
                EventKind::HeartbeatMissed,
                EventKind::HeartbeatFailed,
                EventKind::CertificateExpiring,
                EventKind::DomainExpiring,
                EventKind::AgentOffline,
            ],
            scope: RuleScope::default(),
            min_severity: crate::event::Severity::Info,
            steps: vec![],
            repeat_secs: 0,
            group_secs: 0,
            quiet_hours: None,
            notify_recovery: true,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "values", rename_all = "snake_case")]
pub enum RuleScope {
    #[default]
    Everything,
    Monitors(Vec<String>),
    Groups(Vec<String>),
    Tags(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuleStep {
    pub delay_secs: u32,
    pub channel_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuietHours {
    pub windows: Vec<ScheduleWindow>,
    pub timezone: String,
    /// Critical events ignore quiet hours. Others wait until the window ends.
    pub allow_critical: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Delivery {
    pub id: String,
    pub channel_id: String,
    pub channel_name: String,
    pub rule_id: Option<String>,
    pub event_kind: String,
    pub subject: String,
    pub title: String,
    /// `pending`, `sent`, `failed` or `cancelled`.
    pub status: String,
    pub attempts: i64,
    pub last_error: Option<String>,
    pub created_at: Millis,
    pub not_before: Millis,
    pub sent_at: Option<Millis>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusPage {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub custom_domain: Option<String>,
    pub domain_verified: bool,
    /// Value for the `_monitorly.<domain>` TXT record.
    pub domain_token: String,
    /// `public`, `password` or `private` (signed-in members only).
    pub access: String,
    /// Search engines may index the page.
    pub indexable: bool,
    /// Draft layout; see the `monitorly-status-pages` schema.
    pub draft: Value,
    pub draft_updated_at: Millis,
    pub published_version: Option<i64>,
    pub published_at: Option<Millis>,
    pub has_unpublished_changes: bool,
    pub subscriber_count: i64,
    pub created_at: Millis,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusPageVersion {
    pub version: i64,
    pub note: String,
    pub author: String,
    pub created_at: Millis,
    /// Omitted from lists.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub layout: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Subscriber {
    pub id: String,
    pub email: String,
    pub confirmed: bool,
    pub created_at: Millis,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Asset {
    pub id: String,
    pub name: String,
    pub content_type: String,
    pub size: i64,
    pub url: String,
    pub created_at: Millis,
}

/// A status source: built in, or added by an organisation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Provider {
    /// `ovhcloud`, `hetzner`, ... or `prv_...` for custom feeds.
    pub id: String,
    pub name: String,
    pub website: String,
    /// `statuspage`, `rss`, `atom`, `aws`, `gcp`, `vultr`, `json`, `webhook` or `plugin`.
    pub format: String,
    pub urls: Vec<String>,
    pub custom: bool,
    pub subscribed: bool,
    pub notify: bool,
    /// Only announcements matching one of these terms notify the organisation; empty matches all.
    pub filters: Vec<String>,
    pub last_fetched_at: Option<Millis>,
    pub last_error: Option<String>,
    pub active_incidents: i64,
    pub upcoming_maintenance: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderIncident {
    pub id: String,
    pub provider_id: String,
    /// Identifier in the provider's own feed.
    pub external_id: String,
    /// `incident` or `maintenance`.
    pub kind: String,
    pub title: String,
    pub body: String,
    /// `scheduled`, `active` or `resolved`.
    pub state: String,
    /// `none`, `minor`, `major` or `critical`.
    pub impact: String,
    pub components: Vec<String>,
    pub regions: Vec<String>,
    pub url: Option<String>,
    pub starts_at: Millis,
    pub ends_at: Option<Millis>,
    pub updated_at: Millis,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Plugin {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub enabled: bool,
    /// `verified` (trusted key), `signed` (unknown key) or `unsigned`.
    pub trust: String,
    pub manifest: Value,
    /// Permissions an administrator consented to.
    pub granted: Vec<String>,
    pub settings: Value,
    pub last_error: Option<String>,
    pub installed_at: Millis,
    pub updated_at: Millis,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginLog {
    pub at: Millis,
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Automation {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub config: AutomationConfig,
    pub last_run_at: Option<Millis>,
    pub created_at: Millis,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutomationConfig {
    pub trigger: AutomationTrigger,
    /// All must hold.
    #[serde(default)]
    pub conditions: Vec<AutomationCondition>,
    pub actions: Vec<AutomationAction>,
    /// Minimum seconds between runs for one subject.
    #[serde(default)]
    pub cooldown_secs: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AutomationTrigger {
    Event {
        events: Vec<EventKind>,
    },
    Schedule {
        cron: String,
        timezone: String,
    },
    /// `POST /api/v1/hooks/{token}`; the token is shown once after saving.
    Webhook,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutomationCondition {
    /// Path into the event, e.g. `monitor.name`, `severity` or `data.latency_ms`.
    pub field: String,
    pub op: crate::check::AssertionOp,
    #[serde(default)]
    pub value: String,
}

/// Text fields may use `{{event.title}}`-style placeholders with the same paths as conditions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AutomationAction {
    Http {
        method: String,
        url: String,
        headers: Vec<crate::check::Header>,
        body: String,
        /// Lets the request reach private addresses. Only administrators can switch this on.
        #[serde(default)]
        allow_private: bool,
    },
    Notify {
        channel_id: String,
        title: String,
        message: String,
    },
    CreateIncident {
        title: String,
        message: String,
        severity: IncidentSeverity,
    },
    ResolveIncident {
        message: String,
    },
    PauseMonitors {
        monitor_ids: Vec<String>,
    },
    ResumeMonitors {
        monitor_ids: Vec<String>,
    },
    RunChecks {
        monitor_ids: Vec<String>,
    },
    StartMaintenance {
        monitor_ids: Vec<String>,
        title: String,
        duration_secs: u32,
    },
    Plugin {
        plugin_id: String,
        action: String,
        input: Value,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutomationRun {
    pub id: String,
    pub automation_id: String,
    pub at: Millis,
    pub success: bool,
    pub trigger: String,
    /// One entry per action: `{ "kind", "ok", "message" }`.
    pub steps: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    pub id: String,
    pub at: Millis,
    pub actor: String,
    pub action: String,
    pub target: String,
    pub ip: String,
    pub details: Value,
}
