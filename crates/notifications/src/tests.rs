use std::time::Duration;

use monitorly_core::event::{Event, EventKind, EventMonitor};
use monitorly_security::{NetPolicy, token::verify_signature};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    task::JoinHandle,
};

use super::*;
use crate::{email_templates as mails, platforms::Endpoints};

const BOT: &str = "123456789:AAF-abcdefghijklmnopqrstuvwxyz";

fn event(kind: EventKind) -> Event {
    let mut e = Event::new(kind, "org_1", "mon_1", "API <gateway> & co is down @everyone");
    e.message = "Expected 200, got 503 *now* <!channel>\n\nChecked from \"Berlin\"".into();
    e.url = Some("https://monitorly.example/monitors/mon_1?a=1&b=2".into());
    e.at = 1_798_000_000_000;
    e.monitor = Some(EventMonitor {
        id: "mon_1".into(),
        name: "API <gateway>".into(),
        kind: "http".into(),
        target: "https://api.example/health".into(),
        group_id: None,
        tags: vec!["prod".into()],
    });
    e
}

fn message(kind: EventKind) -> Message {
    Message { event: event(kind), grouped: vec![], reminder: false, instance_name: "Ops <1>".into() }
}

/// As large as an event can sensibly get, made of characters every format has to escape.
fn huge() -> Message {
    let mut m = message(EventKind::MonitorDown);
    let long = "<@&*_\"\\😀".repeat(5_000);
    m.event.title = long.clone();
    m.event.message = long.clone();
    m.event.subject = long.clone();
    if let Some(x) = &mut m.event.monitor {
        (x.name, x.target, x.tags) = (long.clone(), long.clone(), vec![long; 3]);
    }
    m.grouped = vec![m.event.clone(); 40];
    m.instance_name = "n".repeat(3_000);
    m
}

#[derive(Debug)]
struct Received {
    head: String,
    body: Vec<u8>,
}

impl Received {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.head
            .lines()
            .skip(1)
            .filter_map(|l| l.split_once(": "))
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|h| h.1)
    }
}

/// A server that answers each connection with the next response and returns what it received.
async fn http(responses: Vec<&'static str>) -> (String, JoinHandle<Vec<Received>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let mut out = vec![];
        for response in responses {
            let (socket, _) = listener.accept().await.unwrap();
            let mut socket = BufReader::new(socket);
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") {
                if socket.read_line(&mut head).await.unwrap() == 0 {
                    break;
                }
            }
            let mut r = Received { head, body: vec![] };
            r.body = vec![0; r.header("content-length").and_then(|l| l.parse().ok()).unwrap_or(0)];
            socket.read_exact(&mut r.body).await.unwrap();
            out.push(r);
            let (head, body) = response.split_once("\n\n").unwrap_or((response, ""));
            let head = head.replace('\n', "\r\n");
            let reply = format!(
                "HTTP/1.1 {head}\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()
            );
            socket.write_all(reply.as_bytes()).await.unwrap();
            let _ = socket.shutdown().await;
        }
        out
    });
    (base, task)
}

fn notifier(base: &str) -> Notifier {
    let b = || base.to_owned();
    let ends =
        Endpoints { telegram: b(), pushover: b(), pagerduty_us: b(), pagerduty_eu: format!("{base}/eu") };
    Notifier::with(NetPolicy::permissive(), ends, Duration::from_secs(5))
}

