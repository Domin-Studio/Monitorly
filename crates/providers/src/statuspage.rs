//! Atlassian Statuspage and compatible APIs (incident.io): `summary.json`, `incidents.json` and
//! `scheduled-maintenances.json` share one shape.

use std::collections::HashMap;

use monitorly_core::Millis;
use serde_json::Value;

use crate::{
    Clock, Draft,
    text::{self, is_region, regions_in, state_from_word, time_value},
};

type Groups<'a> = HashMap<&'a str, &'a str>;

pub(crate) fn parse(provider_id: &str, doc: &Value) -> Result<Vec<Draft>, String> {
    let known = ["page", "status", "components", "incidents", "scheduled_maintenances"];
    if !known.iter().any(|k| doc.get(k).is_some()) {
        return Err("the response is not a Statuspage document".into());
    }
    let list = |k: &str| doc.get(k).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let groups: Groups = list("components")
        .iter()
        .filter_map(|c| Some((c.get("id")?.as_str()?, c.get("name")?.as_str()?)))
        .collect();
    let incidents = list("incidents").iter().map(|i| (i, false));
    let maintenance = list("scheduled_maintenances").iter().map(|i| (i, true));
    Ok(incidents.chain(maintenance).filter_map(|(i, m)| item(provider_id, i, m, &groups)).collect())
}

pub(crate) fn item(
    provider_id: &str,
    i: &Value,
    listed_as_maintenance: bool,
    groups: &Groups,
) -> Option<Draft> {
    let s = |k: &str| i.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
    let t = |k: &str| i.get(k).and_then(time_value);
    let updates = i.get("incident_updates").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let update_time = |u: &Value| {
        ["display_at", "created_at", "updated_at"].iter().find_map(|k| u.get(k).and_then(time_value))
    };

    let created = t("created_at").or_else(|| updates.iter().filter_map(update_time).min());
    let start = t("scheduled_for").or(t("started_at")).or(created)?;
    let mut d = Draft::new(s("id")?, s("name")?, start);
    d.maintenance =
        listed_as_maintenance || s("impact") == Some("maintenance") || t("scheduled_for").is_some();
    d.updated_at = t("updated_at").or(created).unwrap_or(start);
    d.url = s("shortlink").or(s("url")).map(str::to_owned);
    d.impact = impact(s("impact").unwrap_or("none"));
    let latest = updates.iter().max_by_key(|u| update_time(u).unwrap_or(Millis::MIN));
    let status = s("status").or_else(|| latest?.get("status")?.as_str()).unwrap_or_default();
    d.state = state_from_word(status).unwrap_or("active");
    d.ends_at =
        if d.state == "resolved" { t("resolved_at").or(Some(d.updated_at)) } else { t("scheduled_until") };
    if d.state == "scheduled" {
        if t("scheduled_for").is_some() {
            // Not every provider moves its maintenance to "in progress" when the window opens.
            d.clock = Clock::Window;
        } else if let (Some(start), end) =
            text::window_in(latest.and_then(|u| u.get("body")?.as_str()).unwrap_or_default(), d.updated_at)
        {
            (d.starts_at, d.ends_at, d.clock) = (start, end, Clock::Window);
        }
    }
    d.body = body(updates, update_time);
    for c in i.get("components").and_then(Value::as_array).into_iter().flatten() {
        let Some(name) = c.get("name").and_then(Value::as_str) else { continue };
        d.regions.extend(regions_in(name));
        match c.get("group_id").and_then(Value::as_str).and_then(|g| groups.get(g)) {
            Some(group) => {
                d.regions.extend(regions_in(group));
                // OVHcloud nests its groups by name: "Databases || PostgreSQL".
                d.components.push(format!("{group} / {name}").replace(" || ", " / "));
            }
            None => d.components.push(name.replace(" || ", " / ")),
        }
    }
    title_tags(provider_id, &mut d);
    Some(d)
}

/// Updates newest first, separated by blank lines.
fn body(updates: &[Value], time: impl Fn(&Value) -> Option<Millis>) -> String {
    let mut sorted: Vec<&Value> = updates.iter().collect();
    sorted.sort_by_key(|u| std::cmp::Reverse(time(u)));
    let texts = sorted.iter().filter_map(|u| u.get("body")?.as_str()).take(10);
    // Line breaks are significant in these bodies and must survive the HTML clean-up.
    texts.collect::<Vec<_>>().join("\n\n")
}

pub(crate) fn impact(word: &str) -> &'static str {
    match word.to_ascii_lowercase().as_str() {
        "minor" | "low" | "degraded" | "degraded_performance" | "warning" => "minor",
        "major" | "medium" | "partial_outage" | "high" => "major",
        "critical" | "major_outage" | "full_outage" | "outage" => "critical",
        _ => "none",
    }
}

/// Several providers tag their titles: OVHcloud writes `[GRA/SBG][Databases] - ...` (location, then
/// product), Scaleway `[SERVERLESS-JOBS] [FR-PAR] ...`.
fn title_tags(provider_id: &str, d: &mut Draft) {
    let mut rest = d.title.trim_start();
    let mut first = true;
    let (mut regions, mut components) = (vec![], vec![]);
    while let Some((tag, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
        if first && provider_id == "ovhcloud" {
            regions.extend(tag.split(['/', ',']).map(|r| r.trim().to_owned()));
        } else if is_region(tag.trim()) {
            regions.push(tag.trim().to_owned());
        } else if state_from_word(tag).is_none() {
            components.push(tag.to_owned());
        }
        first = false;
        rest = after.trim_start();
    }
    regions.extend(regions_in(rest));
    d.regions.splice(0..0, regions);
    d.components.extend(components);
}
