//! Builds the plugins in `plugins/` for WebAssembly and runs them in the real runtime.
//! Needs `rustup target add wasm32-unknown-unknown`.

mod common;

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, OnceLock},
    time::Duration,
};

use common::FakeHost;
use monitorly_core::{
    check::{CheckOutcome, CheckStatus},
    event::{Event, EventKind, EventMonitor},
    now_ms,
};
use monitorly_plugins::{
    CallError, Limits, LoadedPlugin, Package, PackageContents, Runtime,
    marketplace::Index,
    schema::{validate_config, with_defaults},
    ui::View,
    wire::{ExternalIdentity, ProviderItem},
};
use serde_json::{Value, json};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn wasm_dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        // A target directory of its own: the outer cargo holds the lock on the regular one.
        let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("guests");
        let status = Command::new(env!("CARGO"))
            .args(["build", "--locked", "--release", "--target", "wasm32-unknown-unknown", "--manifest-path"])
            .arg(root().join("plugins/Cargo.toml"))
            .env("CARGO_TARGET_DIR", &target)
            .env_remove("RUSTFLAGS")
            .status()
            .unwrap();
        assert!(status.success(), "building failed; is the wasm32-unknown-unknown target installed?");
        target.join("wasm32-unknown-unknown/release")
    })
}

fn package(name: &str) -> Package {
    let dir = root().join("plugins").join(name);
    let contents = PackageContents {
        manifest: fs::read(dir.join("manifest.json")).unwrap(),
        wasm: fs::read(wasm_dir().join(format!("{}.wasm", name.replace('-', "_")))).unwrap(),
        readme: fs::read_to_string(dir.join("README.md")).ok(),
        icon: fs::read_to_string(dir.join("icon.svg")).ok(),
        ..Default::default()
    };
    Package::parse(&Package::build(&contents, None).unwrap()).unwrap()
}

struct Running {
    host: Arc<FakeHost>,
    runtime: Runtime,
    plugin: Arc<LoadedPlugin>,
    settings: Value,
}

fn start(name: &str, host: FakeHost, settings: Value) -> Running {
    let host = host.arc();
    let package = package(name);
    let grants: Vec<String> = package.permission_prompts().into_iter().map(|p| p.id).collect();
    let runtime = Runtime::new(host.clone(), Limits::default());
    let plugin = runtime.load(&package, &grants).unwrap();
    validate_config(&package.manifest.settings_schema, &settings).unwrap();
    let settings = with_defaults(&package.manifest.settings_schema, &settings);
    Running { host, runtime, plugin, settings }
}

impl Running {
    async fn call(&self, method: &str, input: Value) -> Result<Value, CallError> {
        let id = ["component", "action"].iter().find_map(|k| input[*k].as_str());
        if let Some(schema) = self.plugin.manifest.capability(method, id).and_then(|c| c.schema()) {
            let config = if method == "action.run" { &input["input"] } else { &input["config"] };
            validate_config(schema, config).unwrap();
        }
        self.runtime.call(&self.plugin, method, input, &self.settings, Duration::from_secs(20)).await
    }
}

#[tokio::test]
async fn matrix() {
    let host =
        FakeHost::default().on("https://m.example/_matrix/client/v3/rooms/", 200, json!({"event_id": "$1"}));
    let p = start("matrix", host, Value::Null);
    let event = Event::new(EventKind::MonitorDown, "org_1", "mon_1", "API is down");
    let input = json!({
        "config": {"homeserver": "https://m.example", "room_id": "!r:m.example", "access_token": "t"},
        "message": {"id": "dlv_1", "title": "API is down", "body": "Timed out", "severity": "critical", "event": event}
    });
    assert_eq!(p.call("notifier.send", input).await, Ok(Value::Null));
    let sent = p.host.requests.lock().unwrap();
    assert!(sent[0].0.url.ends_with("/%21r%3Am.example/send/m.room.message/dlv_1"), "{}", sent[0].0.url);
}