/// Settings for every HTTP kind, pointing at a local server.
fn config(kind: &str, base: &str) -> Value {
    match kind {
        "telegram" => json!({ "bot_token": BOT, "chat_id": "-100123", "thread_id": 7, "silent": true }),
        "ntfy" => json!({ "server_url": base, "topic": "alerts", "token": "tk_secret" }),
        "gotify" => json!({ "server_url": format!("{base}/"), "token": "Agotify" }),
        "pushover" => json!({ "token": "apptoken", "user_key": "userkey", "device": "phone" }),
        "pagerduty" => json!({ "routing_key": "routingkey", "region": "us" }),
        "webhook" => {
            json!({ "url": format!("{base}/hook?key=s3cret"), "signing_secret": "sign-me", "authorization": "Bearer abcdef" })
        }
        "http" => {
            json!({ "url": format!("{base}/x?t={{{{event.title}}}}"), "headers": "X-Title: {{event.message}}\nX-Key: s3cret", "body": r#"{"t":"{{event.title}}","m":{{event.message}}}"# })
        }
        "discord" => {
            json!({ "webhook_url": format!("{base}/api/webhooks/1/s3cret"), "mention": "123456789012345678", "thread_id": "42" })
        }
        _ => json!({ "webhook_url": format!("{base}/hooks/s3cret") }),
    }
}

const HTTP_KINDS: &[&str] = &[
    "discord",
    "slack",
    "teams",
    "telegram",
    "mattermost",
    "ntfy",
    "gotify",
    "pushover",
    "pagerduty",
    "webhook",
    "http",
];

async fn send(kind: &str, m: &Message) -> Received {
    let (base, server) = http(vec!["200 OK\n\n{}"]).await;
    notifier(&base).send(kind, &config(kind, &base), m, None).await.unwrap();
    server.await.unwrap().remove(0)
}

async fn fail(kind: &str, response: &'static str) -> SendError {
    let (base, _server) = http(vec![response]).await;
    let e = notifier(&base)
        .send(kind, &config(kind, &base), &message(EventKind::MonitorDown), None)
        .await
        .unwrap_err();
    for secret in [
        "s3cret",
        BOT,
        "tk_secret",
        "Agotify",
        "apptoken",
        "userkey",
        "routingkey",
        "sign-me",
        "abcdef",
        &base,
    ] {
        assert!(!e.message.contains(secret), "{kind}: {}", e.message);
    }
    e
}

#[tokio::test]
async fn discord() {
    let r = send("discord", &message(EventKind::MonitorDown)).await;
    assert!(r.head.starts_with("POST /api/webhooks/1/s3cret?wait=true&thread_id=42 "), "{}", r.head);
    let b = r.json();
    assert_eq!(b["content"], "<@&123456789012345678>");
    assert_eq!(b["allowed_mentions"], json!({ "parse": [], "roles": ["123456789012345678"] }));
    let e = &b["embeds"][0];
    assert_eq!(e["title"], "API \\<gateway\\> & co is down @\u{200b}everyone");
    assert!(e["description"].as_str().unwrap().contains("\\*now\\*"));
    assert_eq!(
        (e["color"].as_u64(), e["url"].as_str()),
        (Some(0xc8372d), event(EventKind::Test).url.as_deref())
    );
    // Nobody is called for good news.
    let b = send("discord", &message(EventKind::MonitorUp)).await.json();
    assert_eq!((b.get("content"), &b["allowed_mentions"]), (None, &json!({ "parse": [] })));
}

#[tokio::test]
async fn slack() {
    let (base, server) = http(vec!["200 OK\n\nok"]).await;
    let c = json!({ "webhook_url": format!("{base}/x"), "mention": "@here" });
    notifier(&base).send("slack", &c, &message(EventKind::MonitorDown), None).await.unwrap();
    let b = server.await.unwrap()[0].json();
    assert_eq!(b["text"], "<!here> *API &lt;gateway&gt; &amp; co is down @\u{200b}everyone*");
    let a = &b["attachments"][0];
    assert_eq!(a["color"], "#c8372d");
    assert_eq!(a["blocks"][0]["text"]["type"], "plain_text");
    let raw = b.to_string();
    assert!(!raw.contains("<!channel>") && raw.contains("a=1&amp;b=2|Open details>"), "{raw}");
}

#[tokio::test]
async fn teams() {
    let b = send("teams", &message(EventKind::MonitorUp)).await.json();
    let a = &b["attachments"][0];
    assert_eq!(
        (b["type"].as_str(), a["contentType"].as_str()),
        (Some("message"), Some("application/vnd.microsoft.card.adaptive"))
    );
    let card = &a["content"];
    assert_eq!(card["body"][0]["style"], "good");
    assert_eq!(card["actions"][0]["url"], "https://monitorly.example/monitors/mon_1?a=1&b=2");
    // Markdown-aware elements never carry event text.
    assert!(!card.to_string().contains("\"TextBlock\""));
}

#[tokio::test]
async fn telegram() {
    let r = send("telegram", &message(EventKind::MonitorDown)).await;
    assert!(r.head.starts_with(&format!("POST /bot{BOT}/sendMessage ")));
    let b = r.json();
    assert_eq!((b["chat_id"].as_str(), b["message_thread_id"].as_i64()), (Some("-100123"), Some(7)));
    assert_eq!((b["parse_mode"].as_str(), b["disable_notification"].as_bool()), (Some("HTML"), Some(true)));
    let text = b["text"].as_str().unwrap();
    assert!(
        text.starts_with("<b>API &lt;gateway&gt; &amp; co is down @\u{200b}everyone</b>\n\nExpected 200"),
        "{text}"
    );
    assert!(text.ends_with("?a=1&amp;b=2\">Open details</a>"));
}

#[tokio::test]
async fn mattermost() {
    let b = send("mattermost", &message(EventKind::MonitorDegraded)).await.json();
    assert_eq!(b["attachments"][0]["color"], "#a5670f");
    assert!(!b.to_string().contains("@everyone") && !b.to_string().contains("<!channel>"));
}

#[tokio::test]
async fn push_services() {
    let r = send("ntfy", &message(EventKind::MonitorDown)).await;
    assert_eq!(r.header("authorization"), Some("Bearer tk_secret"));
    let b = r.json();
    assert_eq!((b["topic"].as_str(), b["priority"].as_i64()), (Some("alerts"), Some(5)));

    let r = send("gotify", &message(EventKind::MonitorUp)).await;
    assert!(r.head.starts_with("POST /message ") && r.header("x-gotify-key") == Some("Agotify"));
    assert_eq!(r.json()["priority"], 3);

    let r = send("pushover", &message(EventKind::MonitorDown)).await;
    assert!(r.head.starts_with("POST /1/messages.json "));
    let b = r.json();
    assert_eq!(
        (&b["token"], &b["user"], &b["device"], &b["priority"]),
        (&json!("apptoken"), &json!("userkey"), &json!("phone"), &json!(1))
    );
    let mut silent = message(EventKind::MonitorDown);
    silent.event.message.clear();
    assert_eq!(send("pushover", &silent).await.json()["message"], "Down, 23 Dec 2026, 04:26 UTC");
}

#[tokio::test]
async fn pagerduty_opens_and_resolves_each_subject() {
    let (base, server) = http(vec!["202 Accepted"; 5]).await;
    let c = json!({ "routing_key": "k", "region": "eu" });
    let mut m = message(EventKind::MonitorDown);
    let mut other = event(EventKind::HeartbeatMissed);
    other.subject = "mon_2".into();
    m.grouped = vec![other];
    let n = notifier(&base);
    n.send("pagerduty", &c, &m, None).await.unwrap();
    n.send("pagerduty", &c, &message(EventKind::MonitorUp), None).await.unwrap();
    n.send("pagerduty", &c, &message(EventKind::Test), None).await.unwrap();
    let r = server.await.unwrap();
    assert!(r[0].head.starts_with("POST /eu/v2/enqueue "));
    let b: Vec<Value> = r.iter().map(Received::json).collect();
    let actions: Vec<_> = b.iter().map(|b| b["event_action"].as_str().unwrap()).collect();
    assert_eq!(actions, ["trigger", "trigger", "resolve", "trigger", "resolve"]);
    assert_eq!(b[0]["dedup_key"], b[2]["dedup_key"]);
    assert_ne!(b[0]["dedup_key"], b[1]["dedup_key"]);
    assert_eq!(
        (&b[0]["payload"]["severity"], &b[0]["payload"]["source"]),
        (&json!("critical"), &json!("https://api.example/health"))
    );
}

#[tokio::test]
async fn webhooks_carry_the_event_and_a_verifiable_signature() {
    let mut m = message(EventKind::MonitorDown);
    m.grouped = vec![event(EventKind::MonitorUp)];
    let r = send("webhook", &m).await;
    assert!(r.head.starts_with("POST /hook?key=s3cret "));
    assert_eq!(r.header("x-monitorly-event"), Some("monitor.down"));
    assert_eq!(r.header("x-monitorly-event-id"), Some(m.event.id.as_str()));
    assert_eq!(r.header("authorization"), Some("Bearer abcdef"));
    let at: i64 = r.header("x-monitorly-timestamp").unwrap().parse().unwrap();
    let signature = r.header("x-monitorly-signature").unwrap();
    assert!(verify_signature(b"sign-me", at, &r.body, signature, monitorly_core::now_ms()));
    assert_eq!(serde_json::from_slice::<Event>(&r.body).unwrap(), m.event);
    assert_eq!(r.json()["grouped"][0]["kind"], "monitor.up");
}

#[tokio::test]
async fn custom_requests() {
    let m = message(EventKind::MonitorDown);
    let r = send("http", &m).await;
    assert!(r.head.starts_with("POST /x?t=API%20%3Cgateway%3E%20%26%20co"), "{}", r.head);
    assert_eq!(r.header("content-type"), Some("application/json"));
    assert_eq!(r.header("x-key"), Some("s3cret"));
    assert_eq!(r.json(), json!({ "t": m.event.title, "m": m.event.message }));
    // The line breaks of the message did not become new headers.
    assert_eq!(r.header("x-title"), Some("Expected 200, got 503 *now* <!channel> Checked from \"Berlin\""));

    let (base, server) = http(vec!["204 No Content"]).await;
    let c = json!({ "url": base, "method": "PUT", "content_type": "application/x-www-form-urlencoded", "body": "text={{event.monitor.name}}" });
    notifier(&base).send("http", &c, &m, None).await.unwrap();
    let r = server.await.unwrap();
    assert!(r[0].head.starts_with("PUT / "));
    assert_eq!(r[0].body, b"text=API%20%3Cgateway%3E");
}

#[tokio::test]
async fn header_injection_from_an_event_is_impossible() {
    let mut m = message(EventKind::MonitorDown);
    m.event.message = "a\r\nX-Injected: 1\r\n\r\nGET / HTTP/1.1".into();
    let r = send("http", &m).await;
    assert_eq!(r.header("x-injected"), None);
    assert_eq!(r.header("x-title"), Some("a X-Injected: 1 GET / HTTP/1.1"));
}

#[tokio::test]
async fn platform_limits_hold_for_huge_events() {
    let units = |v: &Value| v.as_str().unwrap_or_default().encode_utf16().count();
    let m = huge();
    for kind in HTTP_KINDS.iter().filter(|k| !matches!(**k, "webhook" | "http" | "pagerduty")) {
        let r = send(kind, &m).await;
        let b = r.json();
        match *kind {
            "discord" => {
                let e = &b["embeds"][0];
                let fields = e["fields"].as_array().unwrap();
                assert!(units(&e["title"]) <= 256 && units(&e["description"]) <= 4096 && fields.len() <= 25);
                assert!(fields.iter().all(|f| units(&f["value"]) <= 1024));
                let sum: usize = fields.iter().map(|f| units(&f["name"]) + units(&f["value"])).sum();
                assert!(
                    sum + units(&e["title"]) + units(&e["description"]) + units(&e["footer"]["text"]) <= 6000
                );
            }
            "slack" => {
                for block in b["attachments"][0]["blocks"].as_array().unwrap() {
                    assert!(units(&block["text"]["text"]) <= 3000);
                    let fields = block["fields"].as_array().map(Vec::as_slice).unwrap_or_default();
                    assert!(fields.len() <= 10 && fields.iter().all(|f| units(&f["text"]) <= 2000));
                }
            }
            "teams" => assert!(r.body.len() < 28 * 1024, "{}", r.body.len()),
            "telegram" => {
                let text = b["text"].as_str().unwrap();
                let shown = ["&lt;", "&gt;", "&amp;", "&quot;", "&#39;"]
                    .iter()
                    .fold(text.to_owned(), |s, e| s.replace(e, "x"));
                assert!(shown.encode_utf16().count() <= 4096, "{}", shown.len());
            }
            "ntfy" => assert!(b["message"].as_str().unwrap().len() <= 4096),
            "pushover" => assert!(units(&b["message"]) <= 1024 && units(&b["title"]) <= 250),
            _ => {}
        }
    }
    let (base, server) = http(vec!["202 Accepted"; 41]).await;
    notifier(&base).send("pagerduty", &config("pagerduty", &base), &m, None).await.unwrap();
    for r in server.await.unwrap() {
        let b = r.json();
        assert!(
            units(&b["dedup_key"]) <= 255
                && units(&b["payload"]["summary"]) <= 1024
                && r.body.len() < 512 * 1024
        );
    }
}

#[tokio::test]
async fn rate_limits() {
    let e = fail("discord", "429 Too Many Requests\nretry-after: 9\n\n{\"message\":\"slow\",\"retry_after\":1.5,\"global\":false}").await;
    assert_eq!((e.retryable, e.retry_after), (true, Some(Duration::from_millis(1500))));
    let e =
        fail("telegram", "429 Too Many Requests\n\n{\"ok\":false,\"parameters\":{\"retry_after\":35}}").await;
    assert_eq!((e.retryable, e.retry_after), (true, Some(Duration::from_secs(35))));
    for kind in HTTP_KINDS {
        let e = fail(kind, "429 Too Many Requests\nRetry-After: 12").await;
        assert_eq!((e.retryable, e.retry_after), (true, Some(Duration::from_secs(12))), "{kind}");
    }
    let e = fail("slack", "429 Too Many Requests\nRetry-After: Fri, 31 Dec 2100 23:59:59 GMT").await;
    assert_eq!(e.retry_after, Some(Duration::from_secs(3600)), "long pauses are capped");
    for odd in ["-5", "1e99", "soon", "NaN"] {
        let response: &'static str =
            Box::leak(format!("429 Too Many Requests\nRetry-After: {odd}").into_boxed_str());
        assert!(fail("slack", response).await.retryable);
    }
}

#[tokio::test]
async fn statuses_decide_about_retries() {
    for kind in HTTP_KINDS {
        for (status, retryable) in [
            ("500 Internal Server Error", true),
            ("503 Service Unavailable", true),
            ("408 Request Timeout", true),
            ("400 Bad Request", false),
            ("401 Unauthorized", false),
            ("404 Not Found", false),
            ("302 Found\nLocation: http://127.0.0.1:1/", false),
        ] {
            assert_eq!(fail(kind, status).await.retryable, retryable, "{kind} {status}");
        }
    }
}

#[tokio::test]
async fn reasons_are_shown_without_secrets() {
    let e = fail("telegram", "400 Bad Request\n\n{\"ok\":false,\"description\":\"Bad Request: chat not found 123456789:AAF-abcdefghijklmnopqrstuvwxyz\"}").await;
    assert_eq!(e.message, "The service refused the message (HTTP 400): Bad Request: chat not found ••••••••");
    let e = fail(
        "telegram",
        "400 Bad Request\n\n{\"description\":\"upgraded\",\"parameters\":{\"migrate_to_chat_id\":-100999}}",
    )
    .await;
    assert!(e.message.ends_with("The group has the new chat ID -100999"), "{e}");
    assert!(fail("slack", "404 Not Found\n\nno_service").await.message.ends_with(": no_service"));
    assert!(
        fail("pushover", "400 Bad Request\n\n{\"errors\":[\"user identifier is invalid\"],\"status\":0}")
            .await
            .message
            .contains("identifier is invalid")
    );
    // Whatever an arbitrary endpoint answers stays private.
    for kind in ["webhook", "http"] {
        assert_eq!(
            fail(kind, "400 Bad Request\n\n{\"message\":\"internal data\"}").await.message,
            "The service refused the message (HTTP 400)"
        );
    }
}

#[tokio::test]
async fn network_failures() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let n = Notifier::with(NetPolicy::permissive(), Endpoints::default(), Duration::from_millis(200));
    let m = message(EventKind::MonitorDown);
    let e = n.send("webhook", &json!({ "url": base }), &m, None).await.unwrap_err();
    assert_eq!((e.message.as_str(), e.retryable), ("The service did not answer in time", true));
    drop(listener);
    let n = Notifier::new(NetPolicy::permissive());
    let e = n.send("webhook", &json!({ "url": format!("{base}/s3cret") }), &m, None).await.unwrap_err();
    assert!(e.retryable && !e.message.contains("s3cret"), "{e}");

    let strict = Notifier::new(NetPolicy::public_only());
    for url in
        ["http://127.0.0.1:9/", "http://localhost:9/", "http://169.254.169.254/latest", "http://[::1]/"]
    {
        let e = strict.send("webhook", &json!({ "url": url }), &m, None).await.unwrap_err();
        assert!(!e.retryable && e.message.contains("restricted address"), "{url}: {e}");
    }
}

#[tokio::test]
async fn unusable_settings_are_permanent_failures() {
    let n = Notifier::new(NetPolicy::permissive());
    let m = message(EventKind::MonitorDown);
    for kind in HTTP_KINDS.iter().chain(&["email", "nonsense"]) {
        let e = n.send(kind, &json!({}), &m, None).await.unwrap_err();
        assert!(!e.retryable, "{kind}: {e}");
    }
    let e = n
        .send("gotify", &json!({ "server_url": "http://127.0.0.1:1", "token": "a\r\nX: 1" }), &m, None)
        .await
        .unwrap_err();
    assert!(!e.retryable && e.message.contains("not allowed"), "{e}");
}

#[test]
fn kinds_describe_their_settings() {
    let kinds = channel_kinds();
    let names: Vec<_> = kinds.iter().map(|k| k.kind).collect();
    for k in HTTP_KINDS.iter().chain(&["email"]) {
        assert!(names.contains(k), "{k}");
    }
    assert_eq!(names.len(), HTTP_KINDS.len() + 1);
    let v = serde_json::to_value(&kinds).unwrap();
    assert_eq!(v[0]["fields"][0]["type"], "list");
    assert!(v[0]["fields"][0].get("options").is_none());
    assert_eq!(sensitive_fields("telegram"), ["bot_token"]);
    assert_eq!(sensitive_fields("http"), ["headers"]);
    assert!(sensitive_fields("nonsense").is_empty());
}

#[test]
fn validation() {
    let good = [
        ("email", json!({ "to": ["a@example.com", "b@example.com"] })),
        ("email", json!({ "to": "a@example.com, b@example.com\nc@example.com" })),
        (
            "discord",
            json!({ "webhook_url": "https://discord.com/api/webhooks/1/x", "mention": "@here", "thread_id": 5 }),
        ),
        (
            "discord",
            json!({ "webhook_url": "https://discord.com/api/webhooks/1/x", "mention": "user:123456789012345678" }),
        ),
        ("slack", json!({ "webhook_url": "https://hooks.slack.com/services/x", "mention": "U012ABCDEF" })),
        ("teams", json!({ "webhook_url": "https://x.logic.azure.com/workflows/1" })),
        ("mattermost", json!({ "webhook_url": "http://chat.lan/hooks/x" })),
        ("telegram", json!({ "bot_token": BOT, "chat_id": -100123, "silent": false })),
        ("telegram", json!({ "bot_token": BOT, "chat_id": "@channel" })),
        ("ntfy", json!({ "topic": "alerts_1" })),
        ("gotify", json!({ "server_url": "http://10.0.0.2", "token": "x" })),
        ("pushover", json!({ "token": "x", "user_key": "y", "device": null })),
        ("pagerduty", json!({ "routing_key": "x", "region": "eu" })),
        ("webhook", json!({ "url": "http://example.com/x" })),
        ("http", json!({ "url": "https://example.com/{{event.kind}}", "method": "GET" })),
        (
            "http",
            json!({ "url": "https://example.com", "headers": [{ "name": "X-A", "value": "{{event.title}}" }], "content_type": "text/plain", "body": "{{event.title}} {" }),
        ),
    ];
    for (kind, c) in &good {
        validate(kind, c).unwrap_or_else(|e| panic!("{kind} {c}: {e}"));
    }
    let bad = [
        ("nonsense", json!({}), "kind"),
        ("email", json!([]), "config"),
        ("email", json!({}), "to"),
        ("email", json!({ "to": ["nobody"] }), "to"),
        ("email", json!({ "to": vec!["a@example.com"; 21] }), "to"),
        ("email", json!({ "to": [1] }), "to"),
        ("discord", json!({ "webhook_url": "http://discord.com/api/webhooks/1/x" }), "webhook_url"),
        ("discord", json!({ "webhook_url": "https://example.com/x" }), "webhook_url"),
        (
            "discord",
            json!({ "webhook_url": "https://discord.com/api/webhooks/1/x", "mention": "everyone please" }),
            "mention",
        ),
        ("slack", json!({ "webhook_url": monitorly_core::MASK }), "webhook_url"),
        ("slack", json!({ "webhook_url": "https://hooks.slack.com/x", "mention": "<!channel>" }), "mention"),
        ("telegram", json!({ "bot_token": "x", "chat_id": 1 }), "bot_token"),
        ("telegram", json!({ "bot_token": BOT, "chat_id": "somewhere" }), "chat_id"),
        ("telegram", json!({ "bot_token": BOT, "chat_id": 1, "silent": "maybe" }), "silent"),
        ("ntfy", json!({ "topic": "a/b" }), "topic"),
        ("pagerduty", json!({ "routing_key": "x", "region": "mars" }), "region"),
        ("webhook", json!({ "url": "ftp://example.com" }), "url"),
        ("webhook", json!({ "url": "https://example.com", "authorization": "a\nb" }), "authorization"),
        ("http", json!({ "url": "https://example.com", "headers": "nonsense" }), "headers"),
        ("http", json!({ "url": "https://example.com", "headers": "Host: x" }), "headers"),
        ("http", json!({ "url": "https://example.com", "headers": "Bad Name: x" }), "headers"),
        ("http", json!({ "url": "https://example.com", "body": "{\"a\": {{event.title}" }), "body"),
        ("http", json!({ "url": "https://example.com", "method": "TRACE" }), "method"),
    ];
    for (kind, c, field) in &bad {
        match validate(kind, c) {
            Err(monitorly_core::Error::Validation { fields, .. }) => {
                assert!(fields.contains_key(*field), "{kind} {c}: {fields:?}");
            }
            other => panic!("{kind} {c}: {other:?}"),
        }
    }
    // The defaults offered by the form are valid.
    let http = channel_kinds().into_iter().find(|k| k.kind == "http").unwrap();
    let mut c: serde_json::Map<String, Value> =
        http.fields.into_iter().filter_map(|f| Some((f.name.to_owned(), f.default?))).collect();
    c.insert("url".into(), json!("https://example.com"));
    validate("http", &Value::Object(c)).unwrap();
}

/// A minimal SMTP server. `replies` overrides the answer to commands starting with a prefix.
async fn smtp(sessions: usize, replies: Vec<(&'static str, &'static str)>) -> (u16, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        let mut transcript = vec![];
        for _ in 0..sessions {
            let (socket, _) = listener.accept().await.unwrap();
            let mut socket = BufReader::new(socket);
            socket.write_all(b"220 test ESMTP\r\n").await.unwrap();
            let mut log = String::new();
            loop {
                let mut line = String::new();
                if socket.read_line(&mut line).await.unwrap_or(0) == 0 {
                    break;
                }
                log.push_str(&line);
                let custom = replies.iter().find(|(p, _)| line.starts_with(p)).map(|r| r.1);
                let reply = custom.unwrap_or(match line.split([' ', '\r']).next().unwrap_or_default() {
                    "EHLO" => "250-test\r\n250-8BITMIME\r\n250 AUTH PLAIN LOGIN",
                    "AUTH" => "235 ok",
                    "DATA" => "354 go",
                    "QUIT" => "221 bye",
                    _ => "250 ok",
                });
                socket.write_all(format!("{reply}\r\n").as_bytes()).await.unwrap();
                if line.starts_with("DATA") && reply.starts_with("354") {
                    loop {
                        let mut line = String::new();
                        if socket.read_line(&mut line).await.unwrap() == 0 || line == ".\r\n" {
                            break;
                        }
                        log.push_str(&line);
                    }
                    socket.write_all(b"250 queued\r\n").await.unwrap();
                }
                if line.starts_with("QUIT") {
                    break;
                }
            }
            transcript.push(log);
        }
        transcript
    });
    (port, task)
}

