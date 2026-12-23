//! Sends alerts over HTTP and turns every outcome into a clear, secret-free result.

use std::time::Duration;

use monitorly_security::{NetPolicy, Redactor, net::NetError};
use reqwest::{Method, StatusCode, header};
use serde_json::Value;

use crate::{
    Mailer, Message, SendError, email_templates,
    kinds::{Settings, sensitive_fields},
    mail::Failure,
    platforms::{self, Endpoints, Request},
    text::{one_line, truncate},
};

const TIMEOUT: Duration = Duration::from_secs(15);
/// Longer pauses are not worth waiting for; the server decides again after this time.
const MAX_PAUSE: Duration = Duration::from_secs(3_600);
const MAX_REPLY: usize = 16 * 1024;

pub struct Notifier {
    policy: NetPolicy,
    client: Result<reqwest::Client, String>,
    ends: Endpoints,
}

impl Notifier {
    pub fn new(policy: NetPolicy) -> Self {
        Self::with(policy, Endpoints::default(), TIMEOUT)
    }

    pub(crate) fn with(policy: NetPolicy, ends: Endpoints, timeout: Duration) -> Self {
        // Redirects are not followed: they would carry the alert and its credentials elsewhere.
        let client = policy.http_client(0).timeout(timeout).build().map_err(|e| e.to_string());
        Self { policy, client, ends }
    }

    /// Delivers one alert. Settings must be decrypted; `mailer` is needed for `email` channels.
    pub async fn send(
        &self,
        kind: &str,
        config: &Value,
        msg: &Message,
        mailer: Option<&Mailer>,
    ) -> Result<(), SendError> {
        let settings = Settings(config);
        if kind == "email" {
            let mailer = mailer.ok_or_else(|| SendError::permanent("Email is not set up on this server"))?;
            return email(mailer, &settings.list("to"), msg).await;
        }
        let redactor = redactor(kind, settings);
        let clean = |mut e: SendError| {
            e.message = redactor.text(&e.message);
            e
        };
        let requests =
            platforms::build(kind, settings, msg, &self.ends).map_err(|e| clean(SendError::permanent(e)))?;
        // Services of the user's own choosing may answer with anything, so their replies are not shown.
        let show_reply = !matches!(kind, "webhook" | "http");
        for r in requests {
            self.deliver(r, show_reply).await.map_err(clean)?;
        }
        Ok(())
    }

    async fn deliver(&self, r: Request, show_reply: bool) -> Result<(), SendError> {
        let client = self.client.as_ref().map_err(|e| SendError::temporary(e.clone()))?;
        let url = url::Url::parse(&r.url)
            .map_err(|_| SendError::permanent("The address of this channel is invalid"))?;
        self.policy.check_url(&url).map_err(|e| refused(&e))?;
        let method = Method::from_bytes(r.method.as_bytes())
            .map_err(|_| SendError::permanent("The request method is invalid"))?;
        let mut headers = header::HeaderMap::new();
        for (name, value) in r.headers {
            let name = header::HeaderName::from_bytes(name.as_bytes());
            let value = header::HeaderValue::from_str(&value);
            let (Ok(name), Ok(mut value)) = (name, value) else {
                return Err(SendError::permanent(
                    "A header of this channel contains characters that are not allowed",
                ));
            };
            value.set_sensitive(true);
            headers.append(name, value);
        }
        let response =
            client.request(method, url).headers(headers).body(r.body).send().await.map_err(network_error)?;
        let status = response.status();
        if status.is_success() {
            return Ok(());
        }
        let pause = header_pause(response.headers());
        let reply = read(response).await;
        Err(rejected(status, pause, &reply, show_reply))
    }
}

/// Everything secret about a channel, so it can be removed from error messages.
fn redactor(kind: &str, c: Settings<'_>) -> Redactor {
    let mut r = Redactor::default();
    for f in sensitive_fields(kind) {
        if f == "headers" {
            c.headers().unwrap_or_default().iter().for_each(|(_, v)| r.add(v));
        } else if let Some(v) = c.text(f) {
            r.add(&v);
            // The path of a webhook address is its secret.
            if let Ok(u) = url::Url::parse(&v) {
                r.add(u.path());
                r.add(u.as_str());
            }
        }
    }
    for f in ["url", "server_url"] {
        if let Some(v) = c.text(f) {
            r.add(&v);
        }
    }
    r
}

async fn read(mut response: reqwest::Response) -> Vec<u8> {
    let mut out = vec![];
    while let Ok(Some(chunk)) = response.chunk().await {
        out.extend_from_slice(&chunk);
        if out.len() >= MAX_REPLY {
            out.truncate(MAX_REPLY);
            break;
        }
    }
    out
}

