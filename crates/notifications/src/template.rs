//! `{{event.title}}` placeholders. A path names a value in the context, e.g. `event.monitor.name`
//! or `event.data.latency_ms`; the leading `event.` may be left out. Unknown paths become empty.

use serde_json::Value;

/// How inserted values are escaped for their surroundings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Escape {
    /// Text as it is.
    None,
    /// Inside a JSON string the value is escaped; elsewhere it is written as a JSON value, so both
    /// `"{{event.title}}"` and `{{event.title}}` give valid JSON.
    Json,
    /// Percent-encoded for use in a URL.
    Url,
}

pub fn lookup<'a>(context: &'a Value, path: &str) -> Option<&'a Value> {
    let walk = |root: &'a Value| {
        path.split('.').try_fold(root, |v, key| match v {
            Value::Array(a) => a.get(key.parse::<usize>().ok()?),
            _ => v.get(key),
        })
    };
    walk(context).or_else(|| context.get("event").and_then(walk))
}

/// Inserted values are not scanned for placeholders again.
pub fn render(template: &str, context: &Value, escape: Escape) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    let mut in_string = false;
    while let Some(start) = rest.find("{{") {
        let Some(len) = rest[start + 2..].find("}}") else { break };
        let before = &rest[..start];
        in_string = json_string_state(before, in_string);
        out.push_str(before);
        let value = lookup(context, rest[start + 2..start + 2 + len].trim());
        match escape {
            Escape::None => out.push_str(&plain(value)),
            Escape::Url => out.push_str(&percent_encode(&plain(value))),
            Escape::Json if in_string => {
                let quoted = Value::String(plain(value)).to_string();
                out.push_str(&quoted[1..quoted.len() - 1]);
            }
            Escape::Json => out.push_str(&value.unwrap_or(&Value::Null).to_string()),
        }
        rest = &rest[start + 2 + len + 2..];
    }
    out.push_str(rest);
    out
}

/// Whether the JSON text is inside a string after `s`.
fn json_string_state(s: &str, mut inside: bool) -> bool {
    let mut escaped = false;
    for c in s.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' if inside => escaped = true,
            '"' => inside = !inside,
            _ => {}
        }
    }
    inside
}

fn plain(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(v) => v.to_string(),
    }
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn placeholders() {
        let c = json!({ "event": { "title": "A \"b\"\n{{x}}", "data": { "ms": 5, "list": ["p"] }, "url": null }, "reminder": true });
        let r = |t: &str, e| render(t, &c, e);
        assert_eq!(r("{{ event.data.ms }}/{{data.list.0}}/{{nope}}/{{reminder}}", Escape::None), "5/p//true");
        assert_eq!(r("{{title}}", Escape::None), "A \"b\"\n{{x}}");
        assert_eq!(r("?q={{title}}", Escape::Url), "?q=A%20%22b%22%0A%7B%7Bx%7D%7D");
        assert_eq!(r("{{unclosed", Escape::None), "{{unclosed");
        let body = r(
            r#"{"a":"x\" {{event.title}}","b":{{event.title}},"c":{{event.data}},"d":"{{event.data.list}}","e":{{missing}}}"#,
            Escape::Json,
        );
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["a"], "x\" A \"b\"\n{{x}}");
        assert_eq!(v["b"], "A \"b\"\n{{x}}");
        assert_eq!((&v["c"]["ms"], &v["d"], &v["e"]), (&json!(5), &json!("[\"p\"]"), &Value::Null));
    }
}
