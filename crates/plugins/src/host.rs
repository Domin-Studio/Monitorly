//! What the server provides to plugins.

use std::{collections::BTreeMap, time::Duration};

use async_trait::async_trait;
use monitorly_security::NetPolicy;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HttpRequest {
    #[serde(default = "get")]
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub body: Option<String>,
    /// Capped by the runtime so the plugin can still react before its own deadline.
    #[serde(default = "ten_seconds")]
    pub timeout_ms: u64,
}

fn get() -> String {
    "GET".into()
}

fn ten_seconds() -> u64 {
    10_000
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HttpResponse {
    pub status: u16,
    /// Lower-case names; repeated headers are joined with `, `.
    pub headers: BTreeMap<String, String>,
    /// Invalid UTF-8 is replaced.
    pub body: String,
    /// Time until the response headers arrived.
    pub latency_ms: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Debug => "debug",
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }
}

/// Implemented by the server. The runtime has already checked permissions and size limits when it
/// calls these; implementations scope storage and secrets by `plugin_id`. Error texts are shown to
/// the plugin.
#[async_trait]
pub trait HostServices: Send + Sync {
    /// Must not follow redirects: the target would bypass the host permission. [`HttpClient`] is a
    /// ready implementation.
    async fn http(
        &self,
        plugin_id: &str,
        request: HttpRequest,
        allow_private: bool,
    ) -> Result<HttpResponse, String>;
    async fn kv_get(&self, plugin_id: &str, key: &str) -> Result<Option<String>, String>;
    /// Should limit the number of keys per plugin; the runtime limits key and value size.
    async fn kv_set(&self, plugin_id: &str, key: &str, value: String) -> Result<(), String>;
    async fn kv_delete(&self, plugin_id: &str, key: &str) -> Result<(), String>;
    async fn secret(&self, plugin_id: &str, name: &str) -> Option<String>;
    /// Must not block. `message` may contain anything the plugin has seen, so keep it in the plugin
    /// log rather than the server log.
    fn log(&self, plugin_id: &str, level: LogLevel, message: &str);
}

/// HTTP for plugins behind the SSRF guard, without redirects and with a bounded response body.
#[derive(Debug, Clone)]
pub struct HttpClient {
    public: (NetPolicy, reqwest::Client),
    private: (NetPolicy, reqwest::Client),
    max_body: usize,
}

impl HttpClient {
    /// `policy` applies to plugins without the private-network permission; with it, the same policy
    /// is used but private ranges are allowed. Denied ranges and metadata services stay blocked.
    pub fn new(policy: NetPolicy, max_body: usize) -> Result<Self, String> {
        let build = |p: NetPolicy| {
            p.http_client(0)
                .build()
                .map(|c| (p, c))
                .map_err(|e| format!("could not create an HTTP client: {e}"))
        };
        Ok(Self {
            private: build(NetPolicy { allow_private: true, ..policy.clone() })?,
            public: build(policy)?,
            max_body,
        })
    }

    pub async fn send(&self, request: HttpRequest, allow_private: bool) -> Result<HttpResponse, String> {
        let (policy, client) = if allow_private { &self.private } else { &self.public };
        let url: url::Url = request.url.parse().map_err(|e| format!("invalid URL: {e}"))?;
        policy.check_url(&url).map_err(|e| e.to_string())?;
        let method: reqwest::Method = request.method.parse().map_err(|_| "invalid HTTP method".to_owned())?;
        let mut builder =
            client.request(method, url).timeout(Duration::from_millis(request.timeout_ms.max(1)));
        for (k, v) in &request.headers {
            builder = builder.header(k, v);
        }
        if let Some(body) = request.body {
            builder = builder.body(body);
        }
        let started = std::time::Instant::now();
        let mut response = builder.send().await.map_err(describe)?;
        let latency_ms = started.elapsed().as_secs_f64() * 1000.0;
        let mut headers = BTreeMap::<String, String>::new();
        for (k, v) in response.headers() {
            let v = String::from_utf8_lossy(v.as_bytes());
            headers
                .entry(k.as_str().to_owned())
                .and_modify(|e| {
                    e.push_str(", ");
                    e.push_str(&v);
                })
                .or_insert_with(|| v.into_owned());
        }
        let status = response.status().as_u16();
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(describe)? {
            if body.len() + chunk.len() > self.max_body {
                return Err(format!("the response is larger than {} KiB", self.max_body / 1024));
            }
            body.extend_from_slice(&chunk);
        }
        Ok(HttpResponse { status, headers, body: String::from_utf8_lossy(&body).into_owned(), latency_ms })
    }
}

/// The innermost cause reads best ("connection refused"); the URL is dropped because it may hold tokens.
fn describe(e: reqwest::Error) -> String {
    if e.is_timeout() {
        return "the request timed out".into();
    }
    let e = e.without_url();
    let mut cause: &dyn std::error::Error = &e;
    while let Some(next) = cause.source() {
        cause = next;
    }
    cause.to_string()
}