fn mailer(port: u16, encryption: Encryption) -> Mailer {
    let c = SmtpConfig {
        host: "127.0.0.1".into(),
        port,
        encryption,
        username: "user".into(),
        password: "hunter22".into(),
        from: "Monitorly <alerts@example.com>".into(),
    };
    assert!(!format!("{c:?}").contains("hunter22"));
    Mailer::with_timeout(&c, Duration::from_secs(3)).unwrap()
}

#[tokio::test]
async fn email_is_delivered_as_text_and_html() {
    let (port, server) = smtp(1, vec![]).await;
    mailer(port, Encryption::None)
        .send(
            "to@example.org",
            "Subject\r\nBcc: evil@example.org",
            "plain text",
            "<p>html text</p>",
            &[("List-Unsubscribe", "<https://x.example/u>\r\nX-Injected: 1")],
        )
        .await
        .unwrap();
    let log = server.await.unwrap().remove(0);
    for part in [
        "MAIL FROM:<alerts@example.com>",
        "RCPT TO:<to@example.org>",
        "Subject: Subject Bcc: evil@example.org",
        "Auto-Submitted: auto-generated",
        "List-Unsubscribe: <https://x.example/u> X-Injected: 1",
        "multipart/alternative",
        "plain text",
        "<p>html text</p>",
        "Message-ID: <msg_",
    ] {
        assert!(log.contains(part), "{part} not in {log}");
    }
    assert!(!log.contains("\nBcc:") && !log.contains("\nX-Injected") && !log.contains("RCPT TO:<evil"));
}

