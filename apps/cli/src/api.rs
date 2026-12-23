//! Thin REST client. Responses stay JSON values, so a newer server never breaks an older CLI.

use std::{fmt, time::Duration};

use anyhow::{Context, Result};
use reqwest::{Client, Method, StatusCode, header::HeaderValue};
use serde_json::{Value, json};
use tokio::sync::OnceCell;
use url::Url;

pub mod exit {
    pub const FAILED: u8 = 1;
    pub const AUTH: u8 = 3;
    pub const NOT_FOUND: u8 = 4;
    pub const INVALID: u8 = 5;
    pub const UNAVAILABLE: u8 = 6;
    /// The command worked, but what it looked at is down.
    pub const UNHEALTHY: u8 = 10;
}

/// An error with its own exit code and, for API errors, the original envelope.
#[derive(Debug)]
pub struct Failure {
    pub exit: u8,
    pub message: String,
    pub envelope: Option<Value>,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for Failure {}

pub fn failure(exit: u8, message: impl Into<String>) -> anyhow::Error {
    Failure { exit, message: message.into(), envelope: None }.into()
}

pub fn http_client() -> Result<Client> {
    monitorly_security::install_crypto_provider();
    Client::builder()
        // A redirect would turn a POST into a GET and could carry the token elsewhere.
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(60))
        .user_agent(concat!("monitorly-cli/", env!("CARGO_PKG_VERSION")))
        .build()
        .context("could not set up the HTTP client")
}

/// Appends path segments with proper escaping.
pub fn endpoint(server: &Url, segments: &[&str]) -> Url {
    let mut u = server.clone();
    if let Ok(mut p) = u.path_segments_mut() {
        p.pop_if_empty().extend(["api", "v1"]).extend(segments);
    }
    u
}

pub struct Api {
    client: Client,
    pub server: Url,
    auth: HeaderValue,
    /// Requested organisation: id, slug or name.
    wanted: Option<String>,
    org: OnceCell<String>,
}

impl Api {
    /// `known_org` is an id that needs no lookup.
    pub fn new(server: Url, token: &str, wanted: Option<String>, known_org: Option<String>) -> Result<Self> {
        let mut auth = HeaderValue::from_str(&format!("Bearer {token}"))
            .map_err(|_| failure(exit::AUTH, "the token contains characters that are not allowed"))?;
        auth.set_sensitive(true);
        let org = if wanted.is_none() { known_org } else { None };
        Ok(Self { client: http_client()?, server, auth, wanted, org: OnceCell::new_with(org) })
    }

    pub async fn call(
        &self,
        method: Method,
        segments: &[&str],
        query: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<Value> {
        let mut url = endpoint(&self.server, segments);
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        let mut attempt = 0;
        loop {
            attempt += 1;
            let mut req =
                self.client.request(method.clone(), url.clone()).header("authorization", self.auth.clone());
            if let Some(b) = body {
                req = req.json(b);
            }
            let res = req.send().await.map_err(|e| unreachable(&self.server, &e))?;
            let status = res.status();
            // The server did not act on the request, so repeating it is safe for every method.
            if status == StatusCode::TOO_MANY_REQUESTS && attempt < 4 {
                let wait = res
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
                    .unwrap_or(1);
                if wait <= 60 {
                    tokio::time::sleep(Duration::from_secs(wait)).await;
                    continue;
                }
            }
            let location = res.headers().get("location").and_then(|v| v.to_str().ok()).map(str::to_owned);
            let bytes = res.bytes().await.map_err(|e| unreachable(&self.server, &e))?;
            if status.is_success() {
                if bytes.is_empty() {
                    return Ok(Value::Null);
                }
                return serde_json::from_slice(&bytes).map_err(|_| not_monitorly(&self.server, status));
            }
            if status.is_redirection() {
                let to = location.map_or_else(String::new, |l| format!(" to {l}"));
                return Err(failure(
                    exit::UNAVAILABLE,
                    format!("{} redirects{to}; use the final address as the server", self.server),
                ));
            }
            return Err(api_error(&self.server, status, &bytes));
        }
    }

    pub async fn org(&self) -> Result<&str> {
        let id = self
            .org
            .get_or_try_init(|| async {
                let me = self.call(Method::GET, &["me"], &[], None).await?;
                pick_org(&me, self.wanted.as_deref())
            })
            .await?;
        Ok(id)
    }

    async fn scoped(&self, m: Method, path: &[&str], q: &[(&str, &str)], b: Option<&Value>) -> Result<Value> {
        let org = self.org().await?;
        let segments: Vec<&str> = ["orgs", org].into_iter().chain(path.iter().copied()).collect();
        self.call(m, &segments, q, b).await
    }

    pub async fn get(&self, path: &[&str]) -> Result<Value> {
        self.scoped(Method::GET, path, &[], None).await
    }
    pub async fn post(&self, path: &[&str], body: &Value) -> Result<Value> {
        self.scoped(Method::POST, path, &[], Some(body)).await
    }
    pub async fn patch(&self, path: &[&str], body: &Value) -> Result<Value> {
        self.scoped(Method::PATCH, path, &[], Some(body)).await
    }
    pub async fn delete(&self, path: &[&str]) -> Result<Value> {
        self.scoped(Method::DELETE, path, &[], None).await
    }

    /// Every page of a list.
    pub async fn list(&self, path: &[&str], filters: &[(&str, &str)]) -> Result<Vec<Value>> {
        let mut out = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let mut q = filters.to_vec();
            q.push(("limit", "200"));
            if let Some(c) = &cursor {
                q.push(("cursor", c));
            }
            let mut page = self.scoped(Method::GET, path, &q, None).await?;
            let Value::Array(items) = page["data"].take() else {
                return Err(not_monitorly(&self.server, StatusCode::OK));
            };
            out.extend(items);
            match page["next_cursor"].as_str() {
                // A cursor that does not advance would loop forever.
                Some(c) if cursor.as_deref() != Some(c) => cursor = Some(c.to_owned()),
                _ => return Ok(out),
            }
        }
    }

