//! Downloads feeds with conditional requests, so an unchanged feed costs almost nothing.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    sync::{Mutex, PoisonError},
    time::Duration,
};

use futures_util::{StreamExt, future::join_all};
use monitorly_core::{Millis, model::ProviderIncident, now_ms};
use monitorly_security::NetPolicy;
use reqwest::{StatusCode, header};

use crate::{JsonMapping, Parsed, merge, parse};

/// The largest real feed (IBM, Google Cloud) is around 1 MiB.
const MAX_BYTES: usize = 8 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_CACHED_FEEDS: usize = 1_000;

#[derive(Debug, Clone, thiserror::Error)]
pub enum FetchError {
    /// Nothing changed since the last fetch that returned announcements; not a failure.
    #[error("the feed has not changed")]
    NotModified,
    /// Some feeds of the provider failed. `items` holds everything from the others. Announcements
    /// missing from it must not be treated as resolved.
    #[error("{message}")]
    Partial { items: Vec<ProviderIncident>, message: String },
    #[error("{message}")]
    Failed { message: String, retry_after: Option<Duration> },
}

impl FetchError {
    pub fn is_not_modified(&self) -> bool {
        matches!(self, Self::NotModified)
    }
}

#[derive(Clone)]
struct Cached {
    etag: Option<header::HeaderValue>,
    last_modified: Option<header::HeaderValue>,
    items: Vec<Parsed>,
    used: Millis,
}

/// Remembers validators and results per provider, so keep one instance for polling. Use a separate
/// instance to test a feed, otherwise the test may answer `NotModified`.
pub struct Fetcher {
    policy: NetPolicy,
    client: Result<reqwest::Client, String>,
    cache: Mutex<HashMap<u64, Cached>>,
    /// Fingerprint of the announcements last returned for a set of feeds.
    returned: Mutex<HashMap<u64, u64>>,
}

struct Failure {
    message: String,
    retry_after: Option<Duration>,
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self { message, retry_after: None }
    }
}

impl Fetcher {
    pub fn new(policy: NetPolicy) -> Self {
        let client = policy.http_client(5).timeout(TIMEOUT).build().map_err(|e| e.to_string());
        Self { policy, client, cache: Mutex::default(), returned: Mutex::default() }
    }

    /// Fetches all feeds of a provider and returns their announcements, newest first.
    ///
    /// Announcements whose state follows their announced times are re-evaluated on every call, so a
    /// maintenance window that opens is reported even though the feed itself is unchanged.
    pub async fn fetch(
        &self,
        provider_id: &str,
        format: &str,
        urls: &[String],
        mapping: Option<&JsonMapping>,
    ) -> Result<Vec<ProviderIncident>, FetchError> {
        if urls.is_empty() {
            return Err(FetchError::Failed {
                message: "no feed address is configured".into(),
                retry_after: None,
            });
        }
        let scope = |extra: &str| {
            let mut h = DefaultHasher::new();
            (provider_id, format, extra, mapping.and_then(|m| serde_json::to_string(m).ok())).hash(&mut h);
            h.finish()
        };
        let results =
            join_all(urls.iter().map(|u| self.one(scope(u), provider_id, format, u, mapping))).await;
        let mut parsed = vec![];
        let mut failures: Vec<Failure> = vec![];
        for r in results {
            match r {
                Ok(items) => parsed.extend(items),
                Err(f) => failures.push(f),
            }
        }
        let all_failed = failures.len() == urls.len();
        let retry_after = failures.iter().filter_map(|f| f.retry_after).max();
        let message = failures.into_iter().map(|f| f.message).collect::<Vec<_>>().join("; ");
        if all_failed {
            return Err(FetchError::Failed { message, retry_after });
        }
        let now = now_ms();
        let items: Vec<ProviderIncident> = merge(parsed).iter().map(|p| p.at(now)).collect();
        let key = scope(&urls.join("\n"));
        if !message.is_empty() {
            lock(&self.returned).remove(&key);
            return Err(FetchError::Partial { items, message });
        }
        let mut h = DefaultHasher::new();
        serde_json::to_string(&items).unwrap_or_default().hash(&mut h);
        let mut returned = lock(&self.returned);
        if returned.len() >= MAX_CACHED_FEEDS && !returned.contains_key(&key) {
            returned.clear();
        }
        if returned.insert(key, h.finish()) == Some(h.finish()) {
            return Err(FetchError::NotModified);
        }
        Ok(items)
    }

    /// Makes the next fetch return announcements even when nothing changed, for a caller that could
    /// not store the previous result.
    pub fn forget(&self) {
        lock(&self.returned).clear();
    }

