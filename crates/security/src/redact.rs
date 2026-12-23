//! Removes known secret values from text that will be logged, stored or shown.

use monitorly_core::{MASK, check::CheckOutcome};
use serde_json::Value;

#[derive(Default, Clone)]
pub struct Redactor {
    values: Vec<String>,
}

impl Redactor {
    /// Registers a secret together with its URL-encoded and base64 forms.
    pub fn add(&mut self, secret: &str) {
        use base64::Engine;
        // Very short values would mangle unrelated text without protecting anything.
        if secret.len() < 4 {
            return;
        }
        let encoded: String = url::form_urlencoded::byte_serialize(secret.as_bytes()).collect();
        let b64 = base64::engine::general_purpose::STANDARD.encode(secret);
        for v in [secret.to_owned(), encoded, b64] {
            if !self.values.contains(&v) {
                self.values.push(v);
            }
        }
        self.values.sort_by_key(|v| std::cmp::Reverse(v.len()));
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub fn text(&self, s: &str) -> String {
        self.values.iter().fold(s.to_owned(), |acc, v| {
            if acc.contains(v.as_str()) { acc.replace(v.as_str(), MASK) } else { acc }
        })
    }

    pub fn value(&self, v: &mut Value) {
        match v {
            Value::String(s) => *s = self.text(s),
            Value::Array(a) => a.iter_mut().for_each(|v| self.value(v)),
            Value::Object(o) => o.values_mut().for_each(|v| self.value(v)),
            _ => {}
        }
    }

    pub fn outcome(&self, mut o: CheckOutcome) -> CheckOutcome {
        if !self.is_empty() {
            o.message = self.text(&o.message);
            o.details.values_mut().for_each(|v| self.value(v));
        }
        o
    }
}

impl std::fmt::Debug for Redactor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Redactor({} values)", self.values.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_plain_and_encoded_forms() {
        let mut r = Redactor::default();
        r.add("p@ss word");
        let s = r.text("a p@ss word b p%40ss+word c cEBzcyB3b3Jk");
        assert!(!s.contains("ss"), "{s}");
        let o =
            r.outcome(CheckOutcome::up(1.0, "echo p@ss word").with("x", serde_json::json!(["p@ss word"])));
        assert!(!serde_json::to_string(&o).unwrap().contains("p@ss"));
    }
}
