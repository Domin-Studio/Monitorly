//! Guest-side copies of the wire types. They mirror `monitorly-core` and `monitorly-plugins`, and
//! accept missing optional fields so plugins keep working when Monitorly adds new ones.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::{Error, Result};

fn typed<T: DeserializeOwned>(v: &Value) -> Result<T> {
    let v = if v.is_null() { Value::Object(Default::default()) } else { v.clone() };
    serde_json::from_value(v).map_err(|e| Error::new(format!("invalid configuration: {e}")))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: BTreeMap<String, String>,
    pub body: Option<String>,
    pub timeout_ms: u64,
}

impl HttpRequest {
    pub fn new(method: &str, url: impl Into<String>) -> Self {
        Self {
            method: method.into(),
            url: url.into(),
            headers: BTreeMap::new(),
            body: None,
            timeout_ms: 10_000,
        }
    }

    pub fn get(url: impl Into<String>) -> Self {
        Self::new("GET", url)
    }

    pub fn post(url: impl Into<String>) -> Self {
        Self::new("POST", url)
    }

    pub fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.insert(name.into(), value.into());
        self
    }

    pub fn bearer(self, token: &str) -> Self {
        self.header("authorization", format!("Bearer {token}"))
    }

    pub fn json(mut self, body: &impl Serialize) -> Self {
        self.body = serde_json::to_string(body).ok();
        self.header("content-type", "application/json")
    }

    pub fn timeout_ms(mut self, ms: u64) -> Self {
        self.timeout_ms = ms;
        self
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HttpResponse {
    pub status: u16,
    /// Lower-case names.
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub body: String,
    /// Time until the response headers arrived.
    #[serde(default)]
    pub latency_ms: f64,
}

impl HttpResponse {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// Whether the same request may succeed later: 408, 429 and 5xx.
    pub fn is_retryable(&self) -> bool {
        matches!(self.status, 408 | 429 | 500..=599)
    }

    pub fn json<T: DeserializeOwned>(&self) -> Result<T> {
        serde_json::from_str(&self.body).map_err(|e| Error::new(format!("unexpected response: {e}")))
    }

    /// An [`Error`] naming the service and status, retryable where that makes sense.
    pub fn error(&self, service: &str) -> Error {
        let message = format!("{service} answered with status {}", self.status);
        if self.is_retryable() { Error::retryable(message) } else { Error::new(message) }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct CheckRequest {
    #[serde(default)]
    config: Value,
    /// Time available for the check. HTTP requests are cut off before it runs out.
    #[serde(default)]
    pub timeout_ms: u64,
}

impl CheckRequest {
    pub fn new(config: Value) -> Self {
        Self { config, timeout_ms: 10_000 }
    }

    pub fn config<T: DeserializeOwned>(&self) -> Result<T> {
        typed(&self.config)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatus {
    Up,
    Degraded,
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    Timeout,
    Dns,
    Connect,
    Tls,
    Protocol,
    Status,
    Assertion,
    Threshold,
    Expiry,
    Missed,
    JobFailed,
    Blocked,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckOutcome {
    pub status: CheckStatus,
    pub latency_ms: Option<f64>,
    /// One line for people. Cut after 500 characters.
    pub message: String,
    pub failure: Option<FailureKind>,
    /// Extra facts shown with the result.
    pub details: BTreeMap<String, Value>,
}

impl CheckOutcome {
    pub fn up(latency_ms: impl Into<Option<f64>>, message: impl Into<String>) -> Self {
        Self {
            status: CheckStatus::Up,
            latency_ms: latency_ms.into(),
            message: message.into(),
            failure: None,
            details: BTreeMap::new(),
        }
    }

    pub fn degraded(
        latency_ms: impl Into<Option<f64>>,
        kind: FailureKind,
        message: impl Into<String>,
    ) -> Self {
        Self { status: CheckStatus::Degraded, failure: Some(kind), ..Self::up(latency_ms, message) }
    }

    pub fn down(kind: FailureKind, message: impl Into<String>) -> Self {
        Self { status: CheckStatus::Down, failure: Some(kind), ..Self::up(None, message) }
    }

    pub fn with(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.details.insert(key.into(), value.into());
        self
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct NotifyRequest {
    #[serde(default)]
    config: Value,
    pub message: Message,
}

impl NotifyRequest {
    pub fn new(config: Value, message: Message) -> Self {
        Self { config, message }
    }

    pub fn config<T: DeserializeOwned>(&self) -> Result<T> {
        typed(&self.config)
    }
}

/// A notification, already rendered with the user's template.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub title: String,
    #[serde(default)]
    pub body: String,
    /// `info`, `warning` or `critical`.
    #[serde(default)]
    pub severity: String,
    /// Whether this closes an earlier problem.
    #[serde(default)]
    pub recovery: bool,
    /// Link into the dashboard.
    #[serde(default)]
    pub url: Option<String>,
    /// The same for every attempt to deliver this message; use it to avoid duplicates.
    #[serde(default)]
    pub id: String,
    /// The event behind the message, when there is exactly one.
    #[serde(default)]
    pub event: Option<Event>,
}

/// Something that happened in Monitorly, e.g. `monitor.down`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub org_id: String,
    pub at: i64,
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub monitor: Option<EventMonitor>,
    #[serde(default)]
    pub incident_id: Option<String>,
    /// The same for all events about one problem.
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub data: Value,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EventMonitor {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub group_id: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ProviderRequest {
    /// The capability `id` from the manifest.
    pub provider: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderItem {
    /// Stable identifier in the source; items with the same one are updated in place.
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
    pub starts_at: i64,
    pub ends_at: Option<i64>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct WidgetRequest {
    /// The capability `id` from the manifest.
    pub widget: String,
    /// Organisation whose dashboard shows the widget. Settings and storage are shared by the whole
    /// instance, so use this to keep organisations apart.
    #[serde(default)]
    pub org_id: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct StatusRequest {
    /// The capability `id` from the manifest.
    pub component: String,
    /// Organisation that owns the status page.
    #[serde(default)]
    pub org_id: String,
    #[serde(default)]
    config: Value,
}

impl StatusRequest {
    pub fn new(component: &str, org_id: &str, config: Value) -> Self {
        Self { component: component.into(), org_id: org_id.into(), config }
    }

    pub fn config<T: DeserializeOwned>(&self) -> Result<T> {
        typed(&self.config)
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SourceRequest {
    /// The capability `id` from the manifest.
    pub source: String,
    #[serde(default)]
    pub org_id: String,
    #[serde(default)]
    config: Value,
}

impl SourceRequest {
    pub fn new(source: &str, config: Value) -> Self {
        Self { source: source.into(), org_id: String::new(), config }
    }

    pub fn config<T: DeserializeOwned>(&self) -> Result<T> {
        typed(&self.config)
    }
}

/// Cells are text, numbers, booleans or null.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DataSet {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

/// Sign-in credentials. `Debug` hides the password.
#[derive(Clone, Default, Deserialize)]
pub struct Credentials {
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials").field("username", &self.username).finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Identity {
    /// Stable identifier in the external system. Accounts are linked by this, not by email.
    pub external_id: String,
    pub email: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ActionRequest {
    /// The capability `id` from the manifest.
    pub action: String,
    /// Organisation whose automation runs the action.
    #[serde(default)]
    pub org_id: String,
    #[serde(default)]
    input: Value,
}

impl ActionRequest {
    pub fn new(action: &str, input: Value) -> Self {
        Self { action: action.into(), org_id: String::new(), input }
    }

    pub fn input<T: DeserializeOwned>(&self) -> Result<T> {
        typed(&self.input)
    }
}