#[tokio::test]
async fn activitypub() {
    let host = FakeHost::default()
        .on(
            "https://s.example/.well-known/nodeinfo",
            200,
            json!({"links": [
            {"rel": "http://nodeinfo.diaspora.software/ns/schema/2.0", "href": "https://s.example/ni/2.0"}]}),
        )
        .on(
            "https://s.example/ni/2.0",
            200,
            json!({"software": {"name": "mastodon", "version": "4.5.0"}, "openRegistrations": true}),
        );
    let p = start("activitypub", host, Value::Null);
    let input = |url: &str| json!({"config": {"url": url}, "timeout_ms": 10_000});
    let up: CheckOutcome =
        serde_json::from_value(p.call("monitor.check", input("https://s.example")).await.unwrap()).unwrap();
    assert_eq!(
        (up.status, up.message.as_str(), up.latency_ms),
        (CheckStatus::Up, "mastodon 4.5.0", Some(20.0))
    );
    let down = p.call("monitor.check", input("https://gone.example")).await.unwrap();
    assert_eq!(
        (&down["status"], &down["message"]),
        (&json!("down"), &json!("No answer: connection refused"))
    );
}

#[tokio::test]
async fn github_actions() {
    let host = FakeHost::default().on("https://api.github.com/repos/acme/shop/actions/", 200, json!({"workflow_runs": [
        {"name": "CI", "run_number": 3, "conclusion": "failure", "html_url": "https://github.com/x", "updated_at": "2026-01-01T00:00:00Z"}]}));
    let p = start("github-actions", host, Value::Null);
    let input = |repo: &str| json!({"config": {"repository": repo}, "timeout_ms": 10_000});
    let r = p.call("monitor.check", input("acme/shop")).await.unwrap();
    assert_eq!((&r["status"], &r["failure"]), (&json!("down"), &json!("job_failed")));
    let e = p.call("monitor.check", input("nonsense")).await.unwrap_err();
    assert_eq!(
        e,
        CallError::Failed { message: "Enter the repository as owner/name".into(), retryable: false }
    );
}

#[tokio::test]
async fn github_issues() {
    let issue = json!({"number": 7, "html_url": "https://github.com/acme/shop/issues/7", "state": "open"});
    let host = FakeHost::default().on("https://api.github.com/repos/acme/shop/issues", 200, issue);
    let p = start("github-issues", host, json!({"token": "t", "repository": "acme/shop"}));
    let run = async |action: &str, input: Value| {
        p.call("action.run", json!({"action": action, "org_id": "org_1", "input": input})).await.unwrap()
    };
    let create = || json!({"title": "API is down", "key": "mon_1"});
    assert_eq!(run("create_issue", create()).await["result"], "created");
    assert_eq!(run("create_issue", create()).await["result"], "commented");
    assert_eq!(run("close_issue", json!({"key": "mon_1"})).await["result"], "closed");
    assert!(p.host.kv.lock().unwrap().is_empty());
}

#[tokio::test]
async fn http_auth() {
    let host = FakeHost::default()
        .on("https://auth.example/ok", 200, json!({"id": 1, "email": "ada@example.com", "name": "Ada"}))
        .on("https://auth.example/no", 401, Value::Null);
    let p = start("http-auth", host, json!({"endpoint": "https://auth.example/ok"}));
    let credentials = json!({"username": "ada", "password": "pw"});
    let id: ExternalIdentity =
        serde_json::from_value(p.call("auth.authenticate", credentials.clone()).await.unwrap()).unwrap();
    assert_eq!((id.external_id.as_str(), id.email.as_str()), ("1", "ada@example.com"));
    let refused = Running { settings: json!({"endpoint": "https://auth.example/no"}), ..p };
    assert_eq!(refused.call("auth.authenticate", credentials).await, Ok(Value::Null));
}

