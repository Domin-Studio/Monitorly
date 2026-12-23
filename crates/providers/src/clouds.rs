//! Feeds with a format of their own: AWS, Google Cloud and Vultr.

use serde_json::Value;

use crate::{
    Clock, Draft,
    statuspage::impact,
    text::{mentions_maintenance, state_from_word, time_value, window_in},
};

fn array<'a>(v: &'a Value, what: &str) -> Result<&'a [Value], String> {
    v.as_array().map(Vec::as_slice).ok_or_else(|| format!("the response is not {what}"))
}

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

/// AWS writes numbers both as numbers and as strings.
fn number(v: &Value, key: &str) -> Option<i64> {
    let v = v.get(key)?;
    v.as_i64().or_else(|| v.as_str()?.trim().parse().ok())
}

/// `https://health.aws.amazon.com/public/currentevents`: the open events. Statuses are 0 resolved,
/// 1 informational, 2 degradation and 3 disruption. The region code is only found in the ARN.
pub(crate) fn aws(doc: &Value) -> Result<Vec<Draft>, String> {
    Ok(array(doc, "an AWS event list")?.iter().filter_map(aws_event).collect())
}

fn aws_event(e: &Value) -> Option<Draft> {
    let arn = text(e, "arn")?;
    let log = e.get("event_log").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let start =
        e.get("date").and_then(time_value).or_else(|| log.first()?.get("timestamp").and_then(time_value))?;
    let region = text(e, "region_name");
    let service = text(e, "service_name");
    let headline = text(e, "summary").or_else(|| text(log.last()?, "summary")).unwrap_or("Service event");
    let title = match (service, region) {
        (Some(s), Some(r)) => format!("{headline}: {s} ({r})"),
        (Some(s), None) => format!("{headline}: {s}"),
        (None, Some(r)) => format!("{headline} ({r})"),
        (None, None) => headline.to_owned(),
    };
    let mut d = Draft::new(arn, &title, start);
    d.updated_at = log.iter().filter_map(|l| l.get("timestamp").and_then(time_value)).max().unwrap_or(start);
    let status = number(e, "status").unwrap_or(1);
    d.impact = match status {
        3 => "critical",
        2 => "major",
        1 => "minor",
        _ => "none",
    };
    d.ends_at = e.get("end_time").and_then(time_value);
    if status == 0 || d.ends_at.is_some() {
        d.state = "resolved";
        d.ends_at = d.ends_at.or(Some(d.updated_at));
    }
    d.body = log.iter().rev().filter_map(|l| text(l, "message")).take(5).collect::<Vec<_>>().join("\n\n");
    d.regions = arn.split(':').nth(3).into_iter().chain(region).map(str::to_owned).collect();
    let impacted = e.get("impacted_services").and_then(Value::as_object).into_iter().flat_map(|o| o.values());
    d.components = service
        .into_iter()
        .chain(impacted.filter_map(|s| text(s, "service_name")))
        .map(str::to_owned)
        .collect();
    d.url = Some("https://health.aws.amazon.com/health/status".into());
    Some(d)
}

/// `https://status.cloud.google.com/incidents.json`: recent incidents, over once `end` is set.
/// Google does not publish planned maintenance here.
pub(crate) fn gcp(doc: &Value) -> Result<Vec<Draft>, String> {
    Ok(array(doc, "a Google Cloud incident list")?.iter().filter_map(gcp_incident).collect())
}

