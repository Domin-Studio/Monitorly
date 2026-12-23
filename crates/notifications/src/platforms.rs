//! Builds the request each platform expects, within its size limits.

use monitorly_core::{
    event::{Event, Severity},
    now_ms,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    Message,
    kinds::{METHODS, Settings},
    template::{self, Escape},
    text::{
        Tone, defuse_mentions, escape_html, escape_markdown, facts, grouped, headline, label, link, one_line,
        time, truncate, truncate_bytes,
    },
};

/// Base addresses of services with a fixed location. Tests point them at local servers.
#[derive(Clone)]
pub(crate) struct Endpoints {
    pub telegram: String,
    pub pushover: String,
    pub pagerduty_us: String,
    pub pagerduty_eu: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            telegram: "https://api.telegram.org".into(),
            pushover: "https://api.pushover.net".into(),
            pagerduty_us: "https://events.pagerduty.com".into(),
            pagerduty_eu: "https://events.eu.pagerduty.com".into(),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Request {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    fn json(url: String, body: &Value) -> Self {
        Self {
            method: "POST".into(),
            url,
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: body.to_string().into_bytes(),
        }
    }

    fn header(mut self, name: &str, value: String) -> Self {
        self.headers.push((name.into(), value));
        self
    }
}

type Built = Result<Vec<Request>, String>;

/// The requests for one alert, to be sent in order.
pub(crate) fn build(kind: &str, c: Settings<'_>, m: &Message, ends: &Endpoints) -> Built {
    let need = |name: &str| c.text(name).ok_or_else(|| format!("The channel setting {name} is missing"));
    let one = |r: Request| Ok(vec![r]);
    match kind {
        "discord" => {
            let mut url = url::Url::parse(&need("webhook_url")?).map_err(|_| "The webhook URL is invalid")?;
            // Without `wait` Discord accepts messages it then fails to post.
            url.query_pairs_mut().append_pair("wait", "true");
            if let Some(t) = c.text("thread_id") {
                url.query_pairs_mut().append_pair("thread_id", &t);
            }
            one(Request::json(url.into(), &discord(c, m)))
        }
        "slack" => one(Request::json(need("webhook_url")?, &slack(c, m))),
        "teams" => one(Request::json(need("webhook_url")?, &teams(m))),
        "mattermost" => one(Request::json(need("webhook_url")?, &mattermost(c, m))),
        "telegram" => {
            let url = format!("{}/bot{}/sendMessage", ends.telegram, need("bot_token")?);
            one(Request::json(url, &telegram(&need("chat_id")?, c, m)))
        }
        "ntfy" => {
            let server = c.text("server_url").unwrap_or_else(|| "https://ntfy.sh".into());
            let r = Request::json(server, &ntfy(&need("topic")?, m));
            one(match c.text("token") {
                Some(t) => r.header("Authorization", format!("Bearer {t}")),
                None => r,
            })
        }
        "gotify" => {
            let url = format!("{}/message", need("server_url")?.trim_end_matches('/'));
            one(Request::json(url, &gotify(m)).header("X-Gotify-Key", need("token")?))
        }
        "pushover" => {
            let body = pushover(&need("token")?, &need("user_key")?, c, m);
            one(Request::json(format!("{}/1/messages.json", ends.pushover), &body))
        }
        "pagerduty" => {
            let key = need("routing_key")?;
            let base = if c.text("region").as_deref() == Some("eu") {
                &ends.pagerduty_eu
            } else {
                &ends.pagerduty_us
            };
            let url = format!("{base}/v2/enqueue");
            Ok(pagerduty(&key, m).iter().map(|b| Request::json(url.clone(), b)).collect())
        }
        "webhook" => one(webhook(need("url")?, c, m)),
        "http" => custom_http(c, m).map(|r| vec![r]).map_err(|(_, message)| message),
        _ => Err(format!("The channel type {} does not exist", truncate(kind, 40))),
    }
}

/// The message, the grouped events and the instance name as plain paragraphs.
fn details(m: &Message, max: usize) -> String {
    let mut parts = vec![];
    if !m.event.message.trim().is_empty() {
        parts.push(truncate(m.event.message.trim(), max));
    }
    let more = grouped(m);
    if !more.is_empty() {
        parts.push(format!(
            "Also in this alert:\n{}",
            more.iter().map(|g| format!("- {g}")).collect::<Vec<_>>().join("\n")
        ));
    }
    parts.join("\n\n")
}

/// Truncates escaped text without leaving half an escape sequence at the end.
fn escaped(s: &str, max: usize) -> String {
    let full = escape_markdown(&defuse_mentions(s));
    let cut = truncate(&full, max);
    if cut == full {
        return cut;
    }
    let body = cut.trim_end_matches('…');
    let slashes = body.len() - body.trim_end_matches('\\').len();
    format!("{}…", if slashes % 2 == 1 { &body[..body.len() - 1] } else { body })
}

fn recovered(m: &Message) -> bool {
    m.event.kind.is_recovery() && m.grouped.iter().all(|e| e.kind.is_recovery())
}

/// Returns the text of a mention and the matching `allowed_mentions`.
pub(crate) fn discord_mention(setting: &str) -> Option<(String, Value)> {
    let id = |s: &str| (15..=20).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
    match setting.trim() {
        s @ ("@here" | "@everyone") => Some((s.to_owned(), json!({ "parse": ["everyone"] }))),
        s if id(s) => Some((format!("<@&{s}>"), json!({ "parse": [], "roles": [s] }))),
        s => s
            .strip_prefix("user:")
            .filter(|u| id(u))
            .map(|u| (format!("<@{u}>"), json!({ "parse": [], "users": [u] }))),
    }
}

fn discord(c: Settings<'_>, m: &Message) -> Value {
    // Together all texts of an embed may have 6000 characters.
    let fields: Vec<Value> = facts(m)
        .iter()
        .map(|(n, v)| json!({ "name": n, "value": escaped(v, 300), "inline": *n != "Target" }))
        .collect();
    let mut embed = json!({
        "title": escaped(&headline(m), 256),
        "description": escaped(&details(m, 2_000), 3_500),
        "color": Tone::of(&m.event).colour(),
        "fields": fields,
        "footer": { "text": truncate(&one_line(&m.instance_name), 100) },
    });
    if let Some(u) = link(m.event.url.as_deref()) {
        embed["url"] = json!(u);
    }
    let mut body = json!({ "embeds": [embed], "allowed_mentions": { "parse": [] } });
    if let Some((text, allowed)) =
        c.text("mention").and_then(|s| discord_mention(&s)).filter(|_| !recovered(m))
    {
        body["content"] = json!(text);
        body["allowed_mentions"] = allowed;
    }
    if let Some(name) = c.text("username") {
        body["username"] = json!(truncate(&name, 80));
    }
    body
}

pub(crate) fn slack_mention(setting: &str) -> Option<String> {
    let s = setting.trim().trim_start_matches(['@', '!']);
    let id = s.len() >= 8 && s.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    match s.as_bytes().first()? {
        _ if matches!(s, "here" | "channel" | "everyone") => Some(format!("<!{s}>")),
        b'U' | b'W' if id => Some(format!("<@{s}>")),
        b'S' if id => Some(format!("<!subteam^{s}>")),
        _ => None,
    }
}

fn slack(c: Settings<'_>, m: &Message) -> Value {
    // User-controlled text only appears in `plain_text` objects, where Slack parses nothing, and
    // escaped in the headline.
    let plain = |s: &str, max: usize| json!({ "type": "plain_text", "text": truncate(&defuse_mentions(s), max), "emoji": false });
    let escape = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let title = escape(&truncate(&defuse_mentions(&headline(m)), 300)).replace('*', "∗");
    let mention = c.text("mention").and_then(|s| slack_mention(&s)).filter(|_| !recovered(m));
    let text = match mention {
        Some(who) => format!("{who} *{title}*"),
        None => format!("*{title}*"),
    };
    let mut blocks = vec![];
    let details = details(m, 2_000);
    if !details.is_empty() {
        blocks.push(json!({ "type": "section", "text": plain(&details, 2_900) }));
    }
    let fields: Vec<Value> = facts(m)
        .iter()
        .flat_map(|(n, v)| [json!({ "type": "mrkdwn", "text": format!("*{n}*") }), plain(v, 500)])
        .collect();
    blocks.push(json!({ "type": "section", "fields": fields }));
    let mut context = vec![plain(&one_line(&m.instance_name), 200)];
    if let Some(u) = link(m.event.url.as_deref()) {
        let u = escape(&u).replace('|', "%7C");
        context.insert(0, json!({ "type": "mrkdwn", "text": format!("<{u}|Open details>") }));
    }
    blocks.push(json!({ "type": "context", "elements": context }));
    json!({
        "text": text,
        "attachments": [{ "color": Tone::of(&m.event).css(), "blocks": blocks }],
        "unfurl_links": false,
        "unfurl_media": false,
    })
}

/// An Adaptive Card as accepted by the "When a Teams webhook request is received" workflow trigger.
fn teams(m: &Message) -> Value {
    // Text blocks interpret Markdown; text runs show their text literally.
    let run = |s: String, bold: bool| json!({ "type": "TextRun", "text": s, "weight": if bold { "Bolder" } else { "Default" } });
    let style = match Tone::of(&m.event) {
        Tone::Up => "good",
        Tone::Degraded => "warning",
        Tone::Down => "attention",
        Tone::Neutral => "accent",
    };
    let title = json!({ "type": "TextRun", "text": truncate(&headline(m), 300), "weight": "Bolder", "size": "Large" });
    let mut body = vec![json!({
        "type": "Container", "style": style, "bleed": true,
        "items": [{ "type": "RichTextBlock", "inlines": [title] }],
    })];
    body.extend(details(m, 4_000).split("\n\n").filter(|p| !p.is_empty()).take(20).map(
        |p| json!({ "type": "RichTextBlock", "inlines": [run(p.to_owned(), false)], "spacing": "Medium" }),
    ));
    body.extend(facts(m).into_iter().map(|(n, v)| {
        json!({ "type": "RichTextBlock", "inlines": [run(format!("{n}: "), true), run(truncate(&v, 500), false)], "spacing": "Small" })
    }));
    let instance = json!({ "type": "TextRun", "text": truncate(&one_line(&m.instance_name), 200), "size": "Small", "isSubtle": true });
    body.push(json!({ "type": "RichTextBlock", "inlines": [instance], "spacing": "Medium" }));
    let mut card = json!({
        "$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
        "type": "AdaptiveCard",
        "version": "1.4",
        "msteams": { "width": "Full" },
        "fallbackText": truncate(&headline(m), 300),
        "body": body,
    });
    if let Some(u) = link(m.event.url.as_deref()) {
        card["actions"] = json!([{ "type": "Action.OpenUrl", "title": "Open details", "url": u }]);
    }
    json!({
        "type": "message",
        "attachments": [{ "contentType": "application/vnd.microsoft.card.adaptive", "contentUrl": null, "content": card }],
    })
}

fn mattermost(c: Settings<'_>, m: &Message) -> Value {
    let fields: Vec<Value> = facts(m)
        .iter()
        .map(|(n, v)| json!({ "title": n, "value": escaped(v, 500), "short": *n != "Target" }))
        .collect();
    let mut attachment = json!({
        "fallback": truncate(&defuse_mentions(&headline(m)), 300),
        "color": Tone::of(&m.event).css(),
        "title": truncate(&defuse_mentions(&headline(m)), 300),
        "text": escaped(&details(m, 4_000), 7_000),
        "fields": fields,
        "footer": truncate(&one_line(&m.instance_name), 200),
    });
    if let Some(u) = link(m.event.url.as_deref()) {
        attachment["title_link"] = json!(u);
    }
    let mut body = json!({ "attachments": [attachment] });
    for key in ["channel", "username"] {
        if let Some(v) = c.text(key) {
            body[key] = json!(v);
        }
    }
    body
}

fn telegram(chat: &str, c: Settings<'_>, m: &Message) -> Value {
    // Telegram counts 4096 characters after parsing the entities, so the limits apply before escaping.
    let safe = |s: &str, max: usize| escape_html(&truncate(&defuse_mentions(s), max));
    let mut text = format!("<b>{}</b>", safe(&headline(m), 300));
    let details = details(m, 1_800);
    if !details.is_empty() {
        text.push_str(&format!("\n\n{}", safe(&details, 3_000)));
    }
    text.push('\n');
    for (n, v) in facts(m) {
        text.push_str(&format!("\n{n}: {}", safe(&v, 150)));
    }
    if let Some(u) = link(m.event.url.as_deref()) {
        text.push_str(&format!("\n\n<a href=\"{}\">Open details</a>", escape_html(&u)));
    }
    let mut body = json!({
        "chat_id": chat,
        "text": text,
        "parse_mode": "HTML",
        "link_preview_options": { "is_disabled": true },
        "disable_notification": c.flag("silent"),
    });
    if let Some(t) = c.text("thread_id").and_then(|t| t.parse::<i64>().ok()) {
        body["message_thread_id"] = json!(t);
    }
    body
}

/// Priority steps for critical, warning and other events.
fn priority(e: &Event, critical: i64, warning: i64, other: i64) -> i64 {
    match e.severity {
        _ if e.kind.is_recovery() => other,
        Severity::Critical => critical,
        Severity::Warning => warning,
        Severity::Info => other,
    }
}

fn push_text(m: &Message, max: usize) -> String {
    let mut text = details(m, max);
    if text.is_empty() {
        // Push services refuse empty messages.
        text = format!("{}, {}", label(m.event.kind), time(m.event.at));
    }
    text
}

fn ntfy(topic: &str, m: &Message) -> Value {
    let mut body = json!({
        "topic": topic,
        "title": truncate(&headline(m), 250),
        // Longer messages would be turned into attachments.
        "message": truncate_bytes(&push_text(m, 2_000), 3_800),
        "priority": priority(&m.event, 5, 4, 3),
    });
    if let Some(u) = link(m.event.url.as_deref()) {
        body["click"] = json!(u);
    }
    body
}

fn gotify(m: &Message) -> Value {
    let mut extras = json!({ "client::display": { "contentType": "text/plain" } });
    if let Some(u) = link(m.event.url.as_deref()) {
        extras["client::notification"] = json!({ "click": { "url": u } });
    }
    json!({
        "title": truncate(&headline(m), 250),
        "message": push_text(m, 4_000),
        "priority": priority(&m.event, 8, 5, 3),
        "extras": extras,
    })
}

fn pushover(token: &str, user: &str, c: Settings<'_>, m: &Message) -> Value {
    let mut body = json!({
        "token": token,
        "user": user,
        "title": truncate(&headline(m), 250),
        "message": truncate(&push_text(m, 1_000), 1_024),
        "priority": priority(&m.event, 1, 0, 0),
        "timestamp": m.event.at / 1000,
    });
    if let Some(u) = link(m.event.url.as_deref()) {
        body["url"] = json!(u);
        body["url_title"] = json!("Open details");
    }
    if let Some(d) = c.text("device") {
        body["device"] = json!(d);
    }
    body
}

/// One PagerDuty event per Monitorly event, because each subject opens and resolves its own alert.
fn pagerduty(key: &str, m: &Message) -> Vec<Value> {
    let mut out = vec![];
    for (n, e) in std::iter::once(&m.event).chain(&m.grouped).enumerate() {
        let dedup = if e.subject.is_empty() { &e.id } else { &e.subject };
        let dedup = format!("{}:{dedup}", e.org_id);
        // PagerDuty accepts 255 characters; a digest keeps long keys distinct.
        let dedup = if dedup.len() > 255 { hex::encode(Sha256::digest(dedup.as_bytes())) } else { dedup };
        let resolve = json!({ "routing_key": key, "event_action": "resolve", "dedup_key": dedup });
        if e.kind.is_recovery() {
            out.push(resolve);
            continue;
        }
        let single = Message {
            event: e.clone(),
            grouped: vec![],
            reminder: m.reminder && n == 0,
            instance_name: String::new(),
        };
        let source = e.monitor.as_ref().map_or(m.instance_name.as_str(), |x| x.target.as_str());
        let source = if source.trim().is_empty() { "Monitorly" } else { source };
        let severity = match e.severity {
            Severity::Critical => "critical",
            Severity::Warning => "warning",
            Severity::Info => "info",
        };
        let mut details: serde_json::Map<String, Value> =
            facts(&single).into_iter().map(|(n, v)| (n.to_owned(), json!(truncate(&v, 1_000)))).collect();
        details.insert("Message".into(), json!(truncate(&e.message, 4_000)));
        let mut body = json!({
            "routing_key": key,
            "event_action": "trigger",
            "dedup_key": dedup,
            "client": truncate(&one_line(&m.instance_name), 200),
            "payload": {
                "summary": truncate(&headline(&single), 1_000),
                "source": truncate(&one_line(source), 500),
                "severity": severity,
                "timestamp": chrono::DateTime::from_timestamp_millis(e.at).map(|t| t.to_rfc3339()),
                "component": e.monitor.as_ref().map(|x| truncate(&one_line(&x.name), 200)),
                "class": e.kind,
                "custom_details": details,
            },
        });
        if let Some(u) = link(e.url.as_deref()) {
            body["client_url"] = json!(u);
            body["links"] = json!([{ "href": u, "text": "Open details" }]);
        }
        out.push(body);
        if e.kind == monitorly_core::event::EventKind::Test {
            // A test must not leave an alert open.
            out.push(resolve);
        }
    }
    out
}

/// The event itself plus what this alert adds to it.
fn webhook(url: String, c: Settings<'_>, m: &Message) -> Request {
    let mut body = json!(m.event);
    body["reminder"] = json!(m.reminder);
    body["grouped"] = json!(m.grouped);
    body["instance"] = json!({ "name": m.instance_name });
    let mut r = Request::json(url, &body)
        .header("X-Monitorly-Event", m.event.kind.as_str())
        // Stays the same when a delivery is retried, so receivers can drop duplicates.
        .header("X-Monitorly-Event-Id", m.event.id.clone());
    if let Some(key) = c.text("signing_secret") {
        let at = now_ms();
        let signature = monitorly_security::token::sign(key.as_bytes(), at, &r.body);
        r = r.header("X-Monitorly-Timestamp", at.to_string()).header("X-Monitorly-Signature", signature);
    }
    if let Some(a) = c.text("authorization") {
        r = r.header("Authorization", a);
    }
    r
}

/// Builds the request of an `http` channel. Errors name the setting at fault.
pub(crate) fn custom_http(c: Settings<'_>, m: &Message) -> Result<Request, (&'static str, String)> {
    let context = json!({
        "event": m.event,
        "grouped": m.grouped,
        "grouped_count": m.grouped.len(),
        "reminder": m.reminder,
        "instance": { "name": m.instance_name },
    });
    let method = c.text("method").unwrap_or_else(|| "POST".into()).to_uppercase();
    if !METHODS.contains(&method.as_str()) {
        return Err(("method", format!("Choose one of {}", METHODS.join(", "))));
    }
    let url = template::render(&c.text("url").unwrap_or_default(), &context, Escape::Url);
    if !url::Url::parse(&url).is_ok_and(|u| u.has_host() && matches!(u.scheme(), "http" | "https")) {
        return Err(("url", "Enter a full address starting with http:// or https://".into()));
    }
    let content_type = c.text("content_type").unwrap_or_else(|| "application/json".into());
    let mut headers = vec![];
    for (name, value) in c.headers().map_err(|e| ("headers", e))? {
        let lower = name.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "host" | "content-length" | "transfer-encoding" | "connection" | "upgrade" | "te" | "trailer"
        ) {
            return Err(("headers", format!("{name} is set automatically")));
        }
        // Rendered values lose their line breaks, so an event cannot add headers.
        let value = one_line(&template::render(&value, &context, Escape::None));
        if reqwest::header::HeaderName::from_bytes(name.as_bytes()).is_err() {
            return Err(("headers", format!("{} is not a valid header name", truncate(&name, 60))));
        }
        headers.push((name, value));
    }
    let content_type = match headers.iter().position(|(n, _)| n.eq_ignore_ascii_case("content-type")) {
        Some(i) => headers.remove(i).1,
        None => content_type,
    };
    if reqwest::header::HeaderValue::from_str(&content_type).is_err() {
        return Err(("content_type", "The content type is invalid".into()));
    }
    let is_json = content_type.to_ascii_lowercase().contains("json");
    let is_form = content_type.to_ascii_lowercase().starts_with("application/x-www-form-urlencoded");
    let body = c.0.get("body").and_then(Value::as_str).unwrap_or_default();
    let escape = match (is_json, is_form) {
        (true, _) => Escape::Json,
        (_, true) => Escape::Url,
        _ => Escape::None,
    };
    let body = template::render(body, &context, escape);
    if is_json && !body.trim().is_empty() {
        serde_json::from_str::<Value>(&body)
            .map_err(|e| ("body", format!("The body is not valid JSON: {e}")))?;
    }
    if !body.is_empty() {
        headers.push(("Content-Type".into(), content_type));
    }
    Ok(Request { method, url, headers, body: body.into_bytes() })
}
