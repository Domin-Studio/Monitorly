//! What a monitor checks ([`CheckSpec`]) and what a check produced ([`CheckOutcome`]).
//!
//! Any string inside a spec may contain `{{secret:NAME}}`. The server resolves these references
//! immediately before execution, so stored configuration never holds plaintext credentials.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CheckSpec {
    Http(HttpCheck),
    Tcp(TcpCheck),
    Udp(UdpCheck),
    Ping(PingCheck),
    Dns(DnsCheck),
    Tls(TlsCheck),
    /// Registration expiry through RDAP.
    Domain(DomainCheck),
    Websocket(WebsocketCheck),
    Database(DatabaseCheck),
    Game(GameCheck),
    /// Agent only: container state through the local Docker socket.
    Docker(DockerCheck),
    /// Agent only: CPU, memory, disk and network thresholds of the agent's host.
    System(SystemCheck),
    /// Agent only: a process or service is running.
    Process(ProcessCheck),
    /// Agent only: runs a script the *agent operator* declared locally. The server only knows its name.
    Script(ScriptCheck),
    /// Multi-step HTTP sequence with variable extraction.
    Steps(StepsCheck),
    /// Passive: waits for incoming heartbeats.
    Heartbeat(HeartbeatSpec),
    /// Implemented by a WebAssembly plugin.
    Plugin(PluginCheck),
}

