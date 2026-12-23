//! Slack incidents from the public Slack Status API (v2.0.0).

use monitorly_plugin_sdk::{prelude::*, time::parse_rfc3339};
use serde::Deserialize;

struct SlackStatus;

const API: &str = "https://slack-status.com/api/v2.0.0";
/// Older entries never change and only cost space.
const HISTORY_MS: i64 = 30 * 86_400_000;

#[derive(Deserialize)]
struct Current {
    #[serde(default)]
    active_incidents: Vec<Incident>,
}

#[derive(Deserialize)]
struct Incident {
    id: serde_json::Value,
    date_created: String,
    #[serde(default)]
    date_updated: Option<String>,
    title: String,
    /// `incident`, `outage`, `notice` or `maintenance`.
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    services: Vec<String>,
    /// Newest first.
    #[serde(default)]
    notes: Vec<Note>,
}

#[derive(Deserialize)]
struct Note {
    #[serde(default)]
    body: String,
}

fn fetch<T: serde::de::DeserializeOwned>(path: &str) -> Result<T> {
    let r = host::http(HttpRequest::get(format!("{API}/{path}")))
        .map_err(|e| Error::retryable(format!("Could not reach Slack Status: {e}")))?;
    if r.is_success() { r.json() } else { Err(r.error("Slack Status")) }
}

/// Notes are HTML; Monitorly shows plain text.
fn plain_text(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let tag = &rest[start + 1..];
        let end = tag.find('>').filter(|_| tag.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/'));
        let Some(end) = end else {
            // Just a less-than sign.
            out.push('<');
            rest = tag;
            continue;
        };
        let name = tag[..end].trim_start_matches('/').to_ascii_lowercase();
        let name = name.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or_default();
        if matches!(name, "p" | "br" | "li" | "ul" | "ol" | "div") {
            out.push('\n');
        }
        rest = &tag[end + 1..];
    }
    out.push_str(rest);
    // `&amp;` last, so that `&amp;lt;` becomes `&lt;` and not `<`.
    let decoded =
        [("&nbsp;", " "), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&amp;", "&")]
            .iter()
            .fold(out, |s, (from, to)| s.replace(from, to));
    decoded.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

fn convert(i: Incident, now: i64) -> Option<ProviderItem> {
    let starts_at = parse_rfc3339(&i.date_created)?;
    let updated_at = i.date_updated.as_deref().and_then(parse_rfc3339).unwrap_or(starts_at);
    let maintenance = i.kind == "maintenance";
    // Slack uses "ok" and "completed" in older entries and "resolved" in newer ones.
    let resolved = matches!(i.status.as_str(), "resolved" | "ok" | "completed" | "cancelled");
    let state = if resolved {
        "resolved"
    } else if i.status == "scheduled" || (maintenance && starts_at > now) {
        "scheduled"
    } else {
        "active"
    };
    let impact = match i.kind.as_str() {
        "outage" => "critical",
        "incident" => "major",
        "notice" => "minor",
        _ => "none",
    };
    Some(ProviderItem {
        external_id: i.id.as_str().map_or_else(|| i.id.to_string(), str::to_owned),
        kind: if maintenance { "maintenance" } else { "incident" }.into(),
        title: i.title,
        body: i.notes.first().map(|n| plain_text(&n.body)).unwrap_or_default(),
        state: state.into(),
        impact: impact.into(),
        components: i.services,
        regions: vec![],
        url: i.url.filter(|u| u.starts_with("https://")),
        starts_at,
        ends_at: resolved.then_some(updated_at),
        updated_at,
    })
}

impl Plugin for SlackStatus {
    fn fetch_provider(_: &Context, _: ProviderRequest) -> Result<Vec<ProviderItem>> {
        let now = host::now_ms();
        let active = fetch::<Current>("current")?.active_incidents;
        // Resolved entries only appear in the history, and are needed to close what was open.
        let history = fetch::<Vec<Incident>>("history")?;
        let mut items: Vec<ProviderItem> = Vec::new();
        for item in active.into_iter().chain(history).filter_map(|i| convert(i, now)) {
            let recent = item.state != "resolved" || item.updated_at > now - HISTORY_MS;
            if recent && !items.iter().any(|i| i.external_id == item.external_id) {
                items.push(item);
            }
        }
        items.truncate(200);
        Ok(items)
    }
}

export_plugin!(SlackStatus);

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn incident(id: i64, kind: &str, status: &str, created: &str) -> Value {
        json!({"id": id, "date_created": created, "date_updated": created, "title": format!("Issue {id}"),
            "type": kind, "status": status, "url": format!("https://slack-status.com/{id}"),
            "services": ["Messaging"], "notes": [{"date_created": created, "body": "Newest"}, {"body": "Old"}]})
    }

    fn mock(active: Vec<Value>, history: Vec<Value>) -> testing::MockHost {
        testing::MockHost::new()
            .respond_json(
                "GET",
                &format!("{API}/current"),
                200,
                json!({"status": "active", "active_incidents": active}),
            )
            .respond_json("GET", &format!("{API}/history"), 200, json!(history))
    }

    #[test]
    fn merges_current_and_recent_history() {
        let _m = mock(
            vec![incident(3, "outage", "active", "2025-12-31T10:00:00-08:00")],
            vec![
                incident(3, "outage", "active", "2025-12-31T10:00:00-08:00"),
                incident(2, "incident", "resolved", "2025-12-20T10:00:00-08:00"),
                incident(1, "incident", "resolved", "2025-06-01T10:00:00-07:00"),
                json!({"id": 9, "date_created": "soon", "title": "Unreadable date"}),
            ],
        )
        .install();
        let items = SlackStatus::fetch_provider(&Context::default(), ProviderRequest::default()).unwrap();
        let summary: Vec<_> =
            items.iter().map(|i| (i.external_id.as_str(), i.state.as_str(), i.impact.as_str())).collect();
        assert_eq!(summary, [("3", "active", "critical"), ("2", "resolved", "major")]);
        assert_eq!((items[0].body.as_str(), items[0].ends_at), ("Newest", None));
        assert_eq!(items[1].ends_at, Some(items[1].updated_at));
    }

    #[test]
    fn future_maintenance_is_scheduled() {
        let _m = mock(vec![incident(1, "maintenance", "active", "2026-01-05T10:00:00Z")], vec![]).install();
        let items = SlackStatus::fetch_provider(&Context::default(), ProviderRequest::default()).unwrap();
        assert_eq!((items[0].kind.as_str(), items[0].state.as_str()), ("maintenance", "scheduled"));
    }

    #[test]
    fn notes_become_plain_text() {
        let html = "<p>All <strong>good</strong> &amp;lt; now.&nbsp;</p><ul><li>One</li><li>Two</li></ul><p><br></p>";
        assert_eq!(plain_text(html), "All good &lt; now.\nOne\nTwo");
        assert_eq!(plain_text("5 < 6 > <b>4</b> <"), "5 < 6 > 4 <");
        assert_eq!(plain_text("plain"), "plain");
    }

    #[test]
    fn partial_data_is_an_error() {
        // Returning only half would make open incidents look resolved.
        let m = testing::MockHost::new().respond_json("GET", &format!("{API}/current"), 200, json!({}));
        let _m = m.respond("GET", &format!("{API}/history"), 503, "").install();
        let e = SlackStatus::fetch_provider(&Context::default(), ProviderRequest::default()).unwrap_err();
        assert!(e.retryable);
    }
}
