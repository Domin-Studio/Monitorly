//! `{{...}}` placeholders: secrets inside check specs, event fields inside automation text; and the
//! conditions that use the same field paths.

use std::collections::BTreeSet;

use monitorly_core::check::AssertionOp;
use regex::Regex;
use serde_json::Value;

/// Replaces every `{{prefix...}}` for which `lookup` returns a value; others stay as they are.
fn replace(text: &str, lookup: &mut dyn FnMut(&str) -> Option<String>) -> String {
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(start) = rest.find("{{") {
        let Some(len) = rest[start..].find("}}") else { break };
        let inner = rest[start + 2..start + len].trim();
        out.push_str(&rest[..start]);
        match lookup(inner) {
            Some(v) => out.push_str(&v),
            None => out.push_str(&rest[start..start + len + 2]),
        }
        rest = &rest[start + len + 2..];
    }
    out.push_str(rest);
    out
}

fn walk(v: &mut Value, f: &mut dyn FnMut(&mut String)) {
    match v {
        Value::String(s) => f(s),
        Value::Array(a) => a.iter_mut().for_each(|v| walk(v, f)),
        Value::Object(o) => o.values_mut().for_each(|v| walk(v, f)),
        _ => {}
    }
}

/// Names referenced as `{{secret:NAME}}` anywhere in a JSON value.
pub fn secret_names(v: &Value) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    walk(&mut v.clone(), &mut |s| {
        replace(s, &mut |key| {
            if let Some(n) = key.strip_prefix("secret:") {
                names.insert(n.trim().to_owned());
            }
            None
        });
    });
    names
}

/// Fills in secret values. Missing secrets are returned so the check can fail with a clear message
/// instead of sending the placeholder to the target.
pub fn resolve_secrets(v: &mut Value, lookup: impl Fn(&str) -> Option<String>) -> Result<(), String> {
    let mut missing = None;
    walk(v, &mut |s| {
        *s = replace(s, &mut |key| {
            let name = key.strip_prefix("secret:")?.trim();
            let value = lookup(name);
            if value.is_none() {
                missing.get_or_insert_with(|| name.to_owned());
            }
            value
        });
    });
    missing.map_or(Ok(()), Err)
}

/// Resolves a dotted path such as `monitor.tags.0`.
pub fn field<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(root, |v, key| match v {
        Value::Object(o) => o.get(key),
        Value::Array(a) => a.get(key.parse::<usize>().ok()?),
        _ => None,
    })
}

pub fn display(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Fills `{{event.path}}`. Unknown paths become empty. With `json` set, values are escaped for use
/// inside a JSON string.
pub fn render_event(text: &str, event: &Value, json: bool) -> String {
    replace(text, &mut |key| {
        let s = field(event, key.strip_prefix("event.")?).map(display).unwrap_or_default();
        Some(if json {
            let quoted = Value::String(s).to_string();
            quoted[1..quoted.len() - 1].to_owned()
        } else {
            s
        })
    })
}

pub fn condition(event: &Value, path: &str, op: AssertionOp, expected: &str) -> bool {
    let found = field(event, path).filter(|v| !v.is_null());
    let actual = found.map(display).unwrap_or_default();
    let numbers = || Some((actual.parse::<f64>().ok()?, expected.trim().parse::<f64>().ok()?));
    match op {
        AssertionOp::Exists => found.is_some(),
        AssertionOp::NotExists => found.is_none(),
        AssertionOp::Equals => actual == expected,
        AssertionOp::NotEquals => actual != expected,
        AssertionOp::Contains => match found {
            Some(Value::Array(a)) => a.iter().any(|v| display(v) == expected),
            _ => actual.contains(expected),
        },
        AssertionOp::NotContains => !condition(event, path, AssertionOp::Contains, expected),
        AssertionOp::Matches => Regex::new(expected).is_ok_and(|r| r.is_match(&actual)),
        AssertionOp::GreaterThan => numbers().is_some_and(|(a, b)| a > b),
        AssertionOp::LessThan => numbers().is_some_and(|(a, b)| a < b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn secrets_are_found_and_resolved_everywhere() {
        let mut v = json!({"url": "https://x/{{secret:key}}", "h": [{"v": "Bearer {{ secret:tok }}"}], "o": "{{var:x}}"});
        assert_eq!(secret_names(&v).into_iter().collect::<Vec<_>>(), ["key", "tok"]);
        resolve_secrets(&mut v, |n| Some(format!("<{n}>"))).unwrap();
        assert_eq!(v, json!({"url": "https://x/<key>", "h": [{"v": "Bearer <tok>"}], "o": "{{var:x}}"}));
        let mut v = json!("{{secret:gone}}");
        assert_eq!(resolve_secrets(&mut v, |_| None), Err("gone".into()));
        assert_eq!(resolve_secrets(&mut json!("{{unclosed"), |_| None), Ok(()));
    }

    #[test]
    fn a_secret_cannot_inject_another_placeholder() {
        let mut v = json!("{{secret:a}}");
        resolve_secrets(&mut v, |n| Some(if n == "a" { "{{secret:b}}".into() } else { "leak".into() }))
            .unwrap();
        assert_eq!(v, json!("{{secret:b}}"));
    }

    #[test]
    fn event_text_and_conditions() {
        let e = json!({"title": "say \"hi\"", "monitor": {"tags": ["prod"]}, "data": {"ms": 250}});
        assert_eq!(render_event("{{event.title}}|{{event.nope}}", &e, false), "say \"hi\"|");
        assert_eq!(render_event("{\"t\":\"{{event.title}}\"}", &e, true), r#"{"t":"say \"hi\""}"#);
        assert!(condition(&e, "monitor.tags", AssertionOp::Contains, "prod"));
        assert!(!condition(&e, "monitor.tags", AssertionOp::Contains, "pro"));
        assert!(condition(&e, "data.ms", AssertionOp::GreaterThan, "200"));
        assert!(!condition(&e, "title", AssertionOp::GreaterThan, "200"));
        assert!(condition(&e, "monitor.group", AssertionOp::NotExists, ""));
        assert!(!condition(&e, "title", AssertionOp::Matches, "("), "a broken pattern never matches");
    }
}
