//! Creates a monitor, reads its result, opens an incident, and removes both again.
//!
//! Variables: `MONITORLY_URL` and `MONITORLY_TOKEN`. Start it with `cargo run`.

use std::{env, error::Error, thread::sleep, time::Duration};

use serde_json::{json, Value};
use ureq::{http::Request, Agent};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

struct Client {
    agent: Agent,
    base: String,
    token: String,
}

impl Client {
    fn from_env() -> Result<Self> {
        let url = env::var("MONITORLY_URL").map_err(|_| "set MONITORLY_URL")?;
        let token = env::var("MONITORLY_TOKEN").map_err(|_| "set MONITORLY_TOKEN")?;
        let config = Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            // Error answers have a body that explains them.
            .http_status_as_error(false)
            .build();
        Ok(Self { agent: config.into(), base: format!("{}/api/v1", url.trim_end_matches('/')), token })
    }

    fn call(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value> {
        for attempt in 0.. {
            let mut request = Request::builder()
                .method(method)
                .uri(format!("{}{path}", self.base))
                .header("authorization", format!("Bearer {}", self.token));
            if body.is_some() {
                request = request.header("content-type", "application/json");
            }
            let text = body.as_ref().map(Value::to_string).unwrap_or_default();
            let mut response = self.agent.run(request.body(text)?)?;
            let status = response.status().as_u16();
            if status == 429 && attempt < 2 {
                let wait = response.headers().get("retry-after").and_then(|v| v.to_str().ok()?.parse().ok());
                sleep(Duration::from_secs(wait.unwrap_or(1)));
                continue;
            }
            let text = response.body_mut().read_to_string()?;
            if status >= 400 {
                return Err(format!("{method} {path}: {status} {text}").into());
            }
            return Ok(if text.is_empty() { Value::Null } else { serde_json::from_str(&text)? });
        }
        unreachable!()
    }

    /// All entries of a list, page by page.
    fn every(&self, path: &str) -> Result<Vec<Value>> {
        let mut all = vec![];
        let mut query = "?limit=200".to_owned();
        loop {
            let mut page = self.call("GET", &format!("{path}{query}"), None)?;
            all.append(page["data"].as_array_mut().ok_or("not a list")?);
            match page["next_cursor"].as_str() {
                // Cursors contain only characters that are safe in a URL.
                Some(cursor) => query = format!("?limit=200&cursor={cursor}"),
                None => return Ok(all),
            }
        }
    }
}

fn id(v: &Value) -> Result<String> {
    Ok(v["id"].as_str().ok_or("no id in the answer")?.to_owned())
}

fn try_out(api: &Client, org: &str, monitor: &str) -> Result<()> {
    // The first check runs at once.
    let mut state = Value::Null;
    for _ in 0..30 {
        state = api.call("GET", &format!("{org}/monitors/{monitor}"), None)?;
        if !state["last_check_at"].is_null() {
            break;
        }
        sleep(Duration::from_secs(1));
    }
    println!("Status: {}", state["status"].as_str().unwrap_or("?"));

    let uptime = api.call("GET", &format!("{org}/monitors/{monitor}/uptime"), None)?;
    println!("Uptime in the last 24 hours: {} %", uptime["1"]["uptime_pct"]);
    println!("Average response time: {} ms", uptime["1"]["avg_ms"]);

    let incident = json!({
        "title": "API example",
        "message": "Opened by a program.",
        "severity": "minor",
        "monitor_ids": [monitor],
    });
    let incident = id(&api.call("POST", &format!("{org}/incidents"), Some(incident))?)?;
    println!("Opened {incident}");
    let update = json!({ "status": "resolved", "message": "All good." });
    api.call("POST", &format!("{org}/incidents/{incident}/updates"), Some(update))?;
    api.call("DELETE", &format!("{org}/incidents/{incident}"), None)?;
    Ok(())
}

fn main() -> Result<()> {
    let api = Client::from_env()?;
    // A token belongs to one organisation.
    let me = api.call("GET", "/me", None)?;
    let org = format!("/orgs/{}", id(&me["organisations"][0])?);

    let monitor = json!({
        "name": "API example",
        "spec": { "type": "http", "url": "https://example.com" },
        "settings": { "interval_secs": 300 },
    });
    let created = api.call("POST", &format!("{org}/monitors"), Some(monitor))?;
    let monitor = id(&created["monitor"])?;
    println!("Created {monitor}");
    let result = try_out(&api, &org, &monitor);
    api.call("DELETE", &format!("{org}/monitors/{monitor}"), None)?;
    result?;
    println!("Removed the monitor and the incident");
    println!("{} other monitors", api.every(&format!("{org}/monitors"))?.len());
    Ok(())
}