    /// Finds a monitor by id or exact name.
    pub async fn monitor_id(&self, name: &str) -> Result<String> {
        if name.starts_with("mon_") {
            return Ok(name.to_owned());
        }
        let all = self.list(&["monitors"], &[]).await?;
        let hits: Vec<&str> =
            all.iter().filter(|m| m["name"] == name).filter_map(|m| m["id"].as_str()).collect();
        match hits[..] {
            [id] => Ok(id.to_owned()),
            [] => Err(failure(
                exit::NOT_FOUND,
                format!("no monitor is named `{name}`; see `monitorly monitors list`"),
            )),
            _ => Err(failure(
                exit::INVALID,
                format!("several monitors are named `{name}`; use an id instead: {}", hits.join(", ")),
            )),
        }
    }
}

pub fn pick_org(me: &Value, wanted: Option<&str>) -> Result<String> {
    let orgs = me["organisations"].as_array().map(Vec::as_slice).unwrap_or_default();
    let names = || orgs.iter().map(|o| crate::output::field(o, "slug")).collect::<Vec<_>>().join(", ");
    let hits: Vec<&Value> = match wanted {
        Some(w) => orgs.iter().filter(|o| o["id"] == w || o["slug"] == w || o["name"] == w).collect(),
        None => orgs.iter().collect(),
    };
    match (hits[..].first().and_then(|o| o["id"].as_str()), hits.len(), wanted) {
        (Some(id), 1, _) => Ok(id.to_owned()),
        (_, 0, Some(w)) => Err(failure(
            exit::NOT_FOUND,
            format!("this token has no access to `{w}`; it can use: {}", names()),
        )),
        (_, 0, None) => Err(failure(exit::AUTH, "this token does not belong to any organisation")),
        _ => Err(failure(2, format!("choose an organisation with --org or MONITORLY_ORG: {}", names()))),
    }
}

/// The innermost cause is the useful one: `connection refused` rather than `error sending request`.
pub fn unreachable(server: &Url, e: &reqwest::Error) -> anyhow::Error {
    let mut cause: &dyn std::error::Error = e;
    while let Some(c) = cause.source() {
        cause = c;
    }
    let why = if e.is_timeout() { "it did not answer in time".into() } else { cause.to_string() };
    failure(exit::UNAVAILABLE, format!("could not reach {server}: {why}"))
}

fn not_monitorly(server: &Url, status: StatusCode) -> anyhow::Error {
    failure(
        exit::UNAVAILABLE,
        format!("{server} did not answer like a Monitorly server (HTTP {status}); check the address"),
    )
}

pub fn api_error(server: &Url, status: StatusCode, body: &[u8]) -> anyhow::Error {
    let v: Value = serde_json::from_slice(body).unwrap_or_default();
    let Some(message) = v["error"]["message"].as_str() else { return not_monitorly(server, status) };
    let mut text = crate::output::clean(message);
    if let Some(fields) = v["error"]["fields"].as_object() {
        for (k, m) in fields {
            text.push_str(&format!(
                "\n  {}: {}",
                crate::output::clean(k),
                crate::output::clean(m.as_str().unwrap_or("is not valid"))
            ));
        }
    }
    let exit = match status.as_u16() {
        401 => {
            text.push_str("\nThe token is missing, wrong, expired or revoked. Run `monitorly login`.");
            exit::AUTH
        }
        403 => {
            text.push_str("\nThe token may lack the scope for this; scopes are set when a token is created.");
            exit::AUTH
        }
        404 => exit::NOT_FOUND,
        400 | 409 | 422 => exit::INVALID,
        429 | 502..=504 => exit::UNAVAILABLE,
        _ => exit::FAILED,
    };
    Failure { exit, message: text, envelope: Some(json!({ "error": v["error"] })) }.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_escape_segments() {
        let u = Url::parse("https://x.com/base").unwrap();
        assert_eq!(
            endpoint(&u, &["orgs", "a/../b?"]).as_str(),
            "https://x.com/base/api/v1/orgs/a%2F..%2Fb%3F"
        );
    }

    #[test]
    fn organisation_choice() {
        let me = json!({"organisations": [{"id":"org_1","slug":"acme","name":"Acme"},{"id":"org_2","slug":"b","name":"B"}]});
        assert_eq!(pick_org(&me, Some("Acme")).unwrap(), "org_1");
        assert_eq!(pick_org(&me, Some("org_2")).unwrap(), "org_2");
        assert!(pick_org(&me, None).unwrap_err().to_string().contains("acme, b"));
        assert!(pick_org(&me, Some("x")).is_err() && pick_org(&json!({}), None).is_err());
        assert_eq!(pick_org(&json!({"organisations": [{"id":"org_1"}]}), None).unwrap(), "org_1");
    }

    #[test]
    fn error_envelopes_become_messages_and_exit_codes() {
        let s = Url::parse("https://x.com").unwrap();
        let body = br#"{"error":{"code":"validation_failed","message":"check the fields","fields":{"url":"is bad"}}}"#;
        let e = api_error(&s, StatusCode::UNPROCESSABLE_ENTITY, body);
        let f = e.downcast_ref::<Failure>().unwrap();
        assert_eq!((f.exit, f.message.as_str()), (exit::INVALID, "check the fields\n  url: is bad"));
        let e = api_error(&s, StatusCode::BAD_GATEWAY, b"<html>");
        assert!(e.to_string().contains("HTTP 502"));
    }
}
