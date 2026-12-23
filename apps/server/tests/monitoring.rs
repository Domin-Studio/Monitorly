//! Outages, alerts, heartbeats, agents and restarts, seen from outside.

mod common;

use std::{sync::Arc, time::Duration};

use common::*;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

async fn webhook(owner: &User, sink: &Site, events: Option<Value>) -> String {
    let c = owner
        .post(
            "ORG/channels",
            json!({ "name": "Ops", "kind": "webhook", "config": { "url": sink.url, "signing_secret": "whsec-very-secret" }, "enabled": true, "allow_private": true }),
        )
        .await
        .ok();
    let id = c["id"].as_str().unwrap().to_owned();
    let mut config = json!({ "steps": [{ "delay_secs": 0, "channel_ids": [&id] }] });
    if let Some(e) = events {
        config["events"] = e;
    }
    owner.post("ORG/rules", json!({ "name": "Everything", "enabled": true, "config": config })).await.ok();
    id
}

fn kinds(sink: &Site) -> Vec<String> {
    sink.received().iter().map(|b| b["kind"].as_str().unwrap_or("?").to_owned()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_outage_opens_an_incident_alerts_and_recovers() {
    let w = world().await;
    let (site, sink) = (Site::start().await, Site::start().await);
    webhook(&w.owner, &sink, None).await;
    let id = w.owner.http_monitor("Shop", &site.url, json!({})).await;
    w.owner.check_until(&id, "up").await;
    assert_eq!(sink.count(), 0, "the first success is not news");

    site.set(500);
    w.owner.check_until(&id, "down").await;
    eventually("the alert arrives", 20, || async { sink.count() == 1 }).await;
    let alert = sink.received().remove(0);
    assert_eq!(alert["kind"], "monitor.down");
    assert_eq!(alert["monitor"]["name"], "Shop");
    let headers = sink.requests.lock().unwrap()[0].0.clone();
    assert!(headers.contains_key("x-monitorly-signature"));

    let open = w.owner.get("ORG/incidents?state=open").await.ok();
    assert_eq!(open["data"].as_array().unwrap().len(), 1, "{open}");
    assert_eq!(open["data"][0]["monitor_ids"], json!([id]));

    // A continuing outage is one problem, not one per check.
    for _ in 0..3 {
        w.owner.check_until(&id, "down").await;
    }
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(kinds(&sink), ["monitor.down"]);

    site.set(200);
    w.owner.check_until(&id, "up").await;
    eventually("the recovery arrives", 20, || async { sink.count() == 2 }).await;
    assert_eq!(kinds(&sink), ["monitor.down", "monitor.up"]);
    eventually("the incident is resolved", 20, || async {
        w.owner.get("ORG/incidents?state=open").await.ok()["data"].as_array().unwrap().is_empty()
    })
    .await;

    eventually("history is stored", 20, || async {
        let p = w.owner.get(&format!("ORG/monitors/{id}/periods")).await.ok();
        p["data"].as_array().unwrap().len() >= 3
    })
    .await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let results = w.owner.get(&format!("ORG/monitors/{id}/results")).await.ok();
    let results = results["data"].as_array().unwrap().len();
    assert!(results >= 6);
    let periods = w.owner.get(&format!("ORG/monitors/{id}/periods")).await.ok();
    let states: Vec<_> = periods["data"].as_array().unwrap().iter().map(|p| p["status"].clone()).collect();
    assert_eq!(states[..3], [json!("up"), json!("down"), json!("up")]);
    let uptime = w.owner.get(&format!("ORG/monitors/{id}/uptime")).await.ok();
    assert_eq!(uptime["1"]["outages"], 1);
    assert_eq!(uptime["1"]["checks"], results);
    assert!(uptime["1"]["downtime_ms"].as_i64().unwrap() >= 2000);
    w.server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failing_webhook_is_retried_and_reported() {
    let w = world().await;
    let (site, sink) = (Site::start().await, Site::start().await);
    webhook(&w.owner, &sink, None).await;
    sink.set(503);
    let id = w.owner.http_monitor("Shop", &site.url, json!({})).await;
    site.set(500);
    w.owner.check_until(&id, "down").await;
    let delivery = || async { w.owner.get("ORG/deliveries").await.ok()["data"][0].clone() };
    eventually("the failure is recorded", 20, || async { delivery().await["attempts"] == 1 }).await;
    let d = delivery().await;
    assert_eq!(d["status"], "pending");
    assert!(d["last_error"].as_str().unwrap().contains("503"), "{d}");
    assert!(!d.to_string().contains("whsec"));

    // A permanent refusal is not repeated for ever, and can be sent again by hand.
    sink.set(200);
    let sent = sink.count();
    // Not due yet: the retry waits.
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(sink.count(), sent);
    // The recovery makes the undelivered alert pointless: nobody hears about either.
    site.set(200);
    w.owner.check_until(&id, "up").await;
    eventually("the alert is dropped", 10, || async { delivery().await["status"] == "cancelled" }).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(sink.count(), sent);
    let retried =
        w.owner.post(&format!("ORG/deliveries/{}/retry", d["id"].as_str().unwrap()), json!({})).await;
    retried.ok();
    eventually("the manual retry arrives", 10, || async { sink.count() == sent + 1 }).await;
    w.server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn recovery_during_a_slow_send_is_still_announced() {
    let w = world().await;
    let site = Site::start().await;
    // Answers the first alert slowly.
    let seen: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
    let log = seen.clone();
    let slow = axum::Router::new().fallback(move |body: String| {
        let log = log.clone();
        async move {
            let v: Value = serde_json::from_str(&body).unwrap();
            log.lock().unwrap().push(v["kind"].as_str().unwrap().to_owned());
            tokio::time::sleep(Duration::from_secs(4)).await;
        }
    });
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let sink = Site { url: format!("http://{}", l.local_addr().unwrap()), ..Site::start().await };
    tokio::spawn(async move { axum::serve(l, slow).await });
    webhook(&w.owner, &sink, None).await;
    let id = w.owner.http_monitor("Shop", &site.url, json!({})).await;
    site.set(500);
    w.owner.check_until(&id, "down").await;
    eventually("sending has begun", 10, || async { seen.lock().unwrap().len() == 1 }).await;
    site.set(200);
    w.owner.check_until(&id, "up").await;
    eventually("the recovery follows", 20, || async { seen.lock().unwrap().len() == 2 }).await;
    assert_eq!(*seen.lock().unwrap(), ["monitor.down", "monitor.up"]);
    w.server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failing_dependency_silences_its_dependants() {
    let w = world().await;
    let (router, app, sink) = (Site::start().await, Site::start().await, Site::start().await);
    webhook(&w.owner, &sink, None).await;
    let parent = w.owner.http_monitor("Router", &router.url, json!({})).await;
    let child = w.owner.http_monitor("App", &app.url, json!({ "depends_on": [&parent] })).await;
    w.owner.check_until(&parent, "up").await;
    w.owner.check_until(&child, "up").await;
    router.set(500);
    app.set(500);
    // Only the dependant is checked; the server looks at its dependency by itself.
    w.owner.check_until(&child, "down").await;
    eventually("the parent is down too", 20, || async { w.owner.status(&parent).await == "down" }).await;
    eventually("one alert", 20, || async { sink.count() >= 1 }).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let names: Vec<_> = sink.received().iter().map(|b| b["monitor"]["name"].clone()).collect();
    assert_eq!(names, ["Router"]);

    // The router is back but the app is not: now it is the app's own problem.
    router.set(200);
    w.owner.check_until(&parent, "up").await;
    w.owner.post(&format!("ORG/monitors/{child}/check"), json!({})).await.ok();
    eventually("the app is reported", 20, || async {
        sink.received().iter().any(|b| b["monitor"]["name"] == "App" && b["kind"] == "monitor.down")
    })
    .await;
    w.server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn maintenance_hides_failures_and_alerts() {
    let w = world().await;
    let (site, sink) = (Site::start().await, Site::start().await);
    webhook(&w.owner, &sink, None).await;
    let id = w.owner.http_monitor("Shop", &site.url, json!({})).await;
    w.owner.check_until(&id, "up").await;
    let now = monitorly_core::now_ms();
    let m = w
        .owner
        .post(
            "ORG/maintenance",
            json!({ "title": "Database upgrade", "description": "", "starts_at": now - 1000, "ends_at": now + 3_600_000,
                    "monitor_ids": [&id], "status_page_ids": [], "notify_subscribers": false }),
        )
        .await
        .ok();
    eventually("maintenance starts", 20, || async { w.owner.status(&id).await == "maintenance" }).await;
    site.set(500);
    w.owner.post(&format!("ORG/monitors/{id}/check"), json!({})).await.ok();
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(w.owner.status(&id).await, "maintenance");
    assert_eq!(sink.count(), 0);
    let mid = m["id"].as_str().unwrap();
    w.owner.patch(&format!("ORG/maintenance/{mid}"), json!({ "status": "completed" })).await.ok();
    // What went wrong during the work and still is wrong is reported afterwards.
    eventually("the real status shows", 20, || async { w.owner.status(&id).await == "down" }).await;
    eventually("the alert arrives", 20, || async { sink.count() == 1 }).await;
    w.server.stop().await;
}

/// Ending one occurrence early must not move or shorten the next, and an automation that reacts to
/// maintenance must not trigger itself.
#[tokio::test(flavor = "multi_thread")]
async fn maintenance_repeats_as_planned() {
    const DAY: i64 = 86_400_000;
    let w = world().await;
    let site = Site::start().await;
    let id = w.owner.http_monitor("Shop", &site.url, json!({})).await;
    let action =
        json!({ "kind": "start_maintenance", "monitor_ids": [&id], "title": "Echo", "duration_secs": 3600 });
    let trigger = json!({ "kind": "event", "events": ["maintenance.started"] });
    let echo = json!({ "name": "Echo", "config": { "trigger": trigger, "actions": [action] } });
    w.owner.post("ORG/automations", echo).await.ok();
    let start = monitorly_core::now_ms() - 60_000;
    let plan = json!({ "title": "Backup window", "starts_at": start, "ends_at": start + 7_200_000,
        "recurrence": "daily", "timezone": "UTC", "monitor_ids": [&id] });
    let mut odd = plan.clone();
    odd["timezone"] = json!("Mars/Olympus");
    w.owner.post("ORG/maintenance", odd).await.fails(422, "validation_failed");
    let m = w.owner.post("ORG/maintenance", plan).await.ok();
    let list = || async { w.owner.get("ORG/maintenance").await.ok()["data"].as_array().unwrap().clone() };
    let titled = |all: &[Value], t: &str| all.iter().filter(|m| m["title"] == t).cloned().collect::<Vec<_>>();
    eventually("the automation starts its own", 20, || async { titled(&list().await, "Echo").len() == 1 })
        .await;
    let path = format!("ORG/maintenance/{}", m["id"].as_str().unwrap());
    w.owner.patch(&path, json!({ "status": "completed" })).await.ok();
    eventually("the next is planned", 20, || async { titled(&list().await, "Backup window").len() == 2 })
        .await;
    let all = list().await;
    let next = all.iter().find(|m| m["title"] == "Backup window" && m["status"] == "scheduled").unwrap();
    assert_eq!(next["starts_at"], start + DAY);
    assert_eq!(next["ends_at"], start + DAY + 7_200_000);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(titled(&list().await, "Echo").len(), 1, "it does not react to itself");
    w.server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_does_not_forget_a_waiting_incident() {
    let w = world().await;
    let site = Site::start().await;
    w.owner
        .patch("ORG", json!({ "settings": { "auto_incidents": true, "auto_incident_delay_secs": 10 } }))
        .await
        .ok();
    let id = w.owner.http_monitor("Shop", &site.url, json!({})).await;
    w.owner.check_until(&id, "up").await;
    site.set(500);
    w.owner.check_until(&id, "down").await;
    let config = w.server.stop().await;
    let server = Instance::start(config).await;
    wait_ready(&server.url).await;
    let owner = User { base: server.url.clone(), ..w.owner.clone() };
    let count = || async { owner.get("ORG/incidents").await.ok()["data"].as_array().unwrap().len() };
    assert_eq!(count().await, 0);
    eventually("the incident is opened", 60, || async { count().await == 1 }).await;
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn heartbeats_succeed_fail_and_go_missing() {
    let w = world().await;
    let sink = Site::start().await;
    webhook(&w.owner, &sink, None).await;
    let m = w
        .owner
        .post(
            "ORG/monitors",
            json!({ "name": "Backup", "spec": { "type": "heartbeat", "interval_secs": 60, "grace_secs": 10 } }),
        )
        .await
        .ok();
    let id = m["monitor"]["id"].as_str().unwrap().to_owned();
    let job = User::anonymous(&w.server.url).with_token(m["heartbeat_token"].as_str().unwrap());
    let path = format!("/heartbeat/{id}");

    User::anonymous(&w.server.url).post(&path, json!({})).await.fails(401, "unauthenticated");
    User::anonymous(&w.server.url)
        .with_token("mhb_wrong")
        .post(&path, json!({}))
        .await
        .fails(401, "unauthenticated");
    job.get(&format!("{path}/start")).await.ok();
    let r = job.post(&path, json!({ "duration_ms": 1200, "metadata": { "rows": 7 } })).await.ok();
    assert_eq!(r["status"], "up");
    assert!(r["next_expected_at"].as_i64().unwrap() > monitorly_core::now_ms());

    job.post(&path, json!({ "exit_code": 2 })).await.ok();
    assert_eq!(w.owner.status(&id).await, "down");
    eventually("the failure is reported", 20, || async { sink.count() == 1 }).await;
    assert_eq!(kinds(&sink), ["heartbeat.failed"]);
    job.post(&format!("{path}/success"), json!({})).await.ok();
    assert_eq!(w.owner.status(&id).await, "up");

    // Signatures: valid, tampered, too old.
    let secret = m["signing_secret"].as_str().unwrap();
    let body = r#"{"message":"signed"}"#;
    let send = |at: i64, body: &'static str, signed: &str| {
        let sig = monitorly_security::token::sign(secret.as_bytes(), at, signed.as_bytes());
        let r = job
            .request(reqwest::Method::POST, &path)
            .header("x-monitorly-timestamp", at.to_string())
            .header("x-monitorly-signature", sig)
            .body(body);
        let job = job.clone();
        async move { job.send(r).await }
    };
    let now = monitorly_core::now_ms();
    send(now, body, body).await.ok();
    send(now, body, "{}").await.fails(403, "forbidden");
    send(now - 10 * 60_000, body, body).await.fails(403, "forbidden");
    let list = w.owner.get(&format!("ORG/monitors/{id}/heartbeats")).await.ok();
    assert_eq!(list["data"][0]["signed"], true);
    assert_eq!(list["data"].as_array().unwrap().len(), 5);

    // A rotated token keeps working only during its grace period.
    let new =
        w.owner.post(&format!("ORG/monitors/{id}/heartbeat-tokens"), json!({ "grace_secs": 0 })).await.ok();
    job.post(&path, json!({})).await.fails(401, "unauthenticated");
    let job = job.with_token(new["token"].as_str().unwrap());
    job.post(&path, json!({})).await.ok();

    // The spec is tightened so that the next heartbeat is overdue within seconds.
    w.owner
        .patch(
            &format!("ORG/monitors/{id}"),
            json!({ "spec": { "type": "heartbeat", "interval_secs": 60, "grace_secs": 0, "max_runtime_secs": 1 } }),
        )
        .await
        .ok();
    job.get(&format!("{path}/start")).await.ok();
    eventually("a job that never ends is noticed", 30, || async { w.owner.status(&id).await == "down" })
        .await;
    eventually("the overrun is reported", 20, || async {
        kinds(&sink).contains(&"heartbeat.missed".to_owned())
    })
    .await;
    w.server.stop().await;
}

/// A minimal agent that answers every task with the given status.
struct FakeAgent {
    socket: tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
}

impl FakeAgent {
    async fn connect(server: &Instance, token: &str) -> Result<Self, String> {
        let mut r = format!("ws://{}/api/v1/agent/connect", server.address).into_client_request().unwrap();
        r.headers_mut().insert("authorization", format!("Bearer {token}").parse().unwrap());
        let (mut socket, _) = tokio_tungstenite::connect_async(r).await.map_err(|e| e.to_string())?;
        let hello = json!({ "type": "hello", "protocol": 1, "version": "0.1.0", "hostname": "test", "os": "linux",
            "arch": "x86_64", "allowed_kinds": ["http"], "scripts": [] });
        socket.send(Message::text(hello.to_string())).await.unwrap();
        let welcome = socket.next().await.unwrap().unwrap();
        assert!(welcome.to_text().unwrap().contains("welcome"), "{welcome}");
        Ok(Self { socket })
    }

    async fn next(&mut self) -> Value {
        loop {
            match self.socket.next().await {
                Some(Ok(Message::Text(t))) => {
                    let v: Value = serde_json::from_str(&t).unwrap();
                    if v["type"] != "ping" {
                        return v;
                    }
                }
                Some(Ok(_)) => {}
                _ => return Value::Null,
            }
        }
    }

    async fn answer(&mut self, task: &Value, status: &str) {
        let failure = if status == "down" { json!("timeout") } else { Value::Null };
        let r = json!({ "type": "result", "task_id": task["task_id"], "monitor_id": task["monitor_id"],
            "started_at": monitorly_core::now_ms(),
            "outcome": { "status": status, "latency_ms": 12.5, "message": format!("agent says {status}"), "failure": failure } });
        self.socket.send(Message::text(r.to_string())).await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_check_vote_and_vanish_without_false_alarms() {
    let w = world().await;
    let (site, sink) = (Site::start().await, Site::start().await);
    webhook(&w.owner, &sink, None).await;
    let a = w.owner.post("ORG/agents", json!({ "name": "Paris", "location": "Paris, FR" })).await.ok();
    let (aid, token) =
        (a["agent"]["id"].as_str().unwrap().to_owned(), a["token"].as_str().unwrap().to_owned());
    assert!(FakeAgent::connect(&w.server, "mag_nonsense").await.is_err());
    let mut agent = FakeAgent::connect(&w.server, &token).await.unwrap();
    eventually("the agent is online", 10, || async {
        w.owner.get("ORG/agents").await.ok()["data"][0]["online"] == true
    })
    .await;

    // Both places must agree before the monitor counts as down.
    let id = w
        .owner
        .http_monitor("Shop", &site.url, json!({ "locations": ["server", &aid], "quorum": "all" }))
        .await;
    let task = agent.next().await;
    assert_eq!(task["type"], "run", "{task}");
    assert_eq!(task["monitor_id"], id);
    agent.answer(&task, "down").await;
    eventually("both have reported", 20, || async {
        let l = w.owner.get(&format!("ORG/monitors/{id}/locations")).await.ok();
        let l = if l.is_array() { l } else { l["data"].clone() };
        l.as_array().unwrap().iter().filter(|l| !l["last_check_at"].is_null()).count() == 2
    })
    .await;
    assert_eq!(w.owner.status(&id).await, "degraded", "one of two is not all");
    site.set(500);
    let check = w.owner.clone();
    let path = format!("ORG/monitors/{id}/check");
    let run = tokio::spawn(async move { check.post(&path, json!({})).await.ok() });
    let task = agent.next().await;
    agent.answer(&task, "down").await;
    // The same answer again, as after a reconnect, must not count twice.
    agent.answer(&task, "down").await;
    run.await.unwrap();
    eventually("all agree", 20, || async { w.owner.status(&id).await == "down" }).await;
    eventually("the alert arrives", 20, || async { sink.count() == 1 }).await;
    site.set(200);

    // An agent that disappears says nothing about the target.
    let only = w.owner.http_monitor("Inner", "http://10.1.2.3/", json!({ "locations": [&aid] })).await;
    let task = loop {
        let t = agent.next().await;
        if t["monitor_id"] == only {
            break t;
        }
    };
    agent.answer(&task, "up").await;
    eventually("the inner service is up", 20, || async { w.owner.status(&only).await == "up" }).await;
    drop(agent);
    eventually("the agent is offline", 20, || async {
        w.owner.get("ORG/agents").await.ok()["data"][0]["online"] == false
    })
    .await;
    w.owner.post(&format!("ORG/monitors/{only}/check"), json!({})).await.ok();
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_ne!(w.owner.status(&only).await, "down");
    assert!(!sink.received().iter().any(|b| b["monitor"]["name"] == "Inner" && b["kind"] == "monitor.down"));

    // Withdrawn access ends the connection for good.
    let mut agent = FakeAgent::connect(&w.server, &token).await.unwrap();
    w.owner.post(&format!("ORG/agents/{aid}/token"), json!({})).await.ok();
    let bye = loop {
        let m = agent.next().await;
        if m["type"] != "run" {
            break m;
        }
    };
    assert_eq!((bye["type"].as_str(), bye["retry"].as_bool()), (Some("goodbye"), Some(false)));
    assert!(FakeAgent::connect(&w.server, &token).await.is_err());
    w.server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_keeps_everything_and_repeats_nothing() {
    let w = world().await;
    let (site, sink) = (Site::start().await, Site::start().await);
    webhook(&w.owner, &sink, None).await;
    let spec = json!({ "type": "http", "url": site.url, "auth": { "kind": "bearer", "token": "super-secret-token" } });
    let m = w.owner.monitor("Shop", spec, json!({})).await;
    let id = m["monitor"]["id"].as_str().unwrap().to_owned();
    assert!(!m.to_string().contains("super-secret-token"));
    w.owner.check_until(&id, "up").await;
    site.set(500);
    w.owner.check_until(&id, "down").await;
    eventually("the alert arrives", 20, || async { sink.count() == 1 }).await;

    let mut config = w.server.stop().await;
    let server = Instance::start(config.clone()).await;
    wait_ready(&server.url).await;
    let owner = User { base: server.url.clone(), ..w.owner.clone() };
    assert_eq!(owner.status(&id).await, "down", "the session and the status survived");
    owner.check_until(&id, "down").await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(sink.count(), 1, "the same outage is not announced again");
    let auth = |s: &Site| s.requests.lock().unwrap().last().unwrap().0["authorization"].clone();
    assert_eq!(auth(&site), "Bearer super-secret-token", "the vault survived");

    // Without a clean shutdown.
    config = server.kill();
    config.bind = "127.0.0.1:0".parse().unwrap();
    let server = Instance::start(config).await;
    wait_ready(&server.url).await;
    let owner = User { base: server.url.clone(), ..w.owner.clone() };
    site.set(200);
    owner.check_until(&id, "up").await;
    eventually("the recovery arrives", 20, || async { sink.count() == 2 }).await;
    assert_eq!(kinds(&sink), ["monitor.down", "monitor.up"]);
    let up = owner.get(&format!("ORG/monitors/{id}/uptime")).await.ok();
    assert_eq!(up["1"]["outages"], 1);
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn dashboards_see_results_live() {
    let w = world().await;
    let site = Site::start().await;
    let id = w.owner.http_monitor("Shop", &site.url, json!({})).await;
    let url = format!("ws://{}/api/v1/live?org={}", w.server.address, w.owner.org);
    let connect = |cookie: Option<String>, origin: String| {
        let mut r = url.clone().into_client_request().unwrap();
        if let Some(c) = cookie {
            r.headers_mut().insert("cookie", format!("monitorly_session={c}").parse().unwrap());
        }
        r.headers_mut().insert("origin", origin.parse().unwrap());
        tokio_tungstenite::connect_async(r)
    };
    let cookie = w.owner.cookie.clone();
    assert!(connect(None, w.server.url.clone()).await.is_err());
    assert!(connect(cookie.clone(), "https://evil.example".into()).await.is_err());
    let (mut ws, _) = connect(cookie, w.server.url.clone()).await.unwrap();
    w.owner.post(&format!("ORG/monitors/{id}/check"), json!({})).await.ok();
    let got = tokio::time::timeout(Duration::from_secs(15), async {
        while let Some(Ok(m)) = ws.next().await {
            if let Ok(t) = m.to_text()
                && t.contains("monitor_result")
            {
                return serde_json::from_str::<Value>(t).unwrap();
            }
        }
        Value::Null
    })
    .await
    .unwrap();
    assert_eq!(got["monitor_id"], id);
    drop(ws);
    w.server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slow_target_does_not_hold_up_the_others() {
    let w = world().await;
    let site = Site::start().await;
    let slow = axum::Router::new().fallback(|| async { tokio::time::sleep(Duration::from_secs(60)).await });
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let slow_url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, slow).await });
    let hang = w.owner.http_monitor("Slow", &slow_url, json!({ "timeout_ms": 15000 })).await;
    let id = w.owner.http_monitor("Fast", &site.url, json!({})).await;
    w.owner.post(&format!("ORG/monitors/{hang}/check"), json!({})).await.ok();
    let start = std::time::Instant::now();
    w.owner.check_until(&id, "up").await;
    // Well before the slow one gives up, also on a busy machine.
    assert!(start.elapsed() < Duration::from_secs(10), "{:?}", start.elapsed());
    eventually("the slow one times out", 40, || async { w.owner.status(&hang).await == "down" }).await;
    let m = w.owner.get(&format!("ORG/monitors/{hang}")).await.ok();
    assert!(m["last_message"].as_str().unwrap().contains("Timed out"), "{m}");
    w.server.stop().await;
}

/// An agent is another machine and may send anything. One bad answer must not stop the storage of
/// everybody's results.
#[tokio::test(flavor = "multi_thread")]
async fn nonsense_from_an_agent_is_contained() {
    let w = world().await;
    let site = Site::start().await;
    let a = w.owner.post("ORG/agents", json!({ "name": "Odd", "location": "Nowhere" })).await.ok();
    let (aid, token) = (a["agent"]["id"].as_str().unwrap(), a["token"].as_str().unwrap());
    let mut agent = FakeAgent::connect(&w.server, token).await.unwrap();
    let odd = w.owner.http_monitor("Odd", &site.url, json!({ "locations": [aid] })).await;
    let task = agent.next().await;
    let huge = "x".repeat(200_000);
    let r = json!({ "type": "result", "task_id": task["task_id"], "monitor_id": odd,
        "started_at": monitorly_core::now_ms(),
        "outcome": { "status": "down", "latency_ms": 1e308, "message": "bad\u{0}\nmessage", "failure": "timeout",
            "details": { "nul\u{0}": "a\u{0}b", "huge": huge } } });
    agent.socket.send(Message::text(r.to_string())).await.unwrap();
    let results = format!("ORG/monitors/{odd}/results");
    eventually("the odd result is stored", 20, || async {
        !w.owner.get(&results).await.ok()["data"].as_array().unwrap().is_empty()
    })
    .await;
    let r = w.owner.get(&results).await.ok()["data"][0].clone();
    assert_eq!(r["message"], "bad  message");
    assert_eq!(r["latency_ms"], 3_600_000.0);
    assert!(r["details"]["huge"].is_null());
    let good = w.owner.http_monitor("Good", &site.url, json!({})).await;
    w.owner.check_until(&good, "up").await;
    eventually("others are stored too", 20, || async {
        !w.owner.get(&format!("ORG/monitors/{good}/results")).await.ok()["data"]
            .as_array()
            .unwrap()
            .is_empty()
    })
    .await;
    w.server.stop().await;
}

/// Only a server database checks the length of a column, so SQLite stores both.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_result_does_not_hold_up_the_rest() {
    use monitorly_core::check::CheckOutcome;
    use monitorly_server::{
        services::writer::{self, Write},
        state::App,
    };
    let dir = tempfile::tempdir().unwrap();
    let url = new_database(dir.path()).await;
    let config = config(dir.path(), Some(url.clone()));
    let db = monitorly_db::Db::open(&url, Default::default()).await.unwrap();
    let (app, rx) = App::new(config, db.clone(), Default::default()).await.unwrap();
    let task = tokio::spawn(writer::run(app.clone(), rx.writes));
    for i in 0..9 {
        let monitor_id = if i == 4 { "m".repeat(100) } else { format!("mon_{i}") };
        app.writer.result(Write::Result {
            monitor_id,
            location: "server".into(),
            at: 1_000_000 + i,
            outcome: CheckOutcome::up(1.0, "ok"),
            state: None,
        });
    }
    eventually("the others are stored", 60, || async {
        db.count("SELECT COUNT(*) AS n FROM check_results WHERE monitor_id LIKE 'mon_%'", vec![])
            .await
            .unwrap()
            == 8
    })
    .await;
    let dropped = app.writer.dropped.load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!(dropped, u64::from(!url.starts_with("sqlite")));
    task.abort();
}
