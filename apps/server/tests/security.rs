//! Attacks from inside: members, agents and tokens that try to get more than they were given.

mod common;

use std::time::Duration;

use common::*;
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

#[tokio::test(flavor = "multi_thread")]
async fn a_stored_secret_cannot_be_sent_to_a_new_address() {
    let w = world().await;
    let editor = member(&w.owner, "editor@example.com", "editor").await;
    let mask = "••••••••";
    for (kind, config, moved) in [
        (
            "ntfy",
            json!({ "server_url": "https://ntfy.example.com", "topic": "t", "token": "tk_1234567" }),
            "server_url",
        ),
        (
            "gotify",
            json!({ "server_url": "https://gotify.example.com", "token": "tk_1234567" }),
            "server_url",
        ),
        ("webhook", json!({ "url": "https://hook.example.com", "authorization": "Bearer 1234567" }), "url"),
        ("http", json!({ "url": "https://hook.example.com", "headers": "X-Key: 1234567" }), "url"),
    ] {
        let c =
            w.owner.post("ORG/channels", json!({ "name": kind, "kind": kind, "config": config })).await.ok();
        assert!(!c.to_string().contains("1234567"), "{c}");
        let path = format!("ORG/channels/{}", c["id"].as_str().unwrap());
        let mut config = c["config"].clone();
        assert!(config.to_string().contains(mask), "{config}");
        // Everything else may change while the secret stays masked.
        editor.patch(&path, json!({ "name": "Renamed", "config": config })).await.ok();
        config[moved] = "https://evil.example".into();
        editor.patch(&path, json!({ "config": config })).await.fails(422, "validation_failed");
        // Leaving the address out would fall back to a public default.
        config.as_object_mut().unwrap().remove(moved);
        editor.patch(&path, json!({ "config": config })).await.fails(422, "validation_failed");
    }
    w.server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn editors_cannot_reach_the_private_network() {
    let w = world().await;
    let site = Site::start().await;
    let editor = member(&w.owner, "editor@example.com", "editor").await;
    let config = json!({ "url": site.url });
    let r = editor.post("ORG/channels/test", json!({ "kind": "webhook", "config": config })).await.ok();
    assert_eq!(r["ok"], false, "{r}");
    editor
        .post("ORG/channels/test", json!({ "kind": "webhook", "config": config, "allow_private": true }))
        .await
        .fails(403, "forbidden");
    let open = json!({ "name": "Inner", "kind": "webhook", "config": config, "allow_private": true });
    editor.post("ORG/channels", open.clone()).await.fails(403, "forbidden");
    assert_eq!(site.count(), 0);

    let c = w.owner.post("ORG/channels", open).await.ok();
    let path = format!("ORG/channels/{}", c["id"].as_str().unwrap());
    // An editor may use and pause what an administrator approved, but not redirect it.
    assert_eq!(editor.post(&format!("{path}/test"), json!({})).await.ok()["ok"], true);
    assert_eq!(site.count(), 1);
    editor.patch(&path, json!({ "enabled": false })).await.ok();
    editor.patch(&path, json!({ "config": { "url": "http://10.0.0.1/" } })).await.fails(403, "forbidden");
    let own = editor
        .post(
            "ORG/channels",
            json!({ "name": "Own", "kind": "webhook", "config": { "url": "https://example.com" } }),
        )
        .await
        .ok();
    let own = format!("ORG/channels/{}", own["id"].as_str().unwrap());
    editor.patch(&own, json!({ "allow_private": true })).await.fails(403, "forbidden");

    let automation = |private: bool| {
        json!({ "name": "Call", "config": { "trigger": { "kind": "webhook" }, "actions": [
            { "kind": "http", "method": "POST", "url": site.url, "headers": [], "body": "{}", "allow_private": private }
        ] } })
    };
    editor.post("ORG/automations", automation(true)).await.fails(403, "forbidden");
    let a = editor.post("ORG/automations", automation(false)).await.ok();
    let path = format!("ORG/automations/{}", a["automation"]["id"].as_str().unwrap());
    editor.post(&format!("{path}/run"), json!({})).await.ok();
    eventually("the run failed", 20, || async {
        w.owner.get(&format!("{path}/runs")).await.ok()["data"][0]["success"] == false
    })
    .await;
    assert_eq!(site.count(), 1);
    w.owner.patch(&path, automation(true)).await.ok();
    editor.patch(&path, automation(false)).await.fails(403, "forbidden");
    w.server.stop().await;
}

/// Returns its input, so a test can see what reached the plugin.
const ECHO: &str = r#"(module
    (memory (export "memory") 2)
    (func (export "monitorly_alloc") (param i32) (result i32) (i32.const 32768))
    (func (export "monitorly_call") (param $p i32) (param $n i32) (result i64)
        (i64.store (i32.const 32760) (i64.const 0x3a226b6f227b2020)) ;; two blanks, then {"ok":
        (i32.store8 (i32.add (local.get $p) (local.get $n)) (i32.const 125))
        (i64.or (i64.shl (i64.const 32760) (i64.const 32))
                (i64.extend_i32_u (i32.add (local.get $n) (i32.const 9))))))"#;

#[tokio::test(flavor = "multi_thread")]
async fn plugin_credentials_are_kept_in_the_vault() {
    let w = world().await;
    let schema = json!({ "type": "object", "required": ["token"], "properties": {
        "name": { "type": "string" }, "token": { "type": "string", "format": "password" } } });
    let manifest = json!({
        "id": "test.echo", "name": "Echo", "version": "1.0.0", "api_version": 1, "min_monitorly": "*",
        "description": "d", "author": "a",
        "capabilities": [
            { "type": "action", "id": "run", "name": "Run", "input_schema": schema },
            { "type": "monitor", "name": "Echo", "config_schema": schema },
        ],
    });
    let package = monitorly_plugins::Package::build(
        &monitorly_plugins::PackageContents {
            manifest: manifest.to_string().into_bytes(),
            wasm: wat::parse_str(ECHO).unwrap(),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let mut form = b"--x\r\nContent-Disposition: form-data; name=\"file\"; filename=\"e\"\r\n\r\n".to_vec();
    form.extend(package);
    form.extend(b"\r\n--x--\r\n");
    let r = w
        .owner
        .request(reqwest::Method::POST, "/plugins/inspect")
        .header("content-type", "multipart/form-data; boundary=x")
        .body(form);
    let up = w.owner.send(r).await.ok();
    w.owner.post("/plugins/install", json!({ "upload_id": up["upload_id"] })).await.ok();

    let secret = "plugin-pa55word";
    let spec =
        json!({ "type": "plugin", "plugin_id": "test.echo", "config": { "name": "n", "token": secret } });
    let m = w.owner.monitor("Echo", spec, json!({})).await;
    let id = m["monitor"]["id"].as_str().unwrap();
    let stored = m["monitor"]["spec"]["config"]["token"].as_str().unwrap().to_owned();
    assert_eq!(stored, format!("{{{{secret:monitor.{id}.token}}}}"));
    // Saving what was read keeps the credential.
    let r = w.owner.patch(&format!("ORG/monitors/{id}"), json!({ "spec": m["monitor"]["spec"] })).await.ok();
    assert_eq!(r["spec"]["config"]["token"], stored);
    assert!(w.owner.get("ORG/secrets").await.text.contains(&format!("monitor.{id}.token")));

    let automation = |token: &str| {
        json!({ "name": "Echo", "config": { "trigger": { "kind": "webhook" }, "actions": [
            { "kind": "plugin", "plugin_id": "test.echo", "action": "run", "input": { "name": "seen", "token": token } }
        ] } })
    };
    w.owner.post("ORG/automations", automation(secret)).await.fails(422, "validation_failed");
    w.owner.post("ORG/secrets", json!({ "name": "ECHO", "value": secret })).await.ok();
    let a = w.owner.post("ORG/automations", automation("{{secret:ECHO}}")).await.ok();
    let path = format!("ORG/automations/{}", a["automation"]["id"].as_str().unwrap());
    w.owner.post(&format!("{path}/run"), json!({})).await.ok();
    eventually("the action ran", 20, || async {
        w.owner.get(&format!("{path}/runs")).await.ok()["data"][0]["success"] == true
    })
    .await;
    let runs = w.owner.get(&format!("{path}/runs")).await.text;
    // The mask shows that the plugin was given the value and not the reference.
    assert!(runs.contains("seen") && runs.contains("••••") && !runs.contains("secret:ECHO"), "{runs}");
    for path in ["ORG/monitors", "ORG/automations", "ORG/audit-log", "ORG/events", &format!("{path}/runs")] {
        assert!(!w.owner.get(path).await.text.contains(secret), "{path}");
    }
    w.server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn small_layouts_cannot_make_huge_pages() {
    let w = world().await;
    let site = Site::start().await;
    let id = w.owner.http_monitor("Shop", &site.url, json!({})).await;
    let p = w.owner.post("ORG/status-pages", json!({ "name": "Status", "slug": "status" })).await.ok();
    let path = format!("ORG/status-pages/{}/preview", p["id"].as_str().unwrap());
    let layout = |rows: usize| {
        let monitors = vec![json!({ "id": id }); rows];
        json!({ "layout": { "sections": [{ "columns": [{ "blocks": [
            { "type": "monitor_list", "props": { "monitors": monitors, "days": 365 } }
        ] }] }] } })
    };
    let r = w.owner.post(&path, layout(1000)).await;
    assert_eq!(r.status, 200, "{}", r.text);
    assert!(r.text.len() < 40_000_000, "{}", r.text.len());
    w.owner.post(&path, layout(1001)).await.fails(422, "validation_failed");
    w.server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn two_owners_cannot_remove_each_other() {
    let w = world().await;
    let boss = w.owner.get("/me").await.ok()["user"]["id"].as_str().unwrap().to_owned();
    let other = member(&w.owner, "second@example.com", "admin").await;
    let second = other.get("/me").await.ok()["user"]["id"].as_str().unwrap().to_owned();
    for _ in 0..5 {
        // Whoever is left makes the other one an owner again.
        for u in [&w.owner, &other] {
            for id in [&boss, &second] {
                u.patch(&format!("ORG/members/{id}"), json!({ "role": "owner" })).await;
            }
        }
        let (a, b) = (format!("ORG/members/{second}"), format!("ORG/members/{boss}"));
        let down = json!({ "role": "admin" });
        tokio::join!(w.owner.patch(&a, down.clone()), other.patch(&b, down.clone()));
        let members = w.owner.get("ORG/members").await.ok();
        let owners = members["data"].as_array().unwrap().iter().filter(|m| m["role"] == "owner").count();
        assert!(owners >= 1, "{members}");
    }
    w.server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_narrow_token_sees_only_its_part() {
    let w = world().await;
    let site = Site::start().await;
    let id = w.owner.http_monitor("Shop", &site.url, json!({})).await;
    w.owner.post("ORG/agents", json!({ "name": "Paris", "location": "Paris" })).await.ok();
    w.owner
        .post("ORG/incidents", json!({ "title": "Private matter", "message": "m", "severity": "minor" }))
        .await
        .ok();
    let full = w.owner.get("ORG/overview").await.ok();
    assert_eq!(
        (full["agents"][0]["name"].as_str(), full["active_incidents"].as_array().unwrap().len()),
        (Some("Paris"), 1)
    );
    let t = w.owner.post("ORG/api-tokens", json!({ "name": "CI", "scopes": ["monitors:read"] })).await.ok();
    let token = t["token"].as_str().unwrap();
    let narrow = w.owner.with_token(token).get("ORG/overview").await.ok();
    assert_eq!(narrow["monitors"][0]["id"], id);
    assert_eq!((&narrow["agents"], &narrow["active_incidents"]), (&json!([]), &json!([])));

    let url = format!("ws://{}/api/v1/live?org={}", w.server.address, w.owner.org);
    let mut r = url.into_client_request().unwrap();
    r.headers_mut().insert("authorization", format!("Bearer {token}").parse().unwrap());
    let (mut ws, _) = tokio_tungstenite::connect_async(r).await.unwrap();
    w.owner.post("ORG/agents", json!({ "name": "Rome", "location": "Rome" })).await.ok();
    w.owner.patch(&format!("ORG/monitors/{id}"), json!({ "description": "d" })).await.ok();
    let seen: Value = tokio::time::timeout(Duration::from_secs(15), async {
        while let Some(Ok(m)) = ws.next().await {
            let Ok(v) = serde_json::from_str::<Value>(m.to_text().unwrap_or_default()) else { continue };
            assert_ne!(v["collection"], "agents", "{v}");
            if v["collection"] == "monitors" {
                return v;
            }
        }
        Value::Null
    })
    .await
    .unwrap();
    assert_eq!(seen["id"], id);
    // Absurd ranges are refused rather than overflowing.
    for q in ["from=-9223372036854775808", "to=-9223372036854775808", "from=1&to=9223372036854775807"] {
        for path in [format!("ORG/monitors/{id}/series?{q}"), format!("ORG/analytics?{q}")] {
            let r = w.owner.get(&path).await;
            assert!(r.status == 200 || r.status == 422, "{path}: {}", r.text);
        }
    }
    w.server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn failed_sign_ins_reveal_nothing() {
    let w = world().await;
    let anyone = User::anonymous(&w.server.url);
    let mut codes = vec![];
    for email in ["owner@example.com", "ghost@example.com"] {
        let mut seen = vec![];
        while seen.len() < 11 {
            let r = anyone.post("/auth/login", json!({ "email": email, "password": "wrong wrong" })).await;
            if r.status == 429 {
                // The limit for one client address, whatever the account.
                tokio::time::sleep(Duration::from_secs(4)).await;
                continue;
            }
            seen.push(r.json()["error"]["code"].clone());
        }
        codes.push(seen[seen.len() - 1].clone());
    }
    assert_eq!(codes, ["locked", "locked"]);
    w.server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn odd_requests_get_proper_answers() {
    let w = world().await;
    let site = Site::start().await;
    let shop = w.owner.http_monitor("Shop", &site.url, json!({})).await;
    w.owner.patch(&format!("ORG/monitors/{shop}"), json!({ "tags": ["production", "a_b"] })).await.ok();
    let ids =
        |r: Reply| r.ok()["data"].as_array().unwrap().iter().map(|m| m["id"].clone()).collect::<Vec<_>>();
    for (query, hits) in [
        ("q=sho", 1),
        ("q=127.0.0", 1),
        ("q=PROD", 1),
        ("q=headers", 0),
        ("tag=production", 1),
        ("tag=a_b", 1),
        ("tag=pro%25", 0),
        ("tag=a.b", 0),
        ("tag=aXb", 0),
    ] {
        assert_eq!(ids(w.owner.get(&format!("ORG/monitors?{query}")).await).len(), hits, "{query}");
    }

    let window = json!({ "title": "x", "starts_at": i64::MIN, "ends_at": i64::MAX, "monitor_ids": [shop] });
    w.owner.post("ORG/maintenance", window).await.fails(422, "validation_failed");
    let p = w.owner.post("ORG/status-pages", json!({ "name": "S", "slug": "odd" })).await.ok();
    let page = format!("ORG/status-pages/{}", p["id"].as_str().unwrap());
    let draft = json!({ "layout": { "sections": [] }, "base_updated_at": i64::MAX });
    w.owner.put(&format!("{page}/draft"), draft).await.fails(409, "conflict");

    w.owner.get(&format!("{page}/versions/abc")).await.fails(400, "bad_request");
    w.owner.post("ORG/assets", json!({})).await.fails(400, "bad_request");
    w.owner.put("ORG/monitors", json!({})).await.fails(405, "method_not_allowed");
    let r = w.owner.post(&format!("{page}/preview"), json!({ "layout": "x".repeat(20_000_000) })).await;
    r.fails(413, "payload_too_large");

    // The measured run time of a job is part of its history.
    let m = w
        .owner
        .monitor("Job", json!({ "type": "heartbeat", "interval_secs": 3600, "grace_secs": 60 }), json!({}))
        .await;
    let id = m["monitor"]["id"].as_str().unwrap();
    let job = User::anonymous(&w.server.url)
        .with_token(m["heartbeat_token"].as_str().unwrap_or_else(|| panic!("{m}")));
    job.get(&format!("/heartbeat/{id}/start")).await.ok();
    tokio::time::sleep(Duration::from_millis(300)).await;
    job.get(&format!("/heartbeat/{id}/success")).await.ok();
    let h = w.owner.get(&format!("ORG/monitors/{id}/heartbeats")).await.ok();
    assert!(h["data"][0]["duration_ms"].as_i64().is_some_and(|d| (300..5000).contains(&d)), "{h}");
    w.server.stop().await;
}
