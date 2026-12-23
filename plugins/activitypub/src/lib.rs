//! Checks a fediverse server through NodeInfo, which Mastodon, Pixelfed, PeerTube, Lemmy, Misskey and
//! most other ActivityPub software publish.

use monitorly_plugin_sdk::prelude::*;
use serde::Deserialize;

struct ActivityPub;

#[derive(Deserialize)]
struct Config {
    url: String,
    #[serde(default = "three_seconds")]
    max_latency_ms: f64,
    #[serde(default)]
    require_open_registrations: bool,
    #[serde(default)]
    expected_software: Option<String>,
}

fn three_seconds() -> f64 {
    3000.0
}

#[derive(Deserialize)]
struct Discovery {
    links: Vec<Link>,
}

#[derive(Deserialize)]
struct Link {
    rel: String,
    href: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NodeInfo {
    software: Software,
    #[serde(default)]
    open_registrations: bool,
    #[serde(default)]
    usage: Usage,
}

#[derive(Deserialize)]
struct Software {
    name: String,
    version: String,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Usage {
    users: Users,
    local_posts: Option<i64>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Users {
    total: Option<i64>,
    active_month: Option<i64>,
}

fn origin(url: &str) -> &str {
    let after = url.find("://").map_or(0, |i| i + 3);
    url[after..].find('/').map_or(url, |i| &url[..after + i])
}

/// Fetches JSON, turning every problem into a finished outcome.
fn fetch<T: serde::de::DeserializeOwned>(url: &str, timeout: u64) -> Result<(T, f64), CheckOutcome> {
    let request = HttpRequest::get(url).header("accept", "application/json").timeout_ms(timeout);
    let r = host::http(request).map_err(|e| {
        let kind = if e.contains("timed out") { FailureKind::Timeout } else { FailureKind::Connect };
        CheckOutcome::down(kind, format!("No answer: {e}"))
    })?;
    if !r.is_success() {
        return Err(CheckOutcome::down(
            FailureKind::Status,
            format!("NodeInfo answered with status {}", r.status),
        )
        .with("status_code", r.status));
    }
    let parsed =
        r.json().map_err(|_| CheckOutcome::down(FailureKind::Protocol, "NodeInfo is not valid JSON"))?;
    Ok((parsed, r.latency_ms))
}

fn check(c: &Config, timeout: u64) -> Result<CheckOutcome, CheckOutcome> {
    let origin = origin(&c.url);
    let (discovery, first) = fetch::<Discovery>(&format!("{origin}/.well-known/nodeinfo"), timeout)?;
    // The highest schema version is listed last or first depending on the software; compare names.
    let link = discovery
        .links
        .iter()
        .filter(|l| l.rel.contains("nodeinfo.diaspora.software/ns/schema/"))
        .max_by(|a, b| a.rel.cmp(&b.rel))
        .ok_or_else(|| CheckOutcome::down(FailureKind::Protocol, "The server does not publish NodeInfo"))?;
    let (info, second) = fetch::<NodeInfo>(&link.href, timeout)?;

    let latency = first.max(second);
    let Software { name, version } = &info.software;
    let outcome = match &c.expected_software {
        Some(want) if !want.is_empty() && !want.eq_ignore_ascii_case(name) => {
            CheckOutcome::down(FailureKind::Assertion, format!("Expected {want}, but the server runs {name}"))
        }
        _ if c.require_open_registrations && !info.open_registrations => {
            CheckOutcome::down(FailureKind::Assertion, "Registrations are closed")
        }
        _ if latency > c.max_latency_ms => CheckOutcome::degraded(
            latency,
            FailureKind::Threshold,
            format!("Answered in {latency:.0} ms, slower than {:.0} ms", c.max_latency_ms),
        ),
        _ => CheckOutcome::up(latency, format!("{name} {version}")),
    };
    Ok([
        ("users", info.usage.users.total),
        ("active_month", info.usage.users.active_month),
        ("posts", info.usage.local_posts),
    ]
    .into_iter()
    .filter_map(|(k, v)| Some((k, v?)))
    .fold(outcome, |o, (k, v)| o.with(k, v))
    .with("software", name.as_str())
    .with("version", version.as_str())
    .with("open_registrations", info.open_registrations))
}

impl Plugin for ActivityPub {
    fn check(_: &Context, request: CheckRequest) -> Result<CheckOutcome> {
        let config: Config = request.config()?;
        // Two requests share the time available.
        Ok(check(&config, (request.timeout_ms / 2).max(1000)).unwrap_or_else(|o| o))
    }
}

export_plugin!(ActivityPub);

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const WELL_KNOWN: &str = "https://social.example/.well-known/nodeinfo";
    const INFO: &str = "https://social.example/nodeinfo/2.0";

    fn mock() -> testing::MockHost {
        testing::MockHost::new()
            .respond_json("GET", WELL_KNOWN, 200, json!({"links": [
                {"rel": "http://nodeinfo.diaspora.software/ns/schema/1.0", "href": "https://social.example/old"},
                {"rel": "http://nodeinfo.diaspora.software/ns/schema/2.0", "href": INFO}]}))
            .respond_json("GET", INFO, 200, json!({"version": "2.0", "software": {"name": "mastodon", "version": "4.5.1"},
                "openRegistrations": false, "usage": {"users": {"total": 120, "activeMonth": 40}, "localPosts": 9000}}))
    }

    fn check(patch: Value) -> CheckOutcome {
        let mut c = json!({"url": "https://social.example/about"});
        c.as_object_mut().unwrap().extend(patch.as_object().unwrap().clone());
        ActivityPub::check(&Context::default(), CheckRequest::new(c)).unwrap()
    }

    #[test]
    fn reports_software_and_usage() {
        let _m = mock().install();
        let o = check(json!({}));
        assert_eq!((o.status, o.message.as_str()), (CheckStatus::Up, "mastodon 4.5.1"));
        assert_eq!((&o.details["users"], &o.details["posts"]), (&json!(120), &json!(9000)));
    }

    #[test]
    fn applies_expectations() {
        let _m = mock().install();
        assert_eq!(check(json!({"max_latency_ms": 5})).status, CheckStatus::Degraded);
        assert_eq!(check(json!({"require_open_registrations": true})).failure, Some(FailureKind::Assertion));
        assert_eq!(check(json!({"expected_software": "pixelfed"})).status, CheckStatus::Down);
        assert_eq!(check(json!({"expected_software": "Mastodon"})).status, CheckStatus::Up);
    }

    #[test]
    fn failures() {
        let _m = mock().respond("GET", INFO, 503, "").install();
        assert_eq!(check(json!({})).failure, Some(FailureKind::Status));
        let _m = testing::MockHost::new().fail("GET", WELL_KNOWN, "the request timed out").install();
        assert_eq!(check(json!({})).failure, Some(FailureKind::Timeout));
        let _m =
            testing::MockHost::new().respond_json("GET", WELL_KNOWN, 200, json!({"links": []})).install();
        assert_eq!(check(json!({})).failure, Some(FailureKind::Protocol));
        let _m = testing::MockHost::new().respond("GET", WELL_KNOWN, 200, "<html>").install();
        assert_eq!(check(json!({})).failure, Some(FailureKind::Protocol));
    }
}