#[tokio::test]
async fn smtp_failures() {
    let m = |port| mailer(port, Encryption::None);
    let send = |m: Mailer| async move { m.send("to@example.org", "s", "t", "h", &[]).await.unwrap_err() };

    let (port, _s) = smtp(1, vec![("AUTH", "535 5.7.8 bad credentials for hunter22")]).await;
    let e = send(m(port)).await;
    assert!(
        !e.retryable && e.message.contains("refused the sign-in") && !e.message.contains("hunter22"),
        "{e}"
    );
    let (port, _s) = smtp(1, vec![("RCPT", "550 no such user")]).await;
    let e = send(m(port)).await;
    assert!(!e.retryable && e.message.contains("no such user"), "{e}");
    let (port, _s) = smtp(1, vec![("RCPT", "451 greylisted")]).await;
    let e = send(m(port)).await;
    assert!(e.retryable && e.message.contains("greylisted"), "{e}");
    // STARTTLS never falls back to plain text.
    let (port, server) = smtp(1, vec![]).await;
    let e = send(mailer(port, Encryption::Starttls)).await;
    assert!(!server.await.unwrap()[0].contains("AUTH"), "{e}");

    let silent = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let c = SmtpConfig {
        host: "127.0.0.1".into(),
        port: silent.local_addr().unwrap().port(),
        encryption: Encryption::None,
        username: String::new(),
        password: String::new(),
        from: "a@example.com".into(),
    };
    let e = send(Mailer::with_timeout(&c, Duration::from_millis(200)).unwrap()).await;
    assert!(e.retryable && e.message.contains("in time"), "{e}");
    assert!(m(1).send("nobody", "s", "t", "h", &[]).await.is_err_and(|e| !e.retryable));
    for bad in [
        SmtpConfig { host: "a b".into(), ..c.clone() },
        SmtpConfig { port: 0, ..c.clone() },
        SmtpConfig { from: "x".into(), ..c },
    ] {
        assert!(Mailer::new(&bad).is_err());
    }
}

