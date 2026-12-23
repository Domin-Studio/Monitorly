//! Custom JSON feeds and inbound webhooks.

use std::collections::{BTreeMap, HashMap};

use monitorly_core::{Error, Result, model::ProviderIncident, now_ms};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Clock, Draft, merge, statuspage, text};

/// Where to find each value in a custom JSON document. Paths are dotted, may contain array indexes
/// and look into every element of an array otherwise: `data.incidents`, `updates.0.text`,
/// `components.name`. An empty path tries common names.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct JsonMapping {
    /// The list of announcements. The other paths start at one of its elements.
    pub items: String,
    pub id: String,
    pub title: String,
    pub body: String,
    pub state: String,
    pub kind: String,
    pub impact: String,
    pub start: String,
    pub end: String,
    pub updated: String,
    pub components: String,
    pub regions: String,
    pub url: String,
    /// The feed's own words mapped to `scheduled`, `active` or `resolved`.
    pub state_values: BTreeMap<String, String>,
    /// The feed's own words mapped to `incident` or `maintenance`.
    pub kind_values: BTreeMap<String, String>,
    /// The feed's own words mapped to `none`, `minor`, `major` or `critical`.
    pub impact_values: BTreeMap<String, String>,
}

impl JsonMapping {
    pub fn validate(&self) -> Result<()> {
        let paths = [
            ("items", &self.items),
            ("id", &self.id),
            ("title", &self.title),
            ("body", &self.body),
            ("state", &self.state),
            ("kind", &self.kind),
            ("impact", &self.impact),
            ("start", &self.start),
            ("end", &self.end),
            ("updated", &self.updated),
            ("components", &self.components),
            ("regions", &self.regions),
            ("url", &self.url),
        ];
        for (name, path) in paths {
            if path.len() > 200 || path.split('.').count() > 12 {
                return Err(Error::field(&format!("mapping.{name}"), "The path is too long"));
            }
        }
        let tables = [
            ("state_values", &self.state_values, STATES),
            ("kind_values", &self.kind_values, KINDS),
            ("impact_values", &self.impact_values, IMPACTS),
        ];
        for (name, table, allowed) in tables {
            if table.len() > 100 {
                return Err(Error::field(&format!("mapping.{name}"), "At most 100 values can be mapped"));
            }
            if let Some(bad) = table.values().find(|v| !allowed.contains(&v.as_str())) {
                let message = format!("{bad} is not one of {}", allowed.join(", "));
                return Err(Error::field(&format!("mapping.{name}"), message));
            }
        }
        Ok(())
    }
}

const STATES: &[&str] = &["scheduled", "active", "resolved"];
const KINDS: &[&str] = &["incident", "maintenance"];
const IMPACTS: &[&str] = &["none", "minor", "major", "critical"];

/// Every value a path leads to.
fn lookup<'a>(root: &'a Value, path: &str) -> Vec<&'a Value> {
    let mut current = vec![root];
    let path = path.trim().trim_start_matches('$').trim_start_matches('.');
    for key in path.split('.').filter(|k| !k.is_empty()) {
        let mut next = vec![];
        for v in current {
            match (v, key.parse::<usize>()) {
                (Value::Array(a), Ok(i)) => next.extend(a.get(i)),
                (Value::Array(a), Err(_)) => next.extend(a.iter().filter_map(|x| x.get(key))),
                _ => next.extend(v.get(key)),
            }
        }
        current = next;
    }
    current
}

struct Fields<'a>(&'a Value);

impl<'a> Fields<'a> {
    fn values(&self, path: &str, common: &[&str]) -> Vec<&'a Value> {
        let usable = |path: &str| {
            let found = lookup(self.0, path);
            if found.iter().any(|v| !v.is_null() && v.as_str() != Some("")) { found } else { vec![] }
        };
        if path.trim().is_empty() {
            common.iter().map(|c| usable(c)).find(|v| !v.is_empty()).unwrap_or_default()
        } else {
            usable(path)
        }
    }

    fn text(&self, path: &str, common: &[&str]) -> Option<String> {
        self.values(path, common).into_iter().find_map(scalar)
    }

    fn time(&self, path: &str, common: &[&str]) -> Option<i64> {
        self.values(path, common).into_iter().find_map(text::time_value)
    }

    /// Names from strings, from objects with a `name` and from comma-separated text.
    fn names(&self, path: &str, common: &[&str]) -> Vec<String> {
        let mut out = vec![];
        for v in self.values(path, common) {
            let items = v.as_array().map_or(std::slice::from_ref(v), Vec::as_slice);
            for i in items {
                match i {
                    Value::Object(_) => {
                        out.extend(["name", "title", "id"].iter().find_map(|k| scalar(i.get(k)?)))
                    }
                    Value::String(s) => out.extend(s.split(',').map(str::to_owned)),
                    other => out.extend(scalar(other)),
                }
            }
        }
        out
    }
}