fn method_get() -> String {
    "GET".into()
}
fn yes() -> bool {
    true
}
fn ok_codes() -> Vec<String> {
    vec!["200-299".into()]
}
fn redirects() -> u8 {
    5
}
fn three() -> u8 {
    3
}
fn record_a() -> String {
    "A".into()
}
fn port_443() -> u16 {
    443
}
fn warn_days() -> u32 {
    14
}
fn critical_days() -> u32 {
    3
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HttpCheck {
    pub url: String,
    #[serde(default = "method_get")]
    pub method: String,
    #[serde(default)]
    pub headers: Vec<Header>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub auth: HttpAuth,
    /// Single codes or inclusive ranges, e.g. `["200-299", "401"]`.
    #[serde(default = "ok_codes")]
    pub expected_status: Vec<String>,
    #[serde(default)]
    pub assertions: Vec<Assertion>,
    #[serde(default = "yes")]
    pub follow_redirects: bool,
    #[serde(default = "redirects")]
    pub max_redirects: u8,
    /// Fails unless the final URL starts with this value.
    #[serde(default)]
    pub expect_final_url: Option<String>,
    #[serde(default = "yes")]
    pub verify_tls: bool,
    /// Also report certificate expiry; the monitor degrades below this many days. `None` disables it.
    #[serde(default = "http_cert_days")]
    pub cert_warn_days: Option<u32>,
}
fn http_cert_days() -> Option<u32> {
    Some(14)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Header {
    pub name: String,
    pub value: String,
    /// Sensitive values are moved into the vault when the monitor is saved.
    #[serde(default)]
    pub sensitive: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HttpAuth {
    #[default]
    None,
    Basic {
        username: String,
        password: String,
    },
    Bearer {
        token: String,
    },
    /// Sends `value` in the header called `header`.
    ApiKey {
        header: String,
        value: String,
    },
}

/// A condition evaluated against an HTTP response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Assertion {
    pub source: AssertionSource,
    /// Header name for `header`, a path such as `data.items.0.id` or `$.data.id` for `json`.
    #[serde(default)]
    pub path: String,
    pub op: AssertionOp,
    #[serde(default)]
    pub value: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssertionSource {
    Body,
    Json,
    Header,
    Status,
    LatencyMs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssertionOp {
    Equals,
    NotEquals,
    Contains,
    NotContains,
    Matches,
    Exists,
    NotExists,
    GreaterThan,
    LessThan,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TcpCheck {
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub send: Option<String>,
    #[serde(default)]
    pub expect: Option<String>,
}

/// UDP has no handshake, so a check needs a payload that provokes a reply.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UdpCheck {
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub payload: String,
    /// `payload` and `expect` are hexadecimal when set.
    #[serde(default)]
    pub hex: bool,
    #[serde(default)]
    pub expect: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PingCheck {
    pub host: String,
    #[serde(default = "three")]
    pub count: u8,
    /// Down when packet loss is above this percentage.
    #[serde(default = "loss")]
    pub max_loss_pct: u8,
}
fn loss() -> u8 {
    50
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DnsCheck {
    pub name: String,
    /// A, AAAA, CNAME, MX, NS, TXT, SOA, SRV, CAA or PTR.
    #[serde(default = "record_a")]
    pub record: String,
    /// `ip` or `ip:port`; empty uses the system resolver.
    #[serde(default)]
    pub resolver: Option<String>,
    /// Every value listed here must be present. Use with `record = "NS"` for nameserver monitoring.
    #[serde(default)]
    pub expected: Vec<String>,
    /// The answer must contain nothing except `expected`.
    #[serde(default)]
    pub exact: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TlsCheck {
    pub host: String,
    #[serde(default = "port_443")]
    pub port: u16,
    #[serde(default)]
    pub server_name: Option<String>,
    #[serde(default = "warn_days")]
    pub warn_days: u32,
    #[serde(default = "critical_days")]
    pub critical_days: u32,
    #[serde(default = "yes")]
    pub verify_chain: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DomainCheck {
    pub domain: String,
    #[serde(default = "domain_warn")]
    pub warn_days: u32,
    #[serde(default = "critical_days")]
    pub critical_days: u32,
    /// When set, the registry's nameserver list must match.
    #[serde(default)]
    pub expected_nameservers: Vec<String>,
}
fn domain_warn() -> u32 {
    30
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WebsocketCheck {
    pub url: String,
    #[serde(default)]
    pub headers: Vec<Header>,
    #[serde(default)]
    pub send: Option<String>,
    #[serde(default)]
    pub expect: Option<String>,
    #[serde(default = "yes")]
    pub verify_tls: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DatabaseCheck {
    pub engine: DatabaseEngine,
    /// Connection URL including credentials. Always stored in the vault.
    pub url: String,
    /// Optional read query; the check fails when it errors.
    #[serde(default)]
    pub query: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DatabaseEngine {
    Postgres,
    Mysql,
    Redis,
    /// Wire-protocol `hello` only; authentication is not attempted.
    Mongodb,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GameCheck {
    pub protocol: GameProtocol,
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub min_players: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameProtocol {
    /// Valve A2S: Counter-Strike, Rust, ARK, Garry's Mod, Valheim and others.
    Source,
    MinecraftJava,
    MinecraftBedrock,
    /// `info.json`/`players.json` HTTP endpoints.
    Fivem,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DockerCheck {
    /// Container name or ID.
    pub container: String,
    /// Fail when the container's own health check reports unhealthy.
    #[serde(default = "yes")]
    pub require_healthy: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SystemCheck {
    #[serde(default)]
    pub max_cpu_pct: Option<f64>,
    #[serde(default)]
    pub max_memory_pct: Option<f64>,
    #[serde(default)]
    pub max_disk_pct: Option<f64>,
    /// Mount point; empty checks every disk.
    #[serde(default)]
    pub disk: Option<String>,
    #[serde(default)]
    pub max_load1: Option<f64>,
    /// Combined receive and transmit rate.
    #[serde(default)]
    pub max_network_mbps: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessCheck {
    /// Process name, matched exactly without a trailing `.exe`.
    pub name: String,
    #[serde(default = "one")]
    pub min_count: u32,
}
fn one() -> u32 {
    1
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScriptCheck {
    /// Key in the agent's local `[scripts]` table.
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepsCheck {
    pub steps: Vec<HttpStep>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HttpStep {
    pub name: String,
    pub request: HttpCheck,
    /// Values made available to later steps as `{{var:NAME}}`.
    #[serde(default)]
    pub extract: Vec<Extract>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Extract {
    pub var: String,
    /// `json`, `header`, or `body` (`path` is a regex whose first group is used).
    pub source: AssertionSource,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeartbeatSpec {
    /// Expected seconds between heartbeats. Ignored when `cron` is set.
    pub interval_secs: u32,
    /// Extra seconds before a late heartbeat counts as missed.
    pub grace_secs: u32,
    /// Five-field cron expression describing when the job runs.
    #[serde(default)]
    pub cron: Option<String>,
    #[serde(default)]
    pub timezone: Option<String>,
    /// After a `start` event the job must finish within this many seconds.
    #[serde(default)]
    pub max_runtime_secs: Option<u32>,
    /// Reject heartbeats that lack a valid HMAC signature.
    #[serde(default)]
    pub require_signature: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginCheck {
    pub plugin_id: String,
    #[serde(default)]
    pub config: Value,
}

impl CheckSpec {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Http(_) => "http",
            Self::Tcp(_) => "tcp",
            Self::Udp(_) => "udp",
            Self::Ping(_) => "ping",
            Self::Dns(_) => "dns",
            Self::Tls(_) => "tls",
            Self::Domain(_) => "domain",
            Self::Websocket(_) => "websocket",
            Self::Database(_) => "database",
            Self::Game(_) => "game",
            Self::Docker(_) => "docker",
            Self::System(_) => "system",
            Self::Process(_) => "process",
            Self::Script(_) => "script",
            Self::Steps(_) => "steps",
            Self::Heartbeat(_) => "heartbeat",
            Self::Plugin(_) => "plugin",
        }
    }

    /// Kinds that only make sense on a machine running the agent.
    pub fn agent_only(&self) -> bool {
        matches!(self, Self::Docker(_) | Self::System(_) | Self::Process(_) | Self::Script(_))
    }

    /// Kinds an agent can execute. Heartbeats are passive and plugins run on the server.
    pub fn agent_capable(&self) -> bool {
        !matches!(self, Self::Heartbeat(_) | Self::Plugin(_))
    }

    /// Fields that must live in the vault, with a stable label for each.
    pub fn sensitive_fields_mut(&mut self) -> Vec<(String, &mut String)> {
        fn http<'a>(prefix: &str, c: &'a mut HttpCheck, out: &mut Vec<(String, &'a mut String)>) {
            match &mut c.auth {
                HttpAuth::None => {}
                HttpAuth::Basic { password, .. } => out.push((format!("{prefix}password"), password)),
                HttpAuth::Bearer { token } => out.push((format!("{prefix}token"), token)),
                HttpAuth::ApiKey { value, .. } => out.push((format!("{prefix}api_key"), value)),
            }
            headers(prefix, &mut c.headers, out);
        }
        fn headers<'a>(prefix: &str, h: &'a mut [Header], out: &mut Vec<(String, &'a mut String)>) {
            for (i, h) in h.iter_mut().enumerate() {
                let known = ["authorization", "cookie", "x-api-key", "proxy-authorization"]
                    .iter()
                    .any(|n| h.name.eq_ignore_ascii_case(n));
                h.sensitive |= known;
                if h.sensitive {
                    out.push((format!("{prefix}header.{i}"), &mut h.value));
                }
            }
        }
        let mut out = Vec::new();
        match self {
            Self::Http(c) => http("", c, &mut out),
            Self::Steps(s) => {
                for (i, step) in s.steps.iter_mut().enumerate() {
                    http(&format!("step.{i}."), &mut step.request, &mut out);
                }
            }
            Self::Websocket(c) => headers("", &mut c.headers, &mut out),
            Self::Database(c) => out.push(("url".into(), &mut c.url)),
            _ => {}
        }
        out
    }

    /// Short human-readable target for lists and notifications. Never contains credentials.
    pub fn target(&self) -> String {
        match self {
            Self::Http(c) => strip_userinfo(&c.url),
            Self::Tcp(c) => format!("{}:{}", c.host, c.port),
            Self::Udp(c) => format!("{}:{}", c.host, c.port),
            Self::Ping(c) => c.host.clone(),
            Self::Dns(c) => format!("{} {}", c.record, c.name),
            Self::Tls(c) => format!("{}:{}", c.host, c.port),
            Self::Domain(c) => c.domain.clone(),
            Self::Websocket(c) => strip_userinfo(&c.url),
            Self::Database(c) => format!("{:?}", c.engine).to_lowercase(),
            Self::Game(c) => format!("{}:{}", c.host, c.port),
            Self::Docker(c) => c.container.clone(),
            Self::System(_) => "host resources".into(),
            Self::Process(c) => c.name.clone(),
            Self::Script(c) => c.name.clone(),
            Self::Steps(c) => format!("{} steps", c.steps.len()),
            Self::Heartbeat(c) => match &c.cron {
                Some(cron) => format!("cron {cron}"),
                None => format!("every {}s", c.interval_secs),
            },
            Self::Plugin(c) => c.plugin_id.clone(),
        }
    }

    /// Structural validation that needs no network or database access.
    pub fn validate(&self) -> Result<()> {
        fn host(h: &str) -> Result<()> {
            let ok = !h.is_empty()
                && h.len() <= 253
                && h.chars().all(|c| c.is_ascii_alphanumeric() || ".-_:[]".contains(c) || !c.is_ascii());
            if ok || h.contains("{{") {
                Ok(())
            } else {
                Err(Error::field("host", "is not a valid host name"))
            }
        }
        fn port(p: u16) -> Result<()> {
            if p == 0 { Err(Error::field("port", "must be between 1 and 65535")) } else { Ok(()) }
        }
        fn http(c: &HttpCheck) -> Result<()> {
            if !c.url.contains("{{") {
                let u = url::Url::parse(&c.url).map_err(|_| Error::field("url", "is not a valid URL"))?;
                if !matches!(u.scheme(), "http" | "https") {
                    return Err(Error::field("url", "must start with http:// or https://"));
                }
                if u.password().is_some() {
                    return Err(Error::field(
                        "url",
                        "must not contain a password; use authentication instead",
                    ));
                }
            }
            if !["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"].contains(&c.method.as_str()) {
                return Err(Error::field("method", "is not supported"));
            }
            for r in &c.expected_status {
                parse_status_range(r).ok_or_else(|| {
                    Error::field("expected_status", format!("`{r}` is not a status code or range"))
                })?;
            }
            if c.body.as_ref().is_some_and(|b| b.len() > 256 * 1024) {
                return Err(Error::field("body", "must be at most 256 KiB"));
            }
            Ok(())
        }
        match self {
            Self::Http(c) => http(c),
            Self::Steps(c) => {
                if c.steps.is_empty() || c.steps.len() > 20 {
                    return Err(Error::field("steps", "must contain between 1 and 20 steps"));
                }
                c.steps.iter().try_for_each(|s| http(&s.request))
            }
            Self::Tcp(c) => host(&c.host).and(port(c.port)),
            Self::Udp(c) => host(&c.host).and(port(c.port)),
            Self::Game(c) => host(&c.host).and(port(c.port)),
            Self::Ping(c) => {
                if c.count == 0 || c.count > 10 {
                    return Err(Error::field("count", "must be between 1 and 10"));
                }
                host(&c.host)
            }
            Self::Tls(c) => host(&c.host).and(port(c.port)),
            Self::Dns(c) => {
                if !["A", "AAAA", "CNAME", "MX", "NS", "TXT", "SOA", "SRV", "CAA", "PTR"]
                    .contains(&c.record.as_str())
                {
                    return Err(Error::field("record", "is not a supported record type"));
                }
                host(&c.name)
            }
            Self::Domain(c) => host(&c.domain),
            Self::Websocket(c) => match url::Url::parse(&c.url) {
                Ok(u) if matches!(u.scheme(), "ws" | "wss") => Ok(()),
                _ => Err(Error::field("url", "must start with ws:// or wss://")),
            },
            Self::Database(c) if c.url.is_empty() => Err(Error::field("url", "is required")),
            Self::Docker(c) if c.container.is_empty() => Err(Error::field("container", "is required")),
            Self::Process(c) if c.name.is_empty() => Err(Error::field("name", "is required")),
            Self::Script(c) if c.name.is_empty() => Err(Error::field("name", "is required")),
            Self::Plugin(c) if c.plugin_id.is_empty() => Err(Error::field("plugin_id", "is required")),
            Self::Heartbeat(c) if c.cron.is_none() && c.interval_secs < 10 => {
                Err(Error::field("interval_secs", "must be at least 10"))
            }
            _ => Ok(()),
        }
    }
}

fn strip_userinfo(raw: &str) -> String {
    match url::Url::parse(raw) {
        Ok(mut u) => {
            let _ = u.set_password(None);
            let _ = u.set_username("");
            u.to_string()
        }
        Err(_) => raw.to_owned(),
    }
}

/// Parses `200` or `200-299` into inclusive bounds.
pub fn parse_status_range(s: &str) -> Option<(u16, u16)> {
    let (a, b) = s.split_once('-').unwrap_or((s, s));
    let (a, b) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
    (100..=599).contains(&a).then_some(())?;
    (a <= b && b <= 599).then_some((a, b))
}

/// Verdict of one check execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatus {
    Up,
    /// Reachable, but slower than allowed or with a certificate close to expiry.
    Degraded,
    Down,
}

/// Machine-readable failure category.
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
    /// Refused by the SSRF guard or by the agent's local policy.
    Blocked,
    /// The checker itself failed, e.g. a crashed plugin or an offline agent.
    Internal,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckOutcome {
    pub status: CheckStatus,
    /// Measured latency; absent when nothing was measured.
    #[serde(default)]
    pub latency_ms: Option<f64>,
    /// One-line human summary. Must not contain secrets.
    pub message: String,
    #[serde(default)]
    pub failure: Option<FailureKind>,
    /// Type-specific facts, e.g. `status_code`, `cert_expires_at`, `players`, `cpu_pct`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub details: BTreeMap<String, Value>,
}

/// No check may run for longer than this.
const MAX_LATENCY_MS: f64 = 3_600_000.0;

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

    /// Makes a result from an agent or a plugin safe to store: one line of text, a plausible
    /// latency and a limited amount of detail.
    #[must_use]
    pub fn bounded(mut self) -> Self {
        self.message = self.message.chars().map(|c| if c.is_control() { ' ' } else { c }).take(500).collect();
        self.latency_ms =
            self.latency_ms.filter(|ms| ms.is_finite() && *ms >= 0.0).map(|ms| ms.min(MAX_LATENCY_MS));
        self.details.retain(|k, v| k.len() <= 100 && v.to_string().len() <= 16 * 1024);
        while self.details.len() > 100 {
            self.details.pop_last();
        }
        self
    }

    #[must_use]
    pub fn with(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.details.insert(key.to_owned(), value.into());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimal_http_spec_gets_defaults() {
        let s: CheckSpec = serde_json::from_str(r#"{"type":"http","url":"https://example.com"}"#).unwrap();
        let CheckSpec::Http(h) = &s else { panic!() };
        assert_eq!(h.method, "GET");
        assert!(h.verify_tls && h.follow_redirects);
        s.validate().unwrap();
    }

    #[test]
    fn rejects_bad_specs() {
        for bad in [
            r#"{"type":"http","url":"ftp://x"}"#,
            r#"{"type":"http","url":"https://u:p@x.com"}"#,
            r#"{"type":"http","url":"https://x.com","expected_status":["900"]}"#,
            r#"{"type":"tcp","host":"a b","port":1}"#,
            r#"{"type":"tcp","host":"a","port":0}"#,
            r#"{"type":"steps","steps":[]}"#,
            r#"{"type":"heartbeat","interval_secs":1,"grace_secs":1}"#,
        ] {
            let s: CheckSpec = serde_json::from_str(bad).unwrap();
            assert!(s.validate().is_err(), "{bad}");
        }
    }

    #[test]
    fn authorization_header_is_always_sensitive() {
        let mut s: CheckSpec = serde_json::from_str(
            r#"{"type":"http","url":"https://x.com","headers":[{"name":"authorization","value":"k"},{"name":"Accept","value":"*/*"}]}"#,
        )
        .unwrap();
        assert_eq!(s.sensitive_fields_mut().len(), 1);
    }

    #[test]
    fn status_ranges() {
        assert_eq!(parse_status_range("200"), Some((200, 200)));
        assert_eq!(parse_status_range("200-299"), Some((200, 299)));
        assert_eq!(parse_status_range("299-200"), None);
        assert_eq!(parse_status_range("abc"), None);
    }
}