#[test]
fn smtp_settings_have_stable_names() {
    let c: SmtpConfig = serde_json::from_value(
        json!({ "host": "h", "port": 465, "encryption": "tls", "from": "a@example.com" }),
    )
    .unwrap();
    assert_eq!((c.encryption, c.username.as_str()), (Encryption::Tls, ""));
    let modes: Vec<Value> = [Encryption::Starttls, Encryption::None].iter().map(|e| json!(e)).collect();
    assert_eq!(modes, [json!("starttls"), json!("none")]);
}

#[tokio::test]
async fn one_bad_recipient_does_not_block_the_others() {
    let (port, server) = smtp(3, vec![("RCPT TO:<bad@", "550 unknown")]).await;
    let n = Notifier::new(NetPolicy::public_only());
    let c = json!({ "to": ["a@example.org", "bad@example.org", "c@example.org"] });
    let m = message(EventKind::MonitorDown);
    let e = n.send("email", &c, &m, Some(&mailer(port, Encryption::None))).await.unwrap_err();
    assert!(!e.retryable && e.message.starts_with("bad@example.org: "), "{e}");
    let log = server.await.unwrap();
    assert!(log[0].contains("\nDATA") && !log[1].contains("\nDATA") && log[2].contains("\nDATA"));
    let e = n.send("email", &c, &m, None).await.unwrap_err();
    assert_eq!(e.message, "Email is not set up on this server");
    // A dead server is reported once, not per recipient.
    let e = n.send("email", &c, &m, Some(&mailer(1, Encryption::None))).await.unwrap_err();
    assert!(e.retryable && !e.message.contains("a@example.org"), "{e}");
}

