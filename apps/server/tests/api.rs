//! Accounts, permissions, secrets, status pages, automations and plugins through the public API.

mod common;

use std::time::Duration;

use common::*;
use serde_json::{Value, json};

/// Every organisation route that only needs `{org}`.
const LISTS: &[&str] = &[
    "",
    "/members",
    "/invitations",
    "/api-tokens",
    "/audit-log",
    "/monitors",
    "/groups",
    "/overview",
    "/events",
    "/analytics",
    "/analytics/export?format=json&dataset=summary",
    "/incidents",
    "/maintenance",
    "/channel-kinds",
    "/channels",
    "/rules",
    "/deliveries",
    "/status-pages",
    "/assets",
    "/themes",
    "/agents",
    "/secrets",
    "/providers",
    "/provider-incidents",
    "/automations",
    "/widgets",
    "/monitor-kinds",
];

#[tokio::test(flavor = "multi_thread")]
async fn the_wizard_needs_its_token_and_works_once() {
    let dir = tempfile::tempdir().unwrap();
    let url = new_database(dir.path()).await;
    let server = Instance::start(config(dir.path(), Some(url))).await;
    let anyone = User::anonymous(&server.url);
    assert_eq!(anyone.get("/setup").await.ok()["needed"], true);
    anyone.get("/me").await.fails(503, "unavailable");
    let mut body = setup_body();
    body["token"] = "wrong".into();
    let e = anyone.post("/setup", body).await.fails(422, "validation_failed");
    assert!(e["error"]["fields"]["token"].is_string());
    let mut body = setup_body();
    body["admin"]["password"] = "short".into();
    anyone.post("/setup", body).await.fails(422, "validation_failed");
    let t = anyone
        .post(
            "/setup/test-database",
            json!({ "token": SETUP_TOKEN, "database_url": "postgres://nobody:hunter2@127.0.0.1:1/x" }),
        )
        .await
        .ok();
    assert_eq!(t["ok"], false);
    assert!(!t.to_string().contains("hunter2"), "{t}");
    anyone.post("/setup", setup_body()).await.ok();
    wait_ready(&server.url).await;
    assert_eq!(anyone.get("/setup").await.ok()["needed"], false);
    assert_ne!(anyone.post("/setup", setup_body()).await.status, 200);
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn signing_in_with_password_and_second_factor() {
    let w = world().await;
    let anyone = User::anonymous(&w.server.url);
    let login = |body: Value| {
        let a = anyone.clone();
        async move { a.post("/auth/login", body).await }
    };
    let email = "owner@example.com";
    login(json!({ "email": email, "password": "wrong wrong wrong" })).await.fails(401, "invalid_credentials");
    // An unknown address is indistinguishable from a wrong password.
    login(json!({ "email": "ghost@example.com", "password": PASSWORD }))
        .await
        .fails(401, "invalid_credentials");

    // A session cookie alone is not enough to change anything.
    let no_csrf = w
        .owner
        .http
        .post(format!("{}/api/v1/orgs", w.server.url))
        .header("cookie", format!("monitorly_session={}", w.owner.cookie.clone().unwrap()))
        .json(&json!({ "name": "Forged" }))
        .send()
        .await
        .unwrap();
    assert_eq!(no_csrf.status(), 403);

    w.owner.post("/me/totp/start", json!({ "password": "nope" })).await.fails(422, "validation_failed");
    let start = w.owner.post("/me/totp/start", json!({ "password": PASSWORD })).await.ok();
    let secret = base32(start["secret"].as_str().unwrap());
    let code =
        |offset: i64| monitorly_security::totp::current_code(&secret, monitorly_core::now_ms() + offset);
    let done = w.owner.post("/me/totp/confirm", json!({ "code": code(0) })).await.ok();
    let recovery = done["recovery_codes"][0].as_str().unwrap().to_owned();

    login(json!({ "email": email, "password": PASSWORD })).await.fails(401, "totp_required");
    let used = code(0);
    // The code that confirmed the setup cannot be replayed.
    assert_eq!(login(json!({ "email": email, "password": PASSWORD, "code": used })).await.status, 401);
    let r = login(json!({ "email": email, "password": PASSWORD, "code": code(30_000) })).await;
    r.ok();
    login(json!({ "email": email, "password": PASSWORD, "code": recovery })).await.ok();
    assert_eq!(login(json!({ "email": email, "password": PASSWORD, "code": recovery })).await.status, 401);

    // Changing the password ends the other sessions but not this one.
    let other = User { cookie: Some(session_cookie(&r)), ..w.owner.clone() };
    other.get("/me").await.ok();
    w.owner
        .post("/me/password", json!({ "current": PASSWORD, "password": "an entirely new passphrase" }))
        .await
        .ok();
    other.get("/me").await.fails(401, "unauthenticated");
    w.owner.get("/me").await.ok();
    w.owner.post("/auth/logout", json!({})).await.ok();
    w.owner.get("/me").await.fails(401, "unauthenticated");
    w.server.stop().await;
}

fn base32(s: &str) -> Vec<u8> {
    let (mut out, mut acc, mut bits) = (vec![], 0u32, 0);
    for c in s.bytes().filter(|c| *c != b'=' && *c != b' ') {
        let v = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567".iter().position(|x| *x == c).unwrap() as u32;
        acc = (acc << 5) | v;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn guessing_passwords_is_slowed_down() {
    let w = world().await;
    let anyone = User::anonymous(&w.server.url);
    let mut last = 0;
    for _ in 0..25 {
        let r = anyone
            .post("/auth/login", json!({ "email": "owner@example.com", "password": "guess guess" }))
            .await;
        last = r.status;
        if last == 429 {
            assert!(r.headers.contains_key("retry-after"));
            break;
        }
    }
    assert_eq!(last, 429);
    w.owner.get("/me").await.ok();
    w.server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn organisations_cannot_see_each_other() {
    let w = world().await;
    let site = Site::start().await;
    let monitor = w.owner.http_monitor("Private", &site.url, json!({})).await;
    let page = w.owner.post("ORG/status-pages", json!({ "name": "S", "slug": "status" })).await.ok();
    let secret = w.owner.post("ORG/secrets", json!({ "name": "KEY", "value": "v" })).await.ok();
    let agent = w.owner.post("ORG/agents", json!({ "name": "A", "location": "X" })).await.ok();
    let group = w.owner.post("ORG/groups", json!({ "name": "G" })).await.ok();
    for path in LISTS {
        w.owner.get(&format!("ORG{path}")).await.ok();
    }

    let mia = member(&w.owner, "mia@example.com", "viewer").await;
    let own = mia.post("/orgs", json!({ "name": "Mia's" })).await.ok()["id"].as_str().unwrap().to_owned();
    w.owner
        .delete(&format!("ORG/members/{}", mia.get("/me").await.ok()["user"]["id"].as_str().unwrap()))
        .await
        .ok();
    for path in LISTS {
        mia.get(&format!("ORG{path}")).await.fails(404, "not_found");
    }
    // Her own organisation does not open a side door to foreign objects.
    let mia = User { org: own, ..mia };
    let ids = [
        ("monitors", monitor.as_str()),
        ("status-pages", page["id"].as_str().unwrap()),
        ("secrets", secret["id"].as_str().unwrap()),
        ("agents", agent["agent"]["id"].as_str().unwrap()),
        ("groups", group["id"].as_str().unwrap()),
    ];
    for (kind, id) in ids {
        let path = format!("ORG/{kind}/{id}");
        assert_eq!(mia.patch(&path, json!({ "name": "stolen" })).await.status, 404, "{path}");
        assert_eq!(mia.delete(&path).await.status, 404, "{path}");
    }
    let r = mia
        .post("ORG/monitors", json!({ "name": "x", "spec": { "type": "tcp", "host": "example.com", "port": 1 }, "settings": { "depends_on": [monitor] } }))
        .await;
    r.fails(422, "validation_failed");
    let r = mia
        .post("ORG/monitors", json!({ "name": "x", "spec": { "type": "tcp", "host": "example.com", "port": 1 }, "settings": { "locations": [agent["agent"]["id"]] } }))
        .await;
    r.fails(422, "validation_failed");
    let r =
        mia.post("ORG/status-pages", json!({ "name": "x", "slug": "mia", "monitor_ids": [monitor] })).await;
    r.fails(422, "validation_failed");
    let r = mia
        .post(
            "ORG/monitors",
            json!({ "name": "x", "spec": { "type": "http", "url": "https://example.com/{{secret:KEY}}" } }),
        )
        .await;
    // Names resolve in the caller's vault only: either refused now, or unknown when it runs.
    assert!(r.status == 422 || !r.text.contains("\"v\""), "{r:?}");
    assert_eq!(w.owner.get(&format!("ORG/monitors/{monitor}")).await.ok()["name"], "Private");
    w.server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn roles_and_token_scopes_are_enforced() {
    let w = world().await;
    let site = Site::start().await;
    let id = w.owner.http_monitor("Shop", &site.url, json!({})).await;
    let viewer = member(&w.owner, "viewer@example.com", "viewer").await;
    let editor = member(&w.owner, "editor@example.com", "editor").await;
    let admin = member(&w.owner, "admin@example.com", "admin").await;
    let path = format!("ORG/monitors/{id}");
    let spec =
        json!({ "name": "New", "spec": { "type": "http", "url": "https://example.com" }, "enabled": false });

    viewer.get(&path).await.ok();
    viewer.patch(&path, json!({ "name": "x" })).await.fails(403, "forbidden");
    viewer.post(&format!("{path}/check"), json!({})).await.fails(403, "forbidden");
    viewer.get("ORG/secrets").await.fails(403, "forbidden");
    viewer.get("ORG/audit-log").await.fails(403, "forbidden");
    editor.post("ORG/monitors", spec.clone()).await.ok();
    editor.get("ORG/secrets").await.fails(403, "forbidden");
    editor
        .post("ORG/invitations", json!({ "email": "x@example.com", "role": "admin" }))
        .await
        .fails(403, "forbidden");
    // Only administrators decide that the server may look into the private network.
    let mut private = spec.clone();
    private["settings"] = json!({ "allow_private": true });
    editor.post("ORG/monitors", private.clone()).await.fails(403, "forbidden");
    admin.post("ORG/monitors", private).await.ok();
    admin.get("ORG/audit-log").await.ok();
    // Nobody can promote beyond their own role, or touch the instance.
    let me = admin.get("/me").await.ok()["user"]["id"].as_str().unwrap().to_owned();
    admin.patch(&format!("ORG/members/{me}"), json!({ "role": "owner" })).await.fails(403, "forbidden");
    admin.get("/admin/settings").await.fails(403, "forbidden");
    let boss = w.owner.get("/me").await.ok()["user"]["id"].as_str().unwrap().to_owned();
    assert_ne!(admin.delete(&format!("ORG/members/{boss}")).await.status, 204);
    assert_ne!(
        w.owner.patch(&format!("ORG/members/{boss}"), json!({ "role": "viewer" })).await.status,
        200,
        "the last owner stays"
    );

    let t = w.owner.post("ORG/api-tokens", json!({ "name": "CI", "scopes": ["monitors:read"] })).await.ok();
    let ci = w.owner.with_token(t["token"].as_str().unwrap());
    ci.get(&path).await.ok();
    ci.patch(&path, json!({ "name": "x" })).await.fails(403, "forbidden");
    ci.get("ORG/incidents").await.fails(403, "forbidden");
    ci.post("/me/password", json!({ "current": PASSWORD, "password": PASSWORD }))
        .await
        .fails(403, "forbidden");
    ci.get("/admin/settings").await.fails(403, "forbidden");
    let list = w.owner.get("ORG/api-tokens").await.ok();
    assert!(!list.to_string().contains(t["token"].as_str().unwrap()));
    w.owner.delete(&format!("ORG/api-tokens/{}", t["api_token"]["id"].as_str().unwrap())).await.ok();
    ci.get(&path).await.fails(401, "unauthenticated");
    // The server's environment is not for organisation administrators.
    let env = json!({ "name": "E", "source": "env", "value": "MONITORLY_SECRET_X" });
    admin.post("ORG/secrets", env.clone()).await.fails(403, "forbidden");
    w.owner.post("ORG/secrets", env).await.ok();
    // A token cannot do more than the person who made it.
    let r = editor.post("ORG/api-tokens", json!({ "name": "x", "scopes": ["secrets:read"] })).await;
    assert!(r.status == 403 || r.status == 422, "{r:?}");
    // Someone who left takes their tokens along.
    let t = admin.post("ORG/api-tokens", json!({ "name": "x", "scopes": ["monitors:read"] })).await.ok();
    let left = admin.with_token(t["token"].as_str().unwrap());
    left.get(&path).await.ok();
    w.owner.delete(&format!("ORG/members/{me}")).await.ok();
    assert!([401, 404].contains(&left.get(&path).await.status));
    w.server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn credentials_never_come_back() {
    let w = world().await;
    let site = Site::start().await;
    let secret = "sk_live_51-very-secret";
    let v = w.owner.post("ORG/secrets", json!({ "name": "API_KEY", "value": secret })).await.ok();
    let sid = v["id"].as_str().unwrap().to_owned();
    let spec = json!({
        "type": "http", "url": format!("{}/{{{{secret:API_KEY}}}}", site.url),
        "headers": [{ "name": "X-Key", "value": "{{secret:API_KEY}}" }],
        "auth": { "kind": "basic", "username": "bob", "password": "pa55-of-bob" },
        // Fails on purpose, so that messages and details mention what was compared.
        "assertions": [{ "source": "body", "op": "contains", "value": "{{secret:API_KEY}}" }],
    });
    let id = w.owner.monitor("Pay", spec, json!({})).await["monitor"]["id"].as_str().unwrap().to_owned();
    w.owner.check_until(&id, "down").await;
    let sent = site.requests.lock().unwrap().last().unwrap().0.clone();
    assert_eq!(sent["x-key"], secret);
    assert!(sent["authorization"].to_str().unwrap().starts_with("Basic "));
    tokio::time::sleep(Duration::from_secs(2)).await;
    for path in LISTS
        .iter()
        .map(|p| format!("ORG{p}"))
        .chain(["", "/results", "/periods", "/locations"].map(|p| format!("ORG/monitors/{id}{p}")))
    {
        let r = w.owner.get(&path).await;
        r.ok();
        assert!(!r.text.contains(secret) && !r.text.contains("pa55-of-bob"), "{path} leaks: {}", r.text);
    }
    // In use, so it cannot vanish; readable only with the password, which leaves a trace.
    w.owner.delete(&format!("ORG/secrets/{sid}")).await.fails(409, "conflict");
    let reveal = format!("ORG/secrets/{sid}/reveal");
    assert_ne!(w.owner.post(&reveal, json!({ "password": "wrong" })).await.status, 200);
    assert_eq!(w.owner.post(&reveal, json!({ "password": PASSWORD })).await.ok()["value"], secret);
    assert!(w.owner.get("ORG/audit-log").await.text.contains("secret.revealed"));
    // The database holds ciphertext only.
    if let Some(path) = w.server.config.database_url.as_deref().unwrap().strip_prefix("sqlite://") {
        let mut raw = std::fs::read(path).unwrap();
        raw.extend(std::fs::read(format!("{path}-wal")).unwrap_or_default());
        for s in [secret, "pa55-of-bob", PASSWORD, w.owner.cookie.as_deref().unwrap()] {
            assert!(!raw.windows(s.len()).any(|x| x == s.as_bytes()), "{s} is stored in plain text");
        }
    }
    w.server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn private_addresses_are_off_limits_by_default() {
    let w = world().await;
    let site = Site::start().await;
    let port = site.url.rsplit(':').next().unwrap().to_owned();
    let test = |url: String| {
        let o = w.owner.clone();
        async move {
            let spec = json!({ "type": "http", "url": url });
            o.post(
                "ORG/monitors/test",
                json!({ "spec": spec, "settings": { "retries": 0, "timeout_ms": 3000 } }),
            )
            .await
        }
    };
    for host in [
        "127.0.0.1",
        "localhost",
        "[::1]",
        "[::ffff:127.0.0.1]",
        "2130706433",
        "0x7f.1",
        "169.254.169.254",
        "10.0.0.1",
        "0.0.0.0",
    ] {
        let r = test(format!("http://{host}:{port}/latest/meta-data")).await;
        if r.status == 200 {
            assert_eq!(r.json()["failure"], "blocked", "{host}: {}", r.text);
        } else {
            r.fails(422, "validation_failed");
        }
    }
    assert_eq!(site.count(), 0);
    // Even an administrator who allows private targets does not get the metadata service.
    let spec = json!({ "type": "http", "url": "http://169.254.169.254/" });
    let r = w
        .owner
        .post(
            "ORG/monitors/test",
            json!({ "spec": spec, "settings": { "allow_private": true, "retries": 0, "timeout_ms": 1000 } }),
        )
        .await
        .ok();
    assert_eq!(r["failure"], "blocked", "{r}");
    // With the instance setting off, nobody can allow it.
    w.owner.patch("/admin/settings", json!({ "allow_private_targets": false })).await.ok();
    w.owner
        .post("ORG/monitors", json!({ "name": "x", "spec": { "type": "http", "url": site.url }, "settings": { "allow_private": true } }))
        .await
        .fails(422, "validation_failed");
    let r = w
        .owner
        .post("ORG/channels/test", json!({ "kind": "webhook", "config": { "url": site.url } }))
        .await
        .ok();
    assert_eq!(r["ok"], false, "{r}");
    assert_eq!(site.count(), 0);
    w.server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn status_pages_from_draft_to_public() {
    let w = world().await;
    let site = Site::start().await;
    let id = w.owner.http_monitor("Checkout", &site.url, json!({})).await;
    w.owner.check_until(&id, "up").await;
    let page = w
        .owner
        .post(
            "ORG/status-pages",
            json!({ "name": "Example status", "slug": "example", "monitor_ids": [&id] }),
        )
        .await
        .ok();
    let pid = page["id"].as_str().unwrap().to_owned();
    let path = format!("ORG/status-pages/{pid}");
    let anyone = User::anonymous(&w.server.url);
    assert_eq!(anyone.get("~/status/example").await.status, 404, "a draft is not public");

    let mut layout = page["draft"].clone();
    let preview = w.owner.post(&format!("{path}/preview"), json!({ "layout": layout })).await;
    preview.ok_text("Checkout");
    // Two editors: the later save must not overwrite the earlier one unseen.
    let base = page["draft_updated_at"].clone();
    let saved = w
        .owner
        .put(&format!("{path}/draft"), json!({ "layout": layout, "base_updated_at": base }))
        .await
        .ok();
    w.owner
        .put(&format!("{path}/draft"), json!({ "layout": layout, "base_updated_at": base }))
        .await
        .fails(409, "conflict");
    w.owner.post(&format!("{path}/publish"), json!({ "note": "First" })).await.ok();
    let public = anyone.get("~/status/example").await;
    public.ok_text("Checkout");
    assert!(public.headers["content-security-policy"].to_str().unwrap().contains("default-src 'none'"));
    assert!(!public.text.contains(&site.url), "targets are not public");
    assert!(!public.text.contains(&w.owner.org));
    let s = anyone.get("~/status/example/summary.json").await.ok();
    assert!(!s.to_string().contains("127.0.0.1"), "{s}");
    assert!(anyone.get("~/status/example/feed.atom").await.text.contains("<feed"));
    assert!(anyone.get(&format!("~/status/example/badge.svg?monitor={id}")).await.text.starts_with("<svg"));

    // Edits stay private until published, and old versions can be brought back.
    layout["settings"]["title"] = "Changed".into();
    w.owner
        .put(
            &format!("{path}/draft"),
            json!({ "layout": layout, "base_updated_at": saved["draft_updated_at"] }),
        )
        .await
        .ok();
    assert_eq!(w.owner.get(&path).await.ok()["has_unpublished_changes"], true);
    w.owner.post(&format!("{path}/publish"), json!({ "note": "Second" })).await.ok();
    let v = w.owner.get(&format!("{path}/versions")).await.ok();
    assert_eq!(v["data"].as_array().unwrap().len(), 2, "{v}");
    w.owner.post(&format!("{path}/versions/1/restore"), json!({})).await.ok();

    // An incident appears at once.
    let i = w
        .owner
        .post(
            "ORG/incidents",
            json!({ "title": "Payments <b>fail</b>", "status": "investigating", "severity": "major", "message": "We are <script>alert(1)</script> looking",
                    "monitor_ids": [&id], "status_page_ids": [&pid], "notify_subscribers": false }),
        )
        .await
        .ok();
    eventually("the incident is public", 15, || async {
        anyone.get("~/status/example").await.text.contains("Payments")
    })
    .await;
    let html = anyone.get("~/status/example").await.text;
    assert!(!html.contains("<b>fail") && !html.contains("<script>alert"));
    w.owner
        .post(&format!("ORG/incidents/{}/updates", i["id"].as_str().unwrap()), json!({ "status": "resolved", "message": "internal: bad deploy", "public": false, "notify_subscribers": false }))
        .await
        .ok();
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(!anyone.get("~/status/example").await.text.contains("bad deploy"));

    // Password protection covers every representation of the page.
    w.owner.patch(&path, json!({ "access": "password", "password": "let me in" })).await.ok();
    for p in ["", "/summary.json", "/feed.atom", "/badge.svg"] {
        let r = anyone.get(&format!("~/status/example{p}")).await;
        assert!(
            !r.text.contains("Checkout") && r.status != 200 || p.is_empty() && !r.text.contains("Checkout"),
            "{p}: {r:?}"
        );
    }
    let form = |pw: &'static str| {
        anyone
            .request(reqwest::Method::POST, "~/status/example/unlock")
            .header("content-type", "application/x-www-form-urlencoded")
            .body(format!("password={}", pw.replace(' ', "+")))
    };
    assert_eq!(anyone.send(form("nope")).await.status, 401);
    let r = anyone.send(form("let me in")).await;
    assert_eq!(r.status, 303, "{r:?}");
    let cookie = r.headers["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_owned();
    let open =
        anyone.send(anyone.request(reqwest::Method::GET, "~/status/example").header("cookie", &cookie)).await;
    open.ok_text("Checkout");
    // A new password locks everybody out again.
    w.owner.patch(&path, json!({ "password": "another one" })).await.ok();
    let r =
        anyone.send(anyone.request(reqwest::Method::GET, "~/status/example").header("cookie", &cookie)).await;
    assert!(!r.text.contains("Checkout"));
    w.owner.patch(&path, json!({ "access": "private" })).await.ok();
    assert!(!anyone.get("~/status/example").await.text.contains("Checkout"));
    w.owner.get("~/status/example").await.ok_text("Checkout");

    // Unproven domains are neither served nor given a certificate.
    w.owner.patch(&path, json!({ "access": "public", "custom_domain": "status.example.org" })).await.ok();
    let ask = |d: &'static str| anyone.get(d);
    assert_ne!(ask("/tls/ask?domain=status.example.org").await.status, 200);
    let r =
        anyone.send(anyone.request(reqwest::Method::GET, "~/").header("host", "status.example.org")).await;
    assert!(!r.text.contains("Checkout"));
    w.server.stop().await;
}

trait Html {
    fn ok_text(&self, part: &str);
}
impl Html for Reply {
    #[track_caller]
    fn ok_text(&self, part: &str) {
        assert_eq!(self.status, 200, "{}", self.text);
        assert!(self.text.contains(part), "`{part}` is missing");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn automations_react_to_events_and_webhooks() {
    let w = world().await;
    let (site, sink) = (Site::start().await, Site::start().await);
    let id = w.owner.http_monitor("Shop", &site.url, json!({})).await;
    w.owner.post("ORG/secrets", json!({ "name": "HOOK", "value": "hook-token-123" })).await.ok();
    let http = |auth: &str| {
        json!({ "kind": "http", "method": "POST", "url": sink.url,
        "headers": [{ "name": "Authorization", "value": auth }],
        "body": "{\"what\":\"{{event.title}}\",\"x\":\"{{event.data.x}}\"}", "allow_private": true })
    };
    let make = |trigger: Value, auth: &str| json!({ "name": "Restart", "config": { "trigger": trigger, "actions": [http(auth)] } });
    let r = w.owner.post("ORG/automations", make(json!({ "kind": "webhook" }), "Bearer plain")).await;
    r.fails(422, "validation_failed");
    let event = json!({ "kind": "event", "events": ["monitor.down"] });
    let a = w.owner.post("ORG/automations", make(event, "Bearer {{secret:HOOK}}")).await.ok();
    site.set(500);
    w.owner.check_until(&id, "down").await;
    eventually("the automation ran", 20, || async { sink.count() == 1 }).await;
    assert_eq!(sink.received()[0]["what"], "Shop is down");
    assert_eq!(sink.requests.lock().unwrap()[0].0["authorization"], "Bearer hook-token-123");
    let runs_path = format!("ORG/automations/{}/runs", a["automation"]["id"].as_str().unwrap());
    eventually("the run is recorded", 10, || async {
        w.owner.get(&runs_path).await.ok()["data"].as_array().unwrap().len() == 1
    })
    .await;
    let runs = w.owner.get(&runs_path).await;
    assert_eq!(runs.json()["data"][0]["success"], true, "{}", runs.text);
    assert!(!runs.text.contains("hook-token-123"));

    let h = w
        .owner
        .post("ORG/automations", make(json!({ "kind": "webhook" }), "Bearer {{secret:HOOK}}"))
        .await
        .ok();
    let hook = h["webhook_url"].as_str().unwrap().replace("https://monitor.example.com/api/v1", "");
    let anyone = User::anonymous(&w.server.url);
    // Quotes in foreign data must not break out of the JSON template.
    anyone.post(&hook, json!({ "x": "a\",\"admin\":\"yes" })).await.ok();
    eventually("the webhook ran", 20, || async { sink.count() == 2 }).await;
    let got = sink.received().remove(1);
    assert_eq!(got["x"], "a\",\"admin\":\"yes");
    assert!(got["admin"].is_null());
    assert_eq!(anyone.post("/hooks/mah_wrong", json!({})).await.status, 404);
    w.server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn exports_and_analytics_agree() {
    let w = world().await;
    let site = Site::start().await;
    let id = w.owner.http_monitor("=cmd|'/c calc'!A1", &site.url, json!({})).await;
    for s in [200, 500, 200] {
        site.set(s);
        w.owner.check_until(&id, if s == 200 { "up" } else { "down" }).await;
    }
    tokio::time::sleep(Duration::from_secs(3)).await;
    let raw =
        w.owner.get(&format!("ORG/monitors/{id}/results")).await.ok()["data"].as_array().unwrap().clone();
    let stored = raw.len();
    let failed = raw.iter().filter(|r| r["status"] == "down").count() as i64;
    assert!(stored >= 3 && failed >= 1);
    let a = w.owner.get("ORG/analytics").await.ok();
    assert_eq!(
        (a["total"]["failures"].as_i64(), a["total"]["outages"].as_i64()),
        (Some(failed), Some(1)),
        "{a}"
    );
    assert_eq!(
        a["incidents_by_day"].as_array().unwrap().iter().map(|d| d["count"].as_i64().unwrap()).sum::<i64>(),
        1
    );
    let csv = w.owner.get("ORG/analytics/export?format=csv&dataset=summary").await;
    assert!(csv.headers["content-type"].to_str().unwrap().starts_with("text/csv"));
    assert!(csv.text.contains("'=cmd|"), "formulas are defused: {}", csv.text);
    let results = w.owner.get("ORG/analytics/export?format=json&dataset=results").await;
    assert_eq!(results.ok().as_array().unwrap().len(), stored, "{}", results.text);
    let rows = w.owner.get("ORG/analytics/export?format=csv&dataset=results").await.text;
    assert_eq!(rows.trim().lines().count(), stored + 1, "{rows}");
    w.server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn invalid_input_is_explained() {
    let w = world().await;
    let bad = |spec: Value, settings: Value| {
        let o = w.owner.clone();
        async move { o.post("ORG/monitors", json!({ "name": "x", "spec": spec, "settings": settings })).await }
    };
    bad(json!({ "type": "http", "url": "ftp://x" }), json!({})).await.fails(422, "validation_failed");
    bad(json!({ "type": "http", "url": "https://example.com" }), json!({ "interval_secs": 1 }))
        .await
        .fails(422, "validation_failed");
    bad(json!({ "type": "process", "name": "x" }), json!({})).await.fails(422, "validation_failed");
    bad(json!({ "type": "nonsense" }), json!({})).await.fails(400, "bad_request");
    w.owner.get("ORG/monitors/mon_missing").await.fails(404, "not_found");
    w.owner.get("/no/such/route").await.fails(404, "not_found");
    let r = w
        .owner
        .send(
            w.owner
                .request(reqwest::Method::POST, "ORG/monitors")
                .header("content-type", "application/json")
                .body("{"),
        )
        .await;
    r.fails(400, "bad_request");
    let h = User::anonymous(&w.server.url).get("~/healthz").await;
    assert_eq!(h.status, 200);
    assert_eq!(h.headers["x-content-type-options"], "nosniff");
    // Paging reaches everything exactly once.
    for i in 0..5 {
        w.owner.post("ORG/monitors", json!({ "name": format!("M{i}"), "spec": { "type": "http", "url": "https://example.com" }, "enabled": false })).await.ok();
    }
    let (mut seen, mut next) = (vec![], String::new());
    loop {
        let p = w.owner.get(&format!("ORG/monitors?limit=2{next}")).await.ok();
        seen.extend(p["data"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap().to_owned()));
        match p["next_cursor"].as_str() {
            Some(c) => next = format!("&cursor={c}"),
            None => break,
        }
    }
    assert_eq!(seen, ["M0", "M1", "M2", "M3", "M4"]);
    w.server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_backup_restores_into_another_installation() {
    use monitorly_db::{Db, PoolConfig};
    let w = world().await;
    let site = Site::start().await;
    let spec = json!({ "type": "http", "url": site.url, "auth": { "kind": "bearer", "token": "kept-in-the-vault" } });
    let id = w.owner.monitor("Shop", spec, json!({})).await["monitor"]["id"].as_str().unwrap().to_owned();
    w.owner.check_until(&id, "up").await;
    // Taken while the server is running.
    tokio::time::sleep(Duration::from_secs(2)).await;
    let db =
        Db::connect(w.server.config.database_url.as_ref().unwrap(), PoolConfig::default()).await.unwrap();
    let mut file = vec![];
    db.backup(&mut file, true).await.unwrap();
    db.close().await;
    w.server.stop().await;

    // Always into SQLite: with another engine under test this is also a migration between engines.
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}/new.db", dir.path().display().to_string().replace('\\', "/"));
    let new = Db::open(&url, PoolConfig::default()).await.unwrap();
    new.restore(&file[..]).await.unwrap();
    new.close().await;
    std::fs::copy(w.dir.path().join("master.key"), dir.path().join("master.key")).unwrap();
    let server = Instance::start(config(dir.path(), Some(url))).await;
    wait_ready(&server.url).await;
    let owner = User::login(&server.url, "owner@example.com", PASSWORD).await;
    assert_eq!(owner.org, w.owner.org);
    owner.check_until(&id, "up").await;
    assert_eq!(site.requests.lock().unwrap().last().unwrap().0["authorization"], "Bearer kept-in-the-vault");
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn themes_are_checked_and_can_be_the_default() {
    let w = world().await;
    let make = |theme: Value| json!({ "name": "Night", "theme": theme });
    let e = w.owner.post("ORG/themes", make(json!({ "colors": { "accent": "red;}body{" } }))).await;
    assert!(e.fails(422, "validation_failed")["error"]["fields"]["theme.colors.accent"].is_string());
    w.owner.post("ORG/themes", make(json!({ "radius": 99 }))).await.fails(422, "validation_failed");
    w.owner.post("ORG/themes", json!({ "name": "x" })).await.fails(422, "validation_failed");

    let t = w.owner.post("ORG/themes", make(json!({ "colors": { "accent": "#aa3300" } }))).await.ok();
    assert_eq!(t["theme"]["colors"]["accent"], "#aa3300");
    assert!(t["theme"]["colors_dark"]["accent"].is_string(), "missing parts get their default");
    let id = t["id"].as_str().unwrap();
    let path = format!("ORG/themes/{id}");

    let default = |v: &str| json!({ "settings": { "dashboard_theme": v } });
    w.owner.patch("ORG", default("thm_missing")).await.fails(422, "validation_failed");
    w.owner.patch("ORG", default("preset:graphite")).await.ok();
    assert_eq!(w.owner.patch("ORG", default(id)).await.ok()["settings"]["dashboard_theme"], id);
    w.owner.delete(&path).await.fails(409, "conflict");
    w.owner.patch("ORG", default("")).await.ok();
    assert_eq!(w.owner.delete(&path).await.status, 204);
    w.owner.get(&path).await.fails(404, "not_found");
    w.server.stop().await;
}
