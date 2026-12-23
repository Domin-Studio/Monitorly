//! Conditions on HTTP responses and value extraction for multi-step checks.

use monitorly_core::check::{Assertion, AssertionOp as Op, AssertionSource as Source, FailureKind};
use regex::{Regex, RegexBuilder};
use serde_json::Value;

use crate::{
    http::Response,
    net::{Fail, Result, clip},
};

/// Compiles a user-supplied pattern with bounded memory. Matching itself is always linear-time.
pub(crate) fn pattern(p: &str) -> Result<Regex> {
    let invalid = |why: String| Fail::new(FailureKind::Assertion, format!("Invalid pattern: {why}"));
    if p.len() > 1000 {
        return Err(invalid("it must be at most 1000 bytes".into()));
    }
    RegexBuilder::new(p).size_limit(1 << 20).dfa_size_limit(1 << 20).build().map_err(|e| {
        invalid(match e {
            regex::Error::CompiledTooBig(_) => "it is too complex".into(),
            // The last line carries the reason; the others draw a caret under the pattern.
            e => clip(
                e.to_string().lines().last().unwrap_or("syntax error").trim_start_matches("error: "),
                120,
            ),
        })
    })
}

/// Follows `data.items.0.id`, `$.data.items[0].id` or `["key.with.dots"]`.
pub(crate) fn json_path<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    let mut rest = path.trim();
    rest = rest.strip_prefix('$').unwrap_or(rest);
    let mut at = root;
    while !rest.is_empty() {
        let key;
        if let Some(inner) = rest.strip_prefix('[') {
            let quote = inner.chars().next().filter(|c| matches!(c, '"' | '\''));
            (key, rest) = match quote {
                Some(q) => {
                    let (k, tail) = inner[1..].split_once(q)?;
                    (k, tail.strip_prefix(']')?)
                }
                None => inner.split_once(']')?,
            };
        } else {
            rest = rest.strip_prefix('.').unwrap_or(rest);
            let end = rest.find(['.', '[']).unwrap_or(rest.len());
            (key, rest) = rest.split_at(end);
            if key.is_empty() {
                return None;
            }
        }
        at = match at {
            Value::Object(m) => m.get(key)?,
            Value::Array(a) => a.get(key.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(at)
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn number(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|n| n.is_finite())
}

/// The value an assertion or extraction refers to; `None` when the response has no such value.
fn lookup(r: &Response, source: Source, path: &str) -> Result<Option<Value>> {
    Ok(match source {
        Source::Body => Some(r.text().into_owned().into()),
        Source::Json => json_path(r.json()?, path).cloned(),
        Source::Header => r.header(path).map(Value::from),
        Source::Status => Some(r.status.as_u16().into()),
        Source::LatencyMs => Some(crate::net::ms(r.total).into()),
    })
}

fn equals(actual: &Value, expected: &str) -> bool {
    let a = text(actual);
    if a == expected {
        return true;
    }
    match actual {
        Value::Number(_) => number(&a).is_some_and(|n| Some(n) == number(expected)),
        Value::Array(_) | Value::Object(_) => {
            serde_json::from_str::<Value>(expected).is_ok_and(|e| e == *actual)
        }
        _ => false,
    }
}

fn contains(actual: &Value, expected: &str) -> bool {
    match actual {
        Value::Array(items) => items.iter().any(|i| equals(i, expected)),
        Value::Object(m) => m.contains_key(expected),
        v => text(v).contains(expected),
    }
}

/// Checks one assertion. `shown` is the configured value as the user wrote it: it is quoted in messages in
/// place of `a.value`, which may have had extracted variables filled in.
pub(crate) fn check(r: &Response, a: &Assertion, shown: &str) -> Result<()> {
    let subject = match a.source {
        Source::Body => "body".to_owned(),
        Source::Json => format!("JSON value {}", if a.path.is_empty() { "$" } else { &a.path }),
        Source::Header => format!("header {}", a.path),
        Source::Status => "status".to_owned(),
        Source::LatencyMs => "latency".to_owned(),
    };
    let fail = |what: String| Err(Fail::new(FailureKind::Assertion, format!("Expected {subject} {what}")));
    let actual = lookup(r, a.source, &a.path)?;
    let actual = match (a.op, actual) {
        (Op::Exists, Some(_)) | (Op::NotExists, None) => return Ok(()),
        (Op::Exists, None) => return fail("to exist".into()),
        (Op::NotExists, Some(_)) => return fail("not to exist".into()),
        (Op::NotEquals | Op::NotContains, None) => return Ok(()),
        (_, None) => return fail("to exist".into()),
        (_, Some(v)) => v,
    };
    let want = format!("`{}`", clip(shown, 80));
    // Bodies are long and headers may carry cookies, so only small scalar values are echoed.
    let got = match a.source {
        Source::Body | Source::Header => String::new(),
        Source::LatencyMs => format!(", got {:.0} ms", actual.as_f64().unwrap_or_default()),
        _ => format!(", got {}", clip(&actual.to_string(), 80)),
    };
    let (ok, verb) = match a.op {
        Op::Equals => (equals(&actual, &a.value), "to equal"),
        Op::NotEquals => (!equals(&actual, &a.value), "not to equal"),
        Op::Contains => (contains(&actual, &a.value), "to contain"),
        Op::NotContains => (!contains(&actual, &a.value), "not to contain"),
        Op::Matches => (pattern(&a.value)?.is_match(&text(&actual)), "to match"),
        Op::GreaterThan | Op::LessThan => {
            let Some(limit) = number(&a.value) else {
                return Err(Fail::new(
                    FailureKind::Assertion,
                    format!("{want} is not a number to compare with"),
                ));
            };
            let Some(n) = number(&text(&actual)) else { return fail(format!("to be a number{got}")) };
            if a.op == Op::GreaterThan {
                (n > limit, "to be greater than")
            } else {
                (n < limit, "to be less than")
            }
        }
        Op::Exists | Op::NotExists => (true, ""),
    };
    let cut = if a.source == Source::Body && r.truncated { " (only the first 1 MiB was read)" } else { "" };
    if ok { Ok(()) } else { fail(format!("{verb} {want}{got}{cut}")) }
}

/// Reads a value for later steps. Returns `None` when it is missing.
pub(crate) fn extract(r: &Response, source: Source, path: &str) -> Result<Option<String>> {
    if source == Source::Body && !path.is_empty() {
        let body = r.text();
        return Ok(pattern(path)?
            .captures(&body)
            .and_then(|c| c.get(1).or_else(|| c.get(0)))
            .map(|m| m.as_str().to_owned()));
    }
    Ok(lookup(r, source, path)?.filter(|v| !v.is_null()).map(|v| text(&v)))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn response(body: &str) -> Response {
        Response::for_test(200, &[("X-Mode", "blue"), ("x-count", "12")], body, Duration::from_millis(40))
    }

    fn holds(body: &str, source: Source, path: &str, op: Op, value: &str) -> Result<()> {
        check(&response(body), &Assertion { source, path: path.into(), op, value: value.into() }, value)
    }

    const JSON: &str =
        r#"{"data":{"items":[{"id":7},{"id":"b"}],"n":1.0,"nul":null},"a.b":true,"tags":["x","y"]}"#;

    #[test]
    fn json_paths() {
        let v: Value = serde_json::from_str(JSON).unwrap();
        for (path, want) in [
            ("data.items.0.id", Some("7")),
            ("$.data.items[1].id", Some("\"b\"")),
            ("$['a.b']", Some("true")),
            ("[\"a.b\"]", Some("true")),
            ("data.missing", None),
            ("data..n", None),
            ("data.items[9]", None),
            ("data.items[", None),
            ("data.items.x", None),
            ("$['", None),
            ("[é]", None),
        ] {
            assert_eq!(json_path(&v, path).map(ToString::to_string).as_deref(), want, "{path}");
        }
        assert_eq!(json_path(&v, "$"), Some(&v));
    }

    #[test]
    fn every_operator() {
        use Op::*;
        use Source::*;
        for (source, path, op, value, ok) in [
            (Json, "data.items.0.id", Equals, "7", true),
            (Json, "data.n", Equals, "1", true),
            (Json, "data.n", NotEquals, "1", false),
            (Json, "data.items", Equals, r#"[{"id":7}, {"id":"b"}]"#, true),
            (Json, "data.items.1.id", Contains, "b", true),
            (Json, "tags", Contains, "x", true),
            (Json, "tags", NotContains, "z", true),
            (Json, "nope", NotContains, "z", true),
            (Json, "nope", Equals, "z", false),
            (Json, "data.nul", Exists, "", true),
            (Json, "nope", NotExists, "", true),
            (Json, "tags", NotExists, "", false),
            (Json, "data.items.0.id", GreaterThan, "6.5", true),
            (Json, "data.items.0.id", LessThan, "6.5", false),
            (Json, "data.items.1.id", LessThan, "6.5", false),
            (Json, "data.items.0.id", LessThan, "abc", false),
            (Body, "", Contains, "items", true),
            (Body, "", Matches, r#""id":\d"#, true),
            (Body, "", Matches, "^nothing$", false),
            (Header, "x-mode", Equals, "blue", true),
            (Header, "X-Count", GreaterThan, "11", true),
            (Header, "x-none", Exists, "", false),
            (Status, "", LessThan, "300", true),
            (LatencyMs, "", LessThan, "41", true),
            (LatencyMs, "", LessThan, "40", false),
        ] {
            assert_eq!(holds(JSON, source, path, op, value).is_ok(), ok, "{source:?} {path} {op:?} {value}");
        }
    }

    #[test]
    fn messages_are_specific() {
        let msg = |r: Result<()>| r.unwrap_err().message;
        assert_eq!(
            msg(holds(JSON, Source::Json, "data.items.0.id", Op::Equals, "8")),
            "Expected JSON value data.items.0.id to equal `8`, got 7"
        );
        assert_eq!(msg(holds("hi", Source::Body, "", Op::Contains, "bye")), "Expected body to contain `bye`");
        assert_eq!(msg(holds("<html>", Source::Json, "a", Op::Exists, "")), "The response is not valid JSON");
    }

    #[test]
    fn hostile_patterns_are_refused() {
        assert!(pattern("(").is_err());
        assert!(pattern(&"a".repeat(1001)).is_err());
        assert_eq!(pattern(r"(\w{1000}){1000}").unwrap_err().message, "Invalid pattern: it is too complex");
    }

    #[test]
    fn extraction() {
        let r = response("token=abc; id=9");
        assert_eq!(extract(&r, Source::Body, r"token=(\w+)").unwrap().as_deref(), Some("abc"));
        assert_eq!(extract(&r, Source::Body, r"id=\d").unwrap().as_deref(), Some("id=9"));
        assert_eq!(extract(&r, Source::Body, "zzz").unwrap(), None);
        assert_eq!(extract(&r, Source::Header, "x-mode").unwrap().as_deref(), Some("blue"));
        assert_eq!(extract(&response(JSON), Source::Json, "data.nul").unwrap(), None);
    }
}