#[test]
fn every_email_escapes_its_values_and_has_a_text_version() {
    let evil = "<script>alert('x')</script>\"&";
    let url = "https://m.example/x?token=a&b=\"><script>";
    let components = [evil.to_owned()];
    let mut alert = message(EventKind::MonitorDown);
    alert.event.title = evil.into();
    alert.event.message = evil.into();
    alert.event.url = Some(url.into());
    alert.grouped = vec![alert.event.clone()];
    alert.reminder = true;
    let update = mails::StatusUpdate {
        page_name: evil,
        page_url: url,
        unsubscribe_url: "https://m.example/unsubscribe",
        title: evil,
        status: "in_progress",
        message: evil,
        components: &components,
        starts_at: Some(0),
        ends_at: Some(1),
        at: 2,
    };
    let all = [
        mails::alert(&alert),
        mails::verify_address(evil, url),
        mails::password_reset(evil, url, "1 hour"),
        mails::organisation_invitation(evil, evil, evil, evil, url, 0),
        mails::subscription_confirmation(evil, url),
        mails::status_update(&update),
        mails::test(evil),
    ];
    for (subject, text, html) in &all {
        assert!(!html.contains("<script"), "{subject}");
        assert!(html.contains("&lt;script&gt;") && html.starts_with("<!DOCTYPE html>"));
        assert!(!text.trim().is_empty() && !subject.contains('\n'));
        assert!(html.contains("prefers-color-scheme: dark"));
    }
    assert!(all[0].0.starts_with("Reminder: ") && all[0].0.ends_with("(and 1 more)"));
    assert!(all[1].1.contains("https://m.example/x?token=a&b="));
    assert!(
        all[5].1.contains("Unsubscribe: https://m.example/unsubscribe")
            && all[5].2.contains("href=\"https://m.example/unsubscribe\"")
    );
    assert!(all[5].0.contains("In progress"));
    let (_, text, html) = mails::verify_address("M", "javascript:alert(1)");
    assert!(!text.contains("javascript") && !html.contains("javascript"));
}