fn gcp_incident(i: &Value) -> Option<Draft> {
    let t = |k: &str| i.get(k).and_then(time_value);
    let start = t("begin").or(t("created"))?;
    let mut d = Draft::new(text(i, "id")?, text(i, "external_desc")?, start);
    d.updated_at = t("modified").unwrap_or(start);
    d.ends_at = t("end");
    if d.ends_at.is_some() {
        d.state = "resolved";
    }
    d.impact = match (text(i, "status_impact"), text(i, "severity")) {
        (Some("SERVICE_OUTAGE"), _) | (_, Some("high")) => "critical",
        (_, Some("medium")) => "major",
        (Some("SERVICE_INFORMATION"), _) => "none",
        _ => "minor",
    };
    let latest = i.get("most_recent_update");
    d.body = latest.and_then(|u| text(u, "text")).unwrap_or_default().to_owned();
    let titles = |v: Option<&Value>, keys: &[&str]| -> Vec<String> {
        let items = v.and_then(Value::as_array).into_iter().flatten();
        items
            .flat_map(|x| keys.iter().filter_map(|k| text(x, k)).map(str::to_owned).collect::<Vec<_>>())
            .collect()
    };
    d.components = titles(i.get("affected_products"), &["title"]);
    if d.components.is_empty() {
        d.components.extend(text(i, "service_name").map(str::to_owned));
    }
    d.regions = titles(i.get("currently_affected_locations"), &["id", "title"]);
    if d.regions.is_empty() {
        d.regions = titles(i.get("previously_affected_locations"), &["id", "title"]);
    }
    d.url = text(i, "uri").map(|u| format!("https://status.cloud.google.com/{}", u.trim_start_matches('/')));
    Some(d)
}

/// Vultr publishes `alerts.json` (flat, with a location code, including recently resolved alerts)
/// and `status.json` (open alerts nested below their location). Both use the same identifiers.
/// Maintenance is announced as an "ongoing" alert whose window is only given in the text.
pub(crate) fn vultr(doc: &Value) -> Result<Vec<Draft>, String> {
    let global = doc.get("service_alerts").and_then(Value::as_array);
    let regions = doc.get("regions").and_then(Value::as_object);
    if global.is_none() && regions.is_none() {
        return Err("the response is not a Vultr status document".into());
    }
    let mut out: Vec<Draft> = global.into_iter().flatten().filter_map(|a| vultr_alert(a, vec![])).collect();
    for (code, r) in regions.into_iter().flatten() {
        let names: Vec<String> = [Some(code.to_uppercase()), text(r, "location").map(str::to_owned)]
            .into_iter()
            .flatten()
            .collect();
        let alerts = r.get("alerts").and_then(Value::as_array).into_iter().flatten();
        out.extend(alerts.filter_map(|a| vultr_alert(a, names.clone())));
    }
    Ok(out)
}

fn vultr_alert(a: &Value, mut regions: Vec<String>) -> Option<Draft> {
    let published = a.get("start_date").and_then(time_value)?;
    let mut d = Draft::new(text(a, "id")?, text(a, "subject")?, published);
    let entries = a.get("entries").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let time = |e: &Value| e.get("updated_at").and_then(time_value);
    let mut sorted: Vec<&Value> = entries.iter().collect();
    sorted.sort_by_key(|e| std::cmp::Reverse(time(e)));
    let last_entry = sorted.first().and_then(|e| time(e));
    d.updated_at = a.get("updated_at").and_then(time_value).or(last_entry).unwrap_or(published);
    d.body = sorted.iter().filter_map(|e| text(e, "message")).take(10).collect::<Vec<_>>().join("\n\n");
    d.maintenance = mentions_maintenance(&d.title);
    d.state = state_from_word(text(a, "status").unwrap_or_default()).unwrap_or("active");
    if !d.maintenance {
        d.impact = if d.title.to_lowercase().contains("outage") { impact("major") } else { "minor" };
    }
    if d.maintenance
        && let (Some(start), end) = window_in(&d.body, published)
    {
        (d.starts_at, d.ends_at) = (start, end);
        if d.state != "resolved" {
            d.clock = Clock::Window;
        }
    }
    if d.state == "resolved" {
        d.ends_at = d.ends_at.or(Some(d.updated_at));
    }
    regions.extend(text(a, "region").map(str::to_uppercase));
    d.regions = regions;
    d.url = Some("https://status.vultr.com/".into());
    Some(d)
}
