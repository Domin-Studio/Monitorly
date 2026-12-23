//! Method payloads that have no counterpart in `monitorly-core`, and the checks applied to everything
//! a plugin returns. The SDK has matching guest-side types.

use monitorly_core::{Millis, check::CheckOutcome};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{manifest::is_web_url, ui::View};

/// Element of the `provider.fetch` result. The server adds the identifiers of a `ProviderIncident`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderItem {
    pub external_id: String,
    /// `incident` or `maintenance`.
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub body: String,
    /// `scheduled`, `active` or `resolved`.
    pub state: String,
    /// `none`, `minor`, `major` or `critical`.
    pub impact: String,
    #[serde(default)]
    pub components: Vec<String>,
    #[serde(default)]
    pub regions: Vec<String>,
    #[serde(default)]
    pub url: Option<String>,
    pub starts_at: Millis,
    #[serde(default)]
    pub ends_at: Option<Millis>,
    pub updated_at: Millis,
}

/// Result of `auth.authenticate`; `null` means the credentials were refused.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExternalIdentity {
    /// Stable identifier in the external system. Accounts are linked by this, not by email.
    pub external_id: String,
    pub email: String,
    pub name: String,
}

/// Result of `source.fetch`. Cells are text, numbers, booleans or null.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DataSet {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

const MAX_ITEMS: usize = 500;

fn decode<T: serde::de::DeserializeOwned>(v: Value) -> Result<T, String> {
    serde_json::from_value(v).map_err(|e| e.to_string())
}

fn encode(v: &impl Serialize) -> Result<Value, String> {
    serde_json::to_value(v).map_err(|e| e.to_string())
}

fn truncate(s: &mut String, max: usize) {
    if let Some((at, _)) = s.char_indices().nth(max) {
        s.truncate(at);
    }
}

/// Checks a method result and returns it in canonical form, ready for `serde_json::from_value`.
pub(crate) fn check_output(method: &str, value: Value) -> Result<Value, String> {
    match method {
        "monitor.check" => {
            let mut o: CheckOutcome = decode(value)?;
            truncate(&mut o.message, 500);
            if o.details.len() > 64 || o.latency_ms.is_some_and(|l| l < 0.0) {
                return Err("latency_ms must not be negative and details can hold at most 64 entries".into());
            }
            encode(&o)
        }
        "provider.fetch" => {
            let items: Vec<ProviderItem> = decode(value)?;
            if items.len() > MAX_ITEMS {
                return Err(format!("at most {MAX_ITEMS} items can be returned"));
            }
            for i in &items {
                let ok = !i.external_id.is_empty()
                    && i.external_id.len() <= 200
                    && !i.title.is_empty()
                    && matches!(i.kind.as_str(), "incident" | "maintenance")
                    && matches!(i.state.as_str(), "scheduled" | "active" | "resolved")
                    && matches!(i.impact.as_str(), "none" | "minor" | "major" | "critical")
                    && i.url.as_deref().is_none_or(is_web_url);
                if !ok {
                    return Err(format!("item {:?} has an invalid field", i.external_id));
                }
            }
            encode(&items)
        }
        "widget.render" | "status.render" => {
            let view: View = decode(value)?;
            view.validate()?;
            encode(&view)
        }
        "auth.authenticate" => {
            let id: Option<ExternalIdentity> = decode(value)?;
            if let Some(i) = &id {
                let email_ok = i.email.len() <= 254
                    && i.email.split_once('@').is_some_and(|(a, b)| !a.is_empty() && !b.is_empty())
                    && !i.email.contains(char::is_whitespace);
                if i.external_id.is_empty() || i.external_id.len() > 255 || !email_ok || i.name.len() > 400 {
                    return Err("external_id, email or name is invalid".into());
                }
            }
            encode(&id)
        }
        "source.fetch" => {
            let d: DataSet = decode(value)?;
            if d.columns.is_empty() || d.columns.len() > 50 || d.rows.len() > 5000 {
                return Err("a data set needs 1 to 50 columns and at most 5000 rows".into());
            }
            let scalar = |v: &Value| !v.is_array() && !v.is_object();
            if d.rows.iter().any(|r| r.len() != d.columns.len() || !r.iter().all(scalar)) {
                return Err("every row needs one plain value per column".into());
            }
            encode(&d)
        }
        // `notifier.send` and `event` succeed or fail; `action.run` returns whatever it documents.
        "notifier.send" | "event" => Ok(Value::Null),
        _ => Ok(value),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn outcomes() {
        let v = check_output("monitor.check", json!({"status": "up", "message": "é".repeat(900)})).unwrap();
        assert_eq!(v["message"].as_str().unwrap().chars().count(), 500);
        assert!(check_output("monitor.check", json!({"status": "fine", "message": ""})).is_err());
        assert!(
            check_output("monitor.check", json!({"status": "up", "message": "", "latency_ms": -1})).is_err()
        );
        assert!(check_output("monitor.check", Value::Null).is_err());
    }

    #[test]
    fn provider_items() {
        let item = |patch: Value| {
            let mut v = json!({"external_id": "1", "kind": "incident", "title": "T", "state": "active",
                "impact": "minor", "starts_at": 1, "updated_at": 2});
            v.as_object_mut().unwrap().extend(patch.as_object().unwrap().clone());
            check_output("provider.fetch", json!([v]))
        };
        assert!(item(json!({})).is_ok());
        for bad in [
            json!({"kind": "party"}),
            json!({"state": "open"}),
            json!({"impact": "huge"}),
            json!({"url": "javascript:1"}),
            json!({"external_id": ""}),
        ] {
            assert!(item(bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn identities_and_data() {
        assert_eq!(check_output("auth.authenticate", Value::Null).unwrap(), Value::Null);
        let id = |email: &str| {
            check_output("auth.authenticate", json!({"external_id": "7", "email": email, "name": "N"}))
        };
        assert!(id("a@example.com").is_ok());
        assert!(id("nobody").is_err() && id("a b@example.com").is_err() && id("@x").is_err());
        assert!(check_output("source.fetch", json!({"columns": ["a"], "rows": [[1], [null]]})).is_ok());
        assert!(check_output("source.fetch", json!({"columns": ["a"], "rows": [[{}]]})).is_err());
        assert!(check_output("source.fetch", json!({"columns": ["a"], "rows": [[1, 2]]})).is_err());
    }
}