fn network_error(e: reqwest::Error) -> SendError {
    if e.is_timeout() {
        return SendError::temporary("The service did not answer in time");
    }
    if e.is_builder() {
        return SendError::permanent("The request of this channel is invalid");
    }
    let e = e.without_url();
    let mut cause: &dyn std::error::Error = &e;
    loop {
        if let Some(n) = cause.downcast_ref::<NetError>() {
            return refused(n);
        }
        match cause.source() {
            Some(next) => cause = next,
            None => return SendError::temporary(format!("The service could not be reached: {cause}")),
        }
    }
}

fn refused(e: &NetError) -> SendError {
    match e {
        NetError::Resolve { .. } => SendError::temporary("The name of the service could not be resolved"),
        NetError::Blocked(ip) | NetError::Metadata(ip) => SendError::permanent(format!(
            "{ip} is a restricted address; this server does not send alerts to it"
        )),
        NetError::Url(_) => SendError::permanent("The address of this channel is invalid"),
    }
}

/// `Retry-After` in seconds or as a date.
fn header_pause(h: &header::HeaderMap) -> Option<Duration> {
    let v = h.get(header::RETRY_AFTER)?.to_str().ok()?.trim();
    if let Ok(s) = v.parse::<f64>() {
        return seconds(s);
    }
    let at = chrono::DateTime::parse_from_rfc2822(v).ok()?.timestamp_millis();
    seconds((at - monitorly_core::now_ms()).max(0) as f64 / 1000.0)
}

fn seconds(s: f64) -> Option<Duration> {
    Duration::try_from_secs_f64(s).ok()
}

fn rejected(status: StatusCode, pause: Option<Duration>, reply: &[u8], show_reply: bool) -> SendError {
    let json: Value = serde_json::from_slice(reply).unwrap_or(Value::Null);
    // Discord sends `retry_after` and Telegram `parameters.retry_after`, both in seconds. They are
    // more exact than the header.
    let body_pause = json.get("retry_after").or_else(|| json.pointer("/parameters/retry_after"));
    let pause = body_pause.and_then(Value::as_f64).and_then(seconds).or(pause).map(|p| p.min(MAX_PAUSE));
    let code = status.as_u16();
    if status == StatusCode::TOO_MANY_REQUESTS {
        return SendError {
            message: "The service is limiting how often it accepts messages (HTTP 429)".into(),
            retryable: true,
            retry_after: pause,
        };
    }
    if status.is_redirection() {
        return SendError::permanent(format!(
            "The service answered with a redirect (HTTP {code}); enter the final address instead"
        ));
    }
    let retryable = status.is_server_error() || matches!(code, 408 | 425);
    let mut message = format!("The service refused the message (HTTP {code})");
    if status.is_server_error() {
        message = format!("The service has a problem (HTTP {code})");
    }
    if show_reply && let Some(reason) = reason(&json, reply) {
        message.push_str(&format!(": {reason}"));
    }
    if let Some(id) = json.pointer("/parameters/migrate_to_chat_id") {
        message.push_str(&format!(". The group has the new chat ID {id}"));
    }
    SendError { message, retryable, retry_after: pause.filter(|_| retryable) }
}

/// The explanation in an error reply, in the places the supported platforms put it.
fn reason(json: &Value, raw: &[u8]) -> Option<String> {
    let text = ["description", "errorDescription", "message", "error"]
        .iter()
        .find_map(|k| json.get(k)?.as_str().map(str::to_owned))
        .or_else(|| Some(json.pointer("/error/message")?.as_str()?.to_owned()))
        .or_else(|| {
            let list = json.get("errors")?.as_array()?;
            Some(list.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
        })
        // Slack answers with a bare word such as `invalid_payload`.
        .or_else(|| {
            let s = std::str::from_utf8(raw).ok()?.trim();
            (json.is_null() && s.len() <= 100 && !s.contains('<')).then(|| s.to_owned())
        })?;
    let text = truncate(&one_line(&text), 200);
    (!text.is_empty()).then_some(text)
}

/// Every recipient gets a message of their own, so one bad address does not block the others. When a
/// temporary failure is retried the others receive the alert twice, which beats losing it.
async fn email(mailer: &Mailer, to: &[String], msg: &Message) -> Result<(), SendError> {
    if to.is_empty() {
        return Err(SendError::permanent("The channel has no recipients"));
    }
    let (subject, text, html) = email_templates::alert(msg);
    let mut failed: Vec<(&str, SendError)> = vec![];
    for address in to {
        match mailer.deliver(address, &subject, &text, &html, &[]).await {
            Ok(()) => {}
            Err(Failure::Refused(e)) => failed.push((address, e)),
            // The other recipients would only run into the same timeout.
            Err(Failure::Unreachable(e)) if failed.is_empty() && address == &to[0] => return Err(e),
            Err(Failure::Unreachable(e)) => {
                failed.push((address, e));
                break;
            }
        }
    }
    if failed.is_empty() {
        return Ok(());
    }
    Err(SendError {
        retryable: failed.iter().any(|(_, e)| e.retryable),
        retry_after: None,
        message: failed.iter().map(|(a, e)| format!("{a}: {e}")).collect::<Vec<_>>().join("; "),
    })
}