    async fn one(
        &self,
        key: u64,
        provider_id: &str,
        format: &str,
        url: &str,
        mapping: Option<&JsonMapping>,
    ) -> Result<Vec<Parsed>, Failure> {
        let parsed_url = url::Url::parse(url).map_err(|e| format!("the feed address is invalid: {e}"))?;
        // Addresses of custom feeds may carry credentials, so messages name only the host.
        let host = parsed_url.host_str().unwrap_or_default().to_owned();
        if !matches!(parsed_url.scheme(), "http" | "https") {
            return Err("the feed address must start with http:// or https://".to_owned().into());
        }
        self.policy.check_url(&parsed_url).map_err(|e| format!("{host}: {e}"))?;
        let client = self.client.as_ref().map_err(Clone::clone)?;
        let cached = lock(&self.cache).get(&key).cloned();
        let mut request = client.get(parsed_url).header(
            header::ACCEPT,
            "application/json, application/atom+xml, application/rss+xml, application/xml;q=0.9, */*;q=0.5",
        );
        if let Some(c) = &cached {
            if let Some(v) = &c.etag {
                request = request.header(header::IF_NONE_MATCH, v);
            }
            if let Some(v) = &c.last_modified {
                request = request.header(header::IF_MODIFIED_SINCE, v);
            }
        }
        let response = request.send().await.map_err(|e| format!("{host}: {}", network_error(e)))?;
        let status = response.status();
        if let (StatusCode::NOT_MODIFIED, Some(c)) = (status, cached) {
            if let Some(c) = lock(&self.cache).get_mut(&key) {
                c.used = now_ms();
            }
            return Ok(c.items);
        }
        if !status.is_success() {
            let retry_after = response.headers().get(header::RETRY_AFTER).and_then(|v| v.to_str().ok());
            let retry_after = retry_after
                .and_then(|v| v.trim().parse().ok())
                .map(|s: u64| Duration::from_secs(s.min(86_400)));
            return Err(Failure {
                message: format!("{host} answered with HTTP {}", status.as_u16()),
                retry_after,
            });
        }
        let headers = response.headers().clone();
        let bytes = read(response, &host).await?;
        let content_type =
            headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default();
        let text = decode(&bytes, content_type);
        let items = parse(provider_id, format, &text, mapping).map_err(|e| format!("{host}: {e}"))?;
        let entry = Cached {
            etag: headers.get(header::ETAG).cloned(),
            last_modified: headers.get(header::LAST_MODIFIED).cloned(),
            items: items.clone(),
            used: now_ms(),
        };
        let mut cache = lock(&self.cache);
        if cache.len() >= MAX_CACHED_FEEDS
            && !cache.contains_key(&key)
            && let Some(oldest) = cache.iter().min_by_key(|(_, c)| c.used).map(|(k, _)| *k)
        {
            cache.remove(&oldest);
        }
        cache.insert(key, entry);
        Ok(items)
    }
}

/// The maps stay consistent even if a holder panicked, so poisoning is ignored.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn read(response: reqwest::Response, host: &str) -> Result<Vec<u8>, String> {
    let mut out = vec![];
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("{host}: {}", network_error(e)))?;
        if out.len() + chunk.len() > MAX_BYTES {
            return Err(format!("{host}: the feed is larger than {} MiB", MAX_BYTES / 1024 / 1024));
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

/// The innermost cause, which is what helps; reqwest's own message repeats the full address.
fn network_error(e: reqwest::Error) -> String {
    if e.is_timeout() {
        return "no answer in time".into();
    }
    let e = e.without_url();
    let mut cause: &dyn std::error::Error = &e;
    while let Some(next) = cause.source() {
        cause = next;
    }
    cause.to_string()
}

/// AWS serves UTF-16, which JSON and XML parsers do not detect themselves.
fn decode(bytes: &[u8], content_type: &str) -> String {
    use encoding_rs::{Encoding, UTF_8};
    let charset = |s: &str| {
        let (_, v) = s.split_once("charset=")?;
        Encoding::for_label(v.split(';').next()?.trim().trim_matches('"').as_bytes())
    };
    let declared = || {
        let head = String::from_utf8_lossy(&bytes[..bytes.len().min(200)]).into_owned();
        let (_, v) = head.strip_prefix("<?xml")?.split_once("?>")?.0.split_once("encoding=")?;
        Encoding::for_label(v.trim_start_matches(['"', '\'']).split(['"', '\'']).next()?.as_bytes())
    };
    let encoding = charset(&content_type.to_ascii_lowercase()).or_else(declared).unwrap_or(UTF_8);
    // A byte order mark overrides the declared encoding.
    encoding.decode(bytes).0.into_owned()
}

#[cfg(test)]
pub(crate) fn decode_for_test(bytes: &[u8], content_type: &str) -> String {
    decode(bytes, content_type)
}