#[tokio::test]
async fn slack_status() {
    let host = FakeHost::default()
        .on("https://slack-status.com/api/v2.0.0/current", 200, json!({"status": "active", "active_incidents": [
            {"id": 5, "date_created": "2026-01-01T00:00:00-08:00", "title": "Trouble", "type": "outage", "status": "active",
             "url": "https://slack-status.com/5", "services": ["Login/SSO"], "notes": [{"body": "<p>Looking &amp; fixing</p>"}]}]}))
        .on("https://slack-status.com/api/v2.0.0/history", 200, json!([]));
    let p = start("slack-status", host, Value::Null);
    let items: Vec<ProviderItem> =
        serde_json::from_value(p.call("provider.fetch", json!({"provider": "slack"})).await.unwrap())
            .unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!((items[0].impact.as_str(), items[0].body.as_str()), ("critical", "Looking & fixing"));
}

#[tokio::test]
async fn error_budget() {
    let p = start("error-budget", FakeHost::default(), json!({"target": 99.5}));
    let event = |kind, minutes_ago: i64| {
        let mut e = Event::new(kind, "org_1", "mon_1", "API");
        e.at = now_ms() - minutes_ago * 60_000;
        e.monitor = Some(EventMonitor {
            id: "mon_1".into(),
            name: "API".into(),
            kind: "http".into(),
            target: "https://api.example.com".into(),
            group_id: None,
            tags: vec![],
        });
        json!({ "event": e })
    };
    assert_eq!(p.call("event", event(EventKind::MonitorDown, 90)).await, Ok(Value::Null));
    assert_eq!(p.call("event", event(EventKind::MonitorUp, 60)).await, Ok(Value::Null));
    let view = p.call("widget.render", json!({"widget": "budgets", "org_id": "org_1"})).await.unwrap();
    serde_json::from_value::<View>(view.clone()).unwrap();
    assert!(view.to_string().contains("30 min"), "{view}");
    let input = json!({"component": "error-budget", "org_id": "org_1", "config": {"monitor_id": "mon_1"}});
    let view = p.call("status.render", input).await.unwrap();
    assert!(view.to_string().contains("30 min of 3 h 36 min used"), "{view}");
    // Storage of one organisation is invisible to another.
    let other = p.call("widget.render", json!({"widget": "budgets", "org_id": "org_2"})).await.unwrap();
    assert!(other.to_string().contains("No downtime recorded"));
}

#[tokio::test]
async fn a_revoked_permission_is_reported_by_the_plugin() {
    let host = FakeHost::default().arc();
    let runtime = Runtime::new(host.clone(), Limits::default());
    let plugin = runtime.load(&package("slack-status"), &[]).unwrap();
    let call = runtime.call(
        &plugin,
        "provider.fetch",
        json!({"provider": "slack"}),
        &Value::Null,
        Duration::from_secs(10),
    );
    let e = call.await.unwrap_err();
    assert!(e.to_string().contains("http:slack-status.com"), "{e}");
    assert!(host.requests.lock().unwrap().is_empty());
}

/// The checked-in index must describe exactly the plugins and versions in this repository.
#[test]
fn the_marketplace_index_is_current() {
    let index = Index::parse(&fs::read(root().join("marketplace/index.json")).unwrap()).unwrap();
    let mut ids = BTreeSet::new();
    for dir in fs::read_dir(root().join("plugins")).unwrap() {
        let path = dir.unwrap().path().join("manifest.json");
        let Ok(json) = fs::read(&path) else { continue };
        let m = monitorly_plugins::Manifest::parse(&json).unwrap();
        let entry = index.find(&m.id).unwrap_or_else(|| panic!("{} is missing from the index", m.id));
        let newest = entry.newest_compatible(&env!("CARGO_PKG_VERSION").parse().unwrap()).unwrap();
        assert_eq!((&newest.version, &entry.description), (&m.version, &m.description), "{}", m.id);
        assert_eq!(newest.permissions, m.permissions.prompts(), "{}", m.id);
        ids.insert(m.id);
    }
    assert_eq!(index.plugins.len(), ids.len());
}