fn scalar(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn mapped(table: &BTreeMap<String, String>, word: &str, allowed: &[&'static str]) -> Option<&'static str> {
    let own = table.iter().find(|(k, _)| k.trim().eq_ignore_ascii_case(word.trim())).map(|(_, v)| v.as_str());
    let word = own.unwrap_or(word).to_ascii_lowercase();
    allowed.iter().copied().find(|a| *a == word)
}

pub(crate) fn parse(doc: &Value, mapping: Option<&JsonMapping>) -> Result<Vec<Draft>, String> {
    let default = JsonMapping::default();
    let m = mapping.unwrap_or(&default);
    let lists = if m.items.trim().is_empty() {
        let common = ["incidents", "items", "events", "announcements", "alerts", "data", "results"];
        let list = common.iter().filter_map(|k| doc.get(k)).find(|v| v.is_array());
        vec![list.unwrap_or(doc)]
    } else {
        lookup(doc, &m.items)
    };
    if lists.is_empty() {
        return Err(format!("the document has nothing at {}", m.items));
    }
    let items: Vec<&Value> = lists
        .into_iter()
        .flat_map(|v| match v {
            Value::Array(a) => a.iter().collect(),
            other => vec![other],
        })
        .collect();
    let drafts: Vec<Draft> = items.iter().filter_map(|i| item(i, m)).collect();
    if drafts.is_empty() && !items.is_empty() {
        return Err("none of the entries has a title; check the field paths".into());
    }
    Ok(drafts)
}

fn item(v: &Value, m: &JsonMapping) -> Option<Draft> {
    let f = Fields(v);
    let title = f.text(&m.title, &["title", "name", "subject", "summary", "headline"])?;
    let start = f.time(
        &m.start,
        &["starts_at", "scheduled_for", "started_at", "start", "start_time", "begin", "date", "created_at"],
    );
    let updated = f.time(&m.updated, &["updated_at", "updated", "modified", "last_updated"]);
    let ends = f.time(&m.end, &["ends_at", "scheduled_until", "resolved_at", "end", "end_time", "ended_at"]);
    let now = now_ms();
    let start_known = start.or(updated).is_some();
    let starts_at = start.or(updated).unwrap_or(now);
    // A new identifier on every fetch would create a new announcement each time, so the title has
    // to do when there is no identifier.
    let id = f.text(&m.id, &["id", "external_id", "guid", "uuid", "key", "number"]);
    let id = id.unwrap_or_else(|| match start {
        Some(s) => format!("{s} {title}"),
        None => title.clone(),
    });

    let mut d = Draft::new(&id, &title, starts_at);
    d.ends_at = ends;
    d.updated_at = updated.unwrap_or(if start_known { starts_at.min(now) } else { now });
    d.body = f
        .text(&m.body, &["body", "description", "message", "content", "text", "details"])
        .unwrap_or_default();
    d.url = f.text(&m.url, &["url", "link", "shortlink", "href"]);
    d.components = f.names(&m.components, &["components", "services", "affected_components", "service"]);
    d.regions = f.names(&m.regions, &["regions", "locations", "region", "location"]);

    let state = f.text(&m.state, &["state", "status"]);
    let kind = f.text(&m.kind, &["kind", "type", "category"]);
    d.maintenance = match kind.as_deref().and_then(|k| mapped(&m.kind_values, k, KINDS)) {
        Some(k) => k == "maintenance",
        None => {
            text::mentions_maintenance(kind.as_deref().unwrap_or_default())
                || text::mentions_maintenance(&title)
                || f.0.get("scheduled_for").is_some_and(|v| !v.is_null())
        }
    };
    if let Some(i) = f.text(&m.impact, &["impact", "severity"]) {
        d.impact = mapped(&m.impact_values, &i, IMPACTS).unwrap_or_else(|| statuspage::impact(&i));
    }
    let word = state
        .as_deref()
        .and_then(|s| mapped(&m.state_values, s, STATES).or_else(|| text::state_from_word(s)));
    match word {
        Some("scheduled") if start.is_some() && (ends.is_some() || starts_at > d.updated_at) => {
            d.clock = Clock::Window
        }
        Some(s) => d.state = s,
        None => d.clock = Clock::Window,
    }
    if d.state == "resolved" {
        d.ends_at = d.ends_at.or(Some(d.updated_at.max(d.starts_at)));
    }
    Some(d)
}

/// Reads a webhook body: a Statuspage notification, or JSON described by `mapping` (one object or a
/// list). A Statuspage component update carries no announcement and yields an empty list.
pub fn parse_webhook(
    provider_id: &str,
    body: &Value,
    mapping: Option<&JsonMapping>,
) -> Result<Vec<ProviderIncident>> {
    // The dashboard always sends a mapping; one without entries changes nothing.
    let mapping = mapping.filter(|m| **m != JsonMapping::default());
    let drafts = if mapping.is_none() && body.get("page").is_some() {
        let none = HashMap::new();
        match body.get("incident") {
            Some(i) => vec![statuspage::item(provider_id, i, false, &none).ok_or_else(|| {
                Error::invalid("The incident in this notification has no id, name or time")
            })?],
            None if body.get("component_update").is_some() || body.get("component").is_some() => vec![],
            None => statuspage::parse(provider_id, body).map_err(Error::invalid)?,
        }
    } else if body.is_object() || body.is_array() {
        parse(body, mapping).map_err(Error::invalid)?
    } else {
        return Err(Error::invalid("The request body must be a JSON object or array"));
    };
    let now = now_ms();
    Ok(merge(drafts.into_iter().filter_map(|d| d.finish(provider_id))).iter().map(|p| p.at(now)).collect())
}
