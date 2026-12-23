//! Reads one JSON request per line and answers with one JSON line, using the production renderer.

use std::io::{BufRead, Write, stdin, stdout};

use monitorly_status_pages::{RenderOptions, data::PageData, normalise, render, validate};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Request {
    /// Validates for storage instead of rendering.
    #[serde(default)]
    store: bool,
    #[serde(default)]
    public: bool,
    layout: Value,
    #[serde(default)]
    data: PageData,
}

fn answer(line: &str) -> Result<Value, String> {
    let request: Request = serde_json::from_str(line).map_err(|e| e.to_string())?;
    let layout = normalise(request.layout).map_err(|e| format!("{e:?}"))?;
    if request.store {
        validate(&layout).map_err(|e| format!("{e:?}"))?;
        return Ok(json!({ "layout": layout }));
    }
    let options = RenderOptions {
        base_path: "/status/acme",
        editor: !request.public,
        nonce: "",
        notice: None,
        subscriptions_enabled: true,
        canonical_url: None,
        indexable: false,
    };
    Ok(json!({ "html": render(&layout, &request.data, &options) }))
}

fn main() {
    let mut out = stdout().lock();
    for line in stdin().lock().lines().map_while(Result::ok) {
        let reply = answer(&line).unwrap_or_else(|error| json!({ "error": error }));
        if writeln!(out, "{reply}").and_then(|()| out.flush()).is_err() {
            return;
        }
    }
}
