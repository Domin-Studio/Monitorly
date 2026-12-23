//! The JSON-schema subset used for plugin settings and configuration forms.
//!
//! Supported: `type` (string, number, integer, boolean, array, object), `title`, `description`, `enum`,
//! `default`, `required`, `properties`, `items`, `format` (`password`, `uri`), `minimum`, `maximum`.
//! Anything else is rejected when a package is parsed, so authors find out before their users do.

use std::collections::BTreeMap;

use monitorly_core::{Error, Result};
use serde_json::{Map, Value};

const KEYWORDS: &[&str] = &[
    "type",
    "title",
    "description",
    "enum",
    "default",
    "required",
    "properties",
    "items",
    "format",
    "minimum",
    "maximum",
];
const MAX_DEPTH: usize = 6;

fn kind(schema: &Value) -> &str {
    schema["type"].as_str().unwrap_or("object")
}

fn properties(schema: &Value) -> impl Iterator<Item = (&String, &Value)> {
    schema["properties"].as_object().into_iter().flatten()
}

fn is_required(schema: &Value, name: &str) -> bool {
    schema["required"].as_array().is_some_and(|r| r.iter().any(|v| v == name))
}

/// Checks that a schema is an object schema within the supported subset. `null` means "no fields".
pub fn validate_schema(schema: &Value) -> Result<()> {
    if schema.is_null() {
        return Ok(());
    }
    if kind(schema) != "object" {
        return Err(Error::invalid("a configuration schema must have type \"object\""));
    }
    check_schema(schema, "schema", 0)
}

fn check_schema(schema: &Value, at: &str, depth: usize) -> Result<()> {
    let bad = |m: String| Err(Error::invalid(format!("{at}: {m}")));
    let Some(map) = schema.as_object() else { return bad("must be an object".into()) };
    if depth > MAX_DEPTH {
        return bad("is nested too deeply".into());
    }
    if let Some(k) = map.keys().find(|k| !KEYWORDS.contains(&k.as_str())) {
        return bad(format!("keyword \"{k}\" is not supported"));
    }
    if map.get("type").is_some_and(|t| !t.is_string()) {
        return bad("type must be a string".into());
    }
    match kind(schema) {
        "string" | "number" | "integer" | "boolean" => {}
        "array" => match map.get("items") {
            Some(items) => check_schema(items, &format!("{at}.items"), depth + 1)?,
            None => return bad("an array needs \"items\"".into()),
        },
        "object" => {
            if map.get("properties").is_some_and(|p| !p.is_object()) {
                return bad("properties must be an object".into());
            }
            for (name, s) in properties(schema) {
                check_schema(s, &format!("{at}.{name}"), depth + 1)?;
            }
            if let Some(r) = map.get("required") {
                let known = |v: &Value| v.as_str().is_some_and(|n| schema["properties"].get(n).is_some());
                if !r.as_array().is_some_and(|r| r.iter().all(known)) {
                    return bad("required must list declared properties".into());
                }
            }
        }
        other => return bad(format!("type \"{other}\" is not supported")),
    }
    if let Some(f) = map.get("format")
        && !matches!(f.as_str(), Some("password" | "uri"))
    {
        return bad("format must be \"password\" or \"uri\"".into());
    }
    if map.get("enum").is_some_and(|e| !e.as_array().is_some_and(|e| !e.is_empty())) {
        return bad("enum must be a non-empty array".into());
    }
    if ["minimum", "maximum"].iter().any(|k| map.get(*k).is_some_and(|v| !v.is_number())) {
        return bad("minimum and maximum must be numbers".into());
    }
    if let Some(d) = map.get("default") {
        let mut errors = BTreeMap::new();
        check(schema, d, "default", &mut errors);
        if let Some(m) = errors.values().next() {
            return bad(format!("default {m}"));
        }
    }
    Ok(())
}

/// Validates a configuration. Errors are keyed by field path, e.g. `retries` or `targets[2].url`.
/// Fields the schema does not know are ignored, so removing a setting does not break stored configs.
pub fn validate_config(schema: &Value, value: &Value) -> std::result::Result<(), BTreeMap<String, String>> {
    let mut errors = BTreeMap::new();
    if !schema.is_null() {
        let empty = Value::Object(Map::new());
        check(schema, if value.is_null() { &empty } else { value }, "", &mut errors);
    }
    if errors.is_empty() { Ok(()) } else { Err(errors) }
}

fn check(schema: &Value, value: &Value, path: &str, errors: &mut BTreeMap<String, String>) {
    let mut fail = |m: String| {
        errors.insert(if path.is_empty() { "config".into() } else { path.to_owned() }, m);
    };
    let type_ok = match kind(schema) {
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => value.is_i64() || value.is_u64() || value.as_f64().is_some_and(|f| f.fract() == 0.0),
        "boolean" => value.is_boolean(),
        "array" => value.is_array(),
        _ => value.is_object(),
    };
    if !type_ok {
        return fail(
            match kind(schema) {
                "string" => "must be text",
                "number" => "must be a number",
                "integer" => "must be a whole number",
                "boolean" => "must be true or false",
                "array" => "must be a list",
                _ => "must be an object",
            }
            .into(),
        );
    }
    if let Some(options) = schema["enum"].as_array()
        && !options.contains(value)
    {
        let names: Vec<String> =
            options.iter().map(|o| o.as_str().map_or_else(|| o.to_string(), str::to_owned)).collect();
        return fail(format!("must be one of {}", names.join(", ")));
    }
    if let Some(n) = value.as_f64() {
        if let Some(min) = schema["minimum"].as_f64()
            && n < min
        {
            return fail(format!("must be at least {min}"));
        }
        if let Some(max) = schema["maximum"].as_f64()
            && n > max
        {
            return fail(format!("must be at most {max}"));
        }
    }
    if schema["format"] == "uri"
        && let Some(s) = value.as_str()
        && !s.is_empty()
        && !url::Url::parse(s).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
    {
        return fail("must be a URL starting with http:// or https://".into());
    }
    match value {
        Value::Array(items) => {
            for (i, v) in items.iter().enumerate() {
                check(&schema["items"], v, &format!("{path}[{i}]"), errors);
            }
        }
        Value::Object(map) => {
            for (name, s) in properties(schema) {
                let field = if path.is_empty() { name.clone() } else { format!("{path}.{name}") };
                match map.get(name) {
                    None | Some(Value::Null) if !is_required(schema, name) => {}
                    None | Some(Value::Null) => {
                        errors.insert(field, "is required".into());
                    }
                    Some(Value::String(v)) if v.is_empty() => {
                        if is_required(schema, name) {
                            errors.insert(field, "is required".into());
                        }
                    }
                    Some(v) => check(s, v, &field, errors),
                }
            }
        }
        _ => {}
    }
}

/// Fills in defaults and drops fields the schema does not declare. Apply before calling a plugin.
pub fn with_defaults(schema: &Value, value: &Value) -> Value {
    if schema.is_null() {
        return value.clone();
    }
    match (kind(schema), value) {
        ("object", Value::Object(_) | Value::Null) => {
            let mut out = Map::new();
            for (name, s) in properties(schema) {
                match value.get(name) {
                    Some(v) if !v.is_null() => {
                        out.insert(name.clone(), with_defaults(s, v));
                    }
                    _ => {
                        if let Some(d) = s.get("default") {
                            out.insert(name.clone(), d.clone());
                        }
                    }
                }
            }
            Value::Object(out)
        }
        ("array", Value::Array(items)) => {
            Value::Array(items.iter().map(|v| with_defaults(&schema["items"], v)).collect())
        }
        _ => value.clone(),
    }
}

/// Top-level fields with `format: "password"`. The server stores these in the vault and masks them.
pub fn password_fields(schema: &Value) -> Vec<String> {
    properties(schema).filter(|(_, s)| s["format"] == "password").map(|(n, _)| n.clone()).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn schema() -> Value {
        json!({
            "type": "object",
            "required": ["url", "token"],
            "properties": {
                "url": { "type": "string", "format": "uri", "title": "Address" },
                "token": { "type": "string", "format": "password" },
                "retries": { "type": "integer", "minimum": 0, "maximum": 5, "default": 2 },
                "ratio": { "type": "number" },
                "mode": { "type": "string", "enum": ["fast", "slow"], "default": "fast" },
                "targets": { "type": "array", "items": {
                    "type": "object", "required": ["id"],
                    "properties": { "id": { "type": "string" }, "on": { "type": "boolean", "default": true } }
                } }
            }
        })
    }

    #[test]
    fn accepts_valid_and_reports_each_field() {
        let s = schema();
        validate_schema(&s).unwrap();
        assert!(
            validate_config(&s, &json!({"url": "https://a.example", "token": "x", "retries": 3})).is_ok()
        );
        let e = validate_config(
            &s,
            &json!({"url": "ftp://x", "retries": 9, "ratio": "a", "mode": "warp", "targets": [{"id": "a"}, {"on": 1}]}),
        )
        .unwrap_err();
        assert_eq!(e["url"], "must be a URL starting with http:// or https://");
        assert_eq!(e["token"], "is required");
        assert_eq!(e["retries"], "must be at most 5");
        assert_eq!(e["ratio"], "must be a number");
        assert_eq!(e["mode"], "must be one of fast, slow");
        assert_eq!(e["targets[1].id"], "is required");
        assert_eq!(e["targets[1].on"], "must be true or false");
        assert_eq!(e.len(), 7);
    }

    #[test]
    fn empty_and_null_configs() {
        assert!(validate_config(&Value::Null, &json!({"x": 1})).is_ok());
        assert_eq!(validate_config(&schema(), &Value::Null).unwrap_err().len(), 2);
        assert_eq!(validate_config(&schema(), &json!([])).unwrap_err()["config"], "must be an object");
        assert!(
            validate_config(&schema(), &json!({"url": "", "token": "x"})).unwrap_err().contains_key("url")
        );
        assert!(
            validate_config(&schema(), &json!({"url": "http://a", "token": "x", "retries": 1.5})).is_err()
        );
    }

    #[test]
    fn defaults_are_filled_recursively_and_unknown_fields_dropped() {
        let v = with_defaults(&schema(), &json!({"url": "u", "old": 1, "targets": [{"id": "a"}]}));
        assert_eq!(
            v,
            json!({"url": "u", "retries": 2, "mode": "fast", "targets": [{"id": "a", "on": true}]})
        );
        assert_eq!(with_defaults(&Value::Null, &json!({"a": 1})), json!({"a": 1}));
        assert_eq!(password_fields(&schema()), ["token"]);
    }

    #[test]
    fn unsupported_schemas_are_rejected() {
        for bad in [
            json!({"type": "string"}),
            json!({"type": "object", "properties": {"a": {"type": "string", "pattern": "x"}}}),
            json!({"type": "object", "properties": {"a": {"type": "null"}}}),
            json!({"type": "object", "properties": {"a": {"type": "array"}}}),
            json!({"type": "object", "properties": {}, "required": ["b"]}),
            json!({"type": "object", "properties": {"a": {"type": "integer", "default": "x"}}}),
            json!({"type": "object", "properties": {"a": {"type": "string", "format": "date"}}}),
            json!({"type": "object", "properties": {"a": 5}}),
            json!([]),
        ] {
            assert!(validate_schema(&bad).is_err(), "{bad}");
        }
    }
}
