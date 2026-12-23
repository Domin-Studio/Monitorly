//! The compiled program against a small in-memory API server.

use std::{
    io::Write,
    process::{Command, Output, Stdio},
    sync::{Arc, Mutex},
};

use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use monitorly_security::token::verify_signature;
use serde_json::{Value, json};

const TOKEN: &str = "mly_test";
const BIN: &str = env!("CARGO_BIN_EXE_monitorly");

struct Call {
    method: Method,
    path: String,
    headers: HeaderMap,
    body: Bytes,
}

impl Call {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_default()
    }
}

#[derive(Default)]
struct Data {
    calls: Vec<Call>,
    monitors: Vec<Value>,
    groups: Vec<Value>,
    secrets: Vec<Value>,
    /// Responses to give before normal processing.
    failures: Vec<StatusCode>,
    next: usize,
}

type Shared = Arc<Mutex<Data>>;

fn error(status: StatusCode, code: &str, message: &str, fields: Value) -> Response {
    (status, axum::Json(json!({"error": {"code": code, "message": message, "fields": fields}})))
        .into_response()
}

fn ok(v: Value) -> Response {
    axum::Json(v).into_response()
}

fn merge(into: &mut Value, from: &Value) {
    for (k, v) in from.as_object().unwrap() {
        into[k] = v.clone();
    }
}

async fn handle(
    State(data): State<Shared>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let mut d = data.lock().unwrap();
    let path = uri.path().trim_start_matches("/api/v1").to_owned();
    let call = Call { method: method.clone(), path: path.clone(), headers: headers.clone(), body };
    let sent = call.json();
    d.calls.push(call);
    if let Some(s) = d.failures.pop() {
        let mut r = error(s, "unavailable", "try again", json!({}));
        r.headers_mut().insert("retry-after", "0".parse().unwrap());
        return r;
    }
    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    if parts[0] == "heartbeat" {
        return if headers["authorization"] == "Bearer mhb_test" {
            ok(json!({"ok": true, "status": "up", "next_expected_at": 1_800_000_000_000i64}))
        } else {
            error(StatusCode::UNAUTHORIZED, "unauthenticated", "authentication required", json!({}))
        };
    }
    if headers.get("authorization").is_none_or(|a| a != format!("Bearer {TOKEN}").as_str()) {
        return error(StatusCode::UNAUTHORIZED, "unauthenticated", "authentication required", json!({}));
    }
    d.next += 1;
    let id = d.next;
    let query = uri.query().unwrap_or_default().to_owned();
    match (method.as_str(), &parts[..]) {
        ("GET", ["me"]) => ok(json!({
            "user": {"email": "ops@example.com"},
            "organisations": [{"id": "org_1", "slug": "acme", "name": "Acme"}],
        })),
        ("GET", ["orgs", "org_1", "overview"]) => ok(json!({
            "counts": {"total": 2, "up": 1, "down": 1}, "uptime_24h": 99.5, "uptime_30d": null,
            "active_incidents": [],
            "monitors": [{"id": "mon_a", "name": "Shop", "status": "down", "latency_ms": null}],
        })),
        // Pages of two, to exercise cursors.
        ("GET", ["orgs", "org_1", "monitors"]) => {
            let from =
                query.split('&').find_map(|p| p.strip_prefix("cursor=")).map_or(0, |c| c.parse().unwrap());
            let page: Vec<Value> = d.monitors.iter().skip(from).take(2).cloned().collect();
            let next = (from + 2 < d.monitors.len()).then(|| (from + 2).to_string());
            ok(json!({"data": page, "next_cursor": next}))
        }
        ("POST", ["orgs", "org_1", "monitors"]) => {
            let mut m = json!({"id": format!("mon_{id}"), "status": "pending", "enabled": true});
            merge(&mut m, &sent);
            if m["name"] == "Rejected" {
                return error(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "validation_failed",
                    "The monitor is not valid",
                    json!({"spec.url": "is not reachable"}),
                );
            }
            // Credentials move into the vault.
            if m["spec"]["auth"]["token"].is_string() {
                m["spec"]["auth"]["token"] = "{{secret:auto_1}}".into();
            }
            d.monitors.push(m.clone());
            if m["spec"]["type"] == "heartbeat" {
                return ok(
                    json!({"monitor": m, "heartbeat_token": "mhb_once", "signing_secret": "sig_once"}),
                );
            }
            ok(json!({ "monitor": m }))
        }
        ("POST", ["orgs", "org_1", "monitors", "test"]) => {
            let up = sent["spec"]["url"] == "https://up.example.com";
            ok(json!({"status": if up { "up" } else { "down" }, "message": "tested", "latency_ms": 12.3,
                      "failure": if up { Value::Null } else { "connect".into() }, "details": {"status_code": 200}}))
        }
        (_, ["orgs", "org_1", "monitors", mid, rest @ ..]) => {
            let Some(i) = d.monitors.iter().position(|m| m["id"] == *mid) else {
                return error(StatusCode::NOT_FOUND, "not_found", "monitor not found", json!({}));
            };
            match (method.as_str(), rest) {
                ("GET", []) => ok(d.monitors[i].clone()),
                ("GET", ["uptime"]) => ok(json!({"1": {"uptime_pct": 100.0}})),
                ("PATCH", []) => {
                    merge(&mut d.monitors[i], &sent);
                    ok(d.monitors[i].clone())
                }
                ("DELETE", []) => {
                    d.monitors.remove(i);
                    StatusCode::NO_CONTENT.into_response()
                }
                ("POST", ["check"]) => StatusCode::ACCEPTED.into_response(),
                ("POST", ["pause"]) => {
                    d.monitors[i]["enabled"] = false.into();
                    ok(d.monitors[i].clone())
                }
                _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
            }
        }
        ("GET", ["orgs", "org_1", "groups"]) => ok(json!({"data": d.groups, "next_cursor": null})),
        ("POST", ["orgs", "org_1", "groups"]) => {
            let g = json!({"id": format!("grp_{id}"), "name": sent["name"]});
            d.groups.push(g.clone());
            ok(g)
        }
        ("GET", ["orgs", "org_1", "agents"]) => {
            ok(json!({"data": [{"id": "agt_1", "name": "rack-1"}], "next_cursor": null}))
        }
        ("GET", ["orgs", "org_1", "secrets"]) => ok(json!({"data": d.secrets, "next_cursor": null})),
        ("POST" | "PATCH", ["orgs", "org_1", "secrets", ..]) => {
            let s = json!({"id": "sec_1", "name": sent["name"], "source": sent["source"], "version": 1});
            d.secrets = vec![s.clone()];
            ok(s)
        }
        ("GET", ["orgs", "org_1", "incidents"]) => ok(json!({"data": [
            {"id": "inc_1", "title": "Slow\u{1b}[2J", "severity": "major", "status": "identified", "started_at": 0}
        ], "next_cursor": null})),
        ("GET", ["orgs", "org_1", "incidents", _]) => ok(json!({"id": "inc_1", "status": "identified"})),
        ("POST", ["orgs", "org_1", "incidents", ..]) => ok(json!({"id": "inc_1", "title": "Slow"})),
        _ => error(StatusCode::NOT_FOUND, "not_found", "route not found", json!({})),
    }
}

struct Server {
    url: String,
    data: Shared,
    dir: tempfile::TempDir,
    _runtime: tokio::runtime::Runtime,
}

impl Server {
    fn new() -> Self {
        let runtime =
            tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let data = Shared::default();
        let app = Router::new().fallback(handle).with_state(data.clone());
        let listener = runtime.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        runtime.spawn(async { axum::serve(listener, app).await });
        Self { url, data, dir: tempfile::tempdir().unwrap(), _runtime: runtime }
    }

    /// A clean environment, so that the developer's own login plays no part.
    fn bare(&self) -> Command {
        let mut c = Command::new(BIN);
        for v in ["MONITORLY_URL", "MONITORLY_TOKEN", "MONITORLY_ORG", "MONITORLY_HEARTBEAT_TOKEN"] {
            c.env_remove(v);
        }
        c.env("MONITORLY_CONFIG_DIR", self.dir.path()).stdin(Stdio::null());
        c
    }

    fn cmd(&self, args: &[&str]) -> Command {
        let mut c = self.bare();
        c.env("MONITORLY_URL", &self.url).env("MONITORLY_TOKEN", TOKEN).args(args);
        c
    }

    fn run(&self, args: &[&str]) -> Output {
        self.cmd(args).output().unwrap()
    }

    /// Runs, expects success and returns standard output.
    fn ok(&self, args: &[&str]) -> String {
        let o = self.run(args);
        assert!(o.status.success(), "{args:?}: {}", err(&o));
        out(&o)
    }

    fn file(&self, name: &str, text: &str) -> String {
        let p = self.dir.path().join(name);
        std::fs::write(&p, text).unwrap();
        p.to_str().unwrap().to_owned()
    }

    fn writes(&self) -> Vec<String> {
        let d = self.data.lock().unwrap();
        d.calls
            .iter()
            .filter(|c| c.method != Method::GET)
            .map(|c| format!("{} {}", c.method, c.path))
            .collect()
    }

    fn clear(&self) {
        self.data.lock().unwrap().calls.clear();
    }
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}
fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}
fn code(o: &Output) -> i32 {
    o.status.code().unwrap()
}

fn with_input(mut c: Command, input: &str) -> Output {
    let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn login_stores_a_working_token_for_one_server() {
    let s = Server::new();
    assert_eq!(code(&s.bare().args(["status"]).output().unwrap()), 3);

    let mut c = s.bare();
    c.args(["login", "--server", &s.url, "--token-stdin"]);
    let o = with_input(c, "mly_wrong\n");
    assert_eq!(code(&o), 3);
    assert!(!s.dir.path().join("config.toml").exists());

    let mut c = s.bare();
    c.args(["login", "--server", &s.url, "--token-stdin"]);
    let o = with_input(c, &format!("{TOKEN}\n"));
    assert!(o.status.success(), "{}", err(&o));
    assert!(out(&o).contains("Acme") && !out(&o).contains(TOKEN));

    let o = s.bare().args(["status"]).output().unwrap();
    assert!(o.status.success() && out(&o).contains("Shop"), "{}", err(&o));
    // The organisation was remembered, so no further lookup was needed.
    assert_eq!(s.data.lock().unwrap().calls.iter().filter(|c| c.path == "/me").count(), 2);

    let other = Server::new();
    let o = s.bare().args(["status", "--server", &other.url]).output().unwrap();
    assert_eq!(code(&o), 3);
    assert!(other.data.lock().unwrap().calls.is_empty(), "the token must not reach another server");

    assert!(s.bare().args(["logout"]).status().unwrap().success());
    assert_eq!(code(&s.bare().args(["status"]).output().unwrap()), 3);
}

#[test]
fn errors_are_explained_and_have_exit_codes() {
    let s = Server::new();
    let o = s.cmd(&["status"]).env("MONITORLY_TOKEN", "mly_old").output().unwrap();
    assert!(code(&o) == 3 && err(&o).contains("monitorly login"));
    assert_eq!(code(&s.run(&["monitors", "show", "nope"])), 4);
    assert_eq!(code(&s.run(&["monitors", "show", "mon_nope"])), 4);
    assert_eq!(code(&s.run(&["status", "--org", "other"])), 4);
    assert_eq!(code(&s.run(&["monitors", "explode"])), 2);
    let o = s.run(&["monitors", "create", "http", "--name", "Rejected", "--url", "https://x.com"]);
    assert_eq!(code(&o), 5);
    assert!(err(&o).contains("The monitor is not valid\n  spec.url: is not reachable"), "{}", err(&o));
    let o = s.run(&["--json", "monitors", "create", "http", "--name", "Rejected", "--url", "https://x.com"]);
    assert_eq!(serde_json::from_str::<Value>(&err(&o)).unwrap()["error"]["code"], "validation_failed");
    // A closed port on this machine.
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let o = s.cmd(&["status"]).env("MONITORLY_URL", format!("http://{free}")).output().unwrap();
    assert!(code(&o) == 6 && err(&o).contains("could not reach"));
}

#[test]
fn rate_limits_are_waited_out() {
    let s = Server::new();
    s.data.lock().unwrap().failures = vec![StatusCode::TOO_MANY_REQUESTS; 2];
    s.ok(&["status"]);
    s.data.lock().unwrap().failures = vec![StatusCode::SERVICE_UNAVAILABLE];
    assert_eq!(code(&s.run(&["status"])), 6);
}

#[test]
fn status_reports_problems() {
    let s = Server::new();
    let text = s.ok(&["status"]);
    assert!(text.contains("1 up, 1 down") && text.contains("99.50% (24 h), no data (30 days)"), "{text}");
    assert!(!text.contains('\u{1b}'), "no colours outside a terminal");
    assert_eq!(code(&s.run(&["status", "--exit-code"])), 10);
    let v: Value = serde_json::from_str(&s.ok(&["status", "--json"])).unwrap();
    assert_eq!(v["counts"]["down"], 1);
}

#[test]
fn monitor_lifecycle() {
    let s = Server::new();
    for n in ["One", "Two", "Three"] {
        s.ok(&["monitors", "create", "tcp", "--name", n, "--host", "db.example.com", "--port", "5432"]);
    }
    s.ok(&[
        "monitors",
        "create",
        "ping",
        "--name",
        "Edge",
        "--host",
        "10.0.0.1",
        "--location",
        "rack-1",
        "--interval",
        "30",
        "--timeout",
        "5",
        "--allow-private",
    ]);
    {
        let d = s.data.lock().unwrap();
        let m = d.monitors.last().unwrap();
        assert_eq!(
            m["settings"],
            json!({"interval_secs": 30, "timeout_ms": 5000, "allow_private": true, "locations": ["agt_1"]})
        );
    }
    let list = s.ok(&["monitors", "list"]);
    assert_eq!(list.lines().count(), 5, "all pages are read: {list}");
    assert!(list.starts_with("STATUS") && list.contains("db.example.com:5432"));
    assert!(s.ok(&["monitors", "show", "Two"]).contains("100.00% (24 h)"));
    s.ok(&["monitors", "pause", "One", "Two"]);
    s.ok(&["monitors", "check", "One"]);
    s.clear();
    assert_eq!(code(&s.run(&["monitors", "pause", "One", "Missing"])), 4);
    let o = s.run(&["monitors", "delete", "One"]);
    assert!(code(&o) == 2 && err(&o).contains("--yes"));
    assert!(s.writes().is_empty());
    s.ok(&["monitors", "delete", "One", "--yes"]);
    assert_eq!(s.data.lock().unwrap().monitors.len(), 3);
}

#[test]
fn heartbeat_monitor_shows_its_credentials_once() {
    let s = Server::new();
    let text = s.ok(&["monitors", "create", "heartbeat", "--name", "Backup", "--every", "86400"]);
    assert!(text.contains("mhb_once") && text.contains("sig_once") && text.contains("heartbeat run mon_"));
    assert_eq!(code(&s.run(&["monitors", "create", "heartbeat", "--name", "x"])), 2);
}

#[test]
fn creates_from_files() {
    let s = Server::new();
    let bare = s.file("spec.json", r#"{"type":"http","url":"https://example.com"}"#);
    assert_eq!(code(&s.run(&["monitors", "create", "--file", &bare])), 2);
    s.ok(&["monitors", "create", "--file", &bare, "--name", "Site"]);
    let full =
        s.file("m.yaml", "name: DB\nspec: {type: tcp, host: db, port: 1}\nsettings: {depends_on: [Site]}");
    s.ok(&["monitors", "create", "--file", &full]);
    let d = s.data.lock().unwrap();
    assert_eq!(d.monitors[1]["settings"]["depends_on"][0], d.monitors[0]["id"]);
}

const DESIRED: &str = r#"
monitors:
  - name: API
    group: Production
    tags: [prod]
    spec: { type: http, url: "https://api.example.com", auth: { kind: bearer, token: hunter22 } }
    settings: { depends_on: [Database], locations: [server, rack-1] }
  - name: Database
    group: Production
    spec: { type: tcp, host: db.example.com, port: 5432 }
  - name: Backup
    spec: { type: heartbeat, interval_secs: 86400, grace_secs: 600 }
"#;

#[test]
fn apply_is_idempotent() {
    let s = Server::new();
    let f = s.file("monitors.yaml", DESIRED);
    let text = s.ok(&["apply", "-f", &f, "--dry-run"]);
    assert!(text.contains("+ API") && text.contains("3 created") && text.contains("dry run"), "{text}");
    assert!(s.writes().is_empty());

    let text = s.ok(&["apply", "-f", &f]);
    assert!(text.contains("mhb_once"), "{text}");
    {
        let d = s.data.lock().unwrap();
        assert_eq!((d.groups.len(), d.monitors.len()), (1, 3));
        assert_eq!(d.monitors[0]["group_id"], d.groups[0]["id"]);
        // `Database` did not exist yet when `API` was created.
        assert_eq!(d.monitors[0]["settings"]["depends_on"], json!([d.monitors[1]["id"]]));
        assert_eq!(d.monitors[0]["settings"]["locations"], json!(["server", "agt_1"]));
    }

    s.clear();
    let o = s.run(&["apply", "-f", &f]);
    assert!(out(&o).contains("0 created, 0 updated, 0 deleted, 3 unchanged"), "{}", out(&o));
    assert!(err(&o).contains("--update-secrets") && !err(&o).contains("hunter22"));
    assert!(s.writes().is_empty());
    s.ok(&["apply", "-f", &f, "--update-secrets"]);
    assert_eq!(s.writes().len(), 1);

    // A paused monitor stays paused, because the file does not mention `enabled`.
    s.ok(&["monitors", "pause", "Database"]);
    s.clear();
    let f = s.file("monitors.yaml", &DESIRED.replace("port: 5432", "port: 5433"));
    let text = s.ok(&["apply", "-f", &f]);
    assert!(text.contains("~ Database\n    spec.port"), "{text}");
    assert_eq!(s.writes().len(), 1);
    assert_eq!(s.data.lock().unwrap().monitors[1]["enabled"], false);
}

#[test]
fn prune_is_careful() {
    let s = Server::new();
    s.ok(&["apply", "-f", &s.file("a.yaml", DESIRED)]);
    let f = s.file("b.yaml", "monitors: [{name: Database, group: Production, spec: {type: tcp, host: db.example.com, port: 5432}}]");
    let text = s.ok(&["apply", "-f", &f]);
    assert!(text.contains("0 deleted"));
    assert!(s.ok(&["apply", "-f", &f, "--prune", "--dry-run"]).contains("- API"));
    assert_eq!(code(&s.run(&["apply", "-f", &f, "--prune"])), 2);
    let empty = s.file("c.yaml", "monitors: []");
    assert_eq!(code(&s.run(&["apply", "-f", &empty, "--prune", "--yes"])), 5);
    assert_eq!(s.data.lock().unwrap().monitors.len(), 3);
    assert!(s.ok(&["apply", "-f", &f, "--prune", "--yes"]).contains("2 deleted"));

    // Nothing is deleted when another change failed.
    let f = s.file("d.yaml", "monitors: [{name: Rejected, spec: {type: ping, host: a}}]");
    let o = s.run(&["apply", "-f", &f, "--prune", "--yes", "--json"]);
    assert_eq!(code(&o), 1);
    assert_eq!(serde_json::from_str::<Value>(&out(&o)).unwrap()["failed"][0]["name"], "Rejected");
    assert_eq!(s.data.lock().unwrap().monitors.len(), 1);
}

#[test]
fn bad_files_change_nothing() {
    let s = Server::new();
    for (text, hint) in [
        ("monitors: [", "not valid"),
        ("monitors: [{name: A, spec: {type: ping, host: a}, settings: {depends_on: [B]}}]", "`B`"),
        ("monitors: [{name: A, spec: {type: ping, host: a}, settings: {locations: [mars]}}]", "`mars`"),
        ("monitors: [{name: A, spec: {type: ping, hots: a}}]", "host"),
    ] {
        let o = s.run(&["apply", "-f", &s.file("bad.yaml", text)]);
        assert!(code(&o) == 5 && err(&o).contains(hint), "{text}: {}", err(&o));
    }
    assert!(s.writes().is_empty());
}

#[test]
fn export_can_be_applied_again() {
    let s = Server::new();
    s.ok(&["apply", "-f", &s.file("a.yaml", DESIRED)]);
    for ext in ["yaml", "json", "toml"] {
        let p = s.dir.path().join(format!("export.{ext}"));
        let p = p.to_str().unwrap();
        s.ok(&["export", "-o", p]);
        let text = std::fs::read_to_string(p).unwrap();
        assert!(
            text.contains("Production") && text.contains("rack-1") && !text.contains("hunter22"),
            "{text}"
        );
        s.clear();
        assert!(s.ok(&["apply", "-f", p, "--prune", "--yes"]).contains("3 unchanged"), "{text}");
        assert!(s.writes().is_empty());
    }
    assert!(s.ok(&["export"]).starts_with("monitors:\n- name: API\n"));
}

#[test]
fn incidents() {
    let s = Server::new();
    let text = s.ok(&["incidents", "list"]);
    assert!(text.contains("inc_1") && !text.contains('\u{1b}'));
    s.ok(&["incidents", "create", "--title", "Slow", "--message", "Looking into it"]);
    s.ok(&["incidents", "update", "inc_1", "--message", "More", "--private"]);
    s.ok(&["incidents", "resolve", "inc_1"]);
    let d = s.data.lock().unwrap();
    let posts: Vec<Value> = d.calls.iter().filter(|c| c.method == Method::POST).map(Call::json).collect();
    assert_eq!(posts[0]["severity"], "major");
    assert_eq!((&posts[1]["status"], &posts[1]["public"]), (&json!("identified"), &json!(false)));
    assert_eq!(posts[2]["status"], "resolved");
}

#[test]
fn one_off_tests_report_the_verdict() {
    let s = Server::new();
    assert!(s.ok(&["test", "https://up.example.com"]).contains("12 ms"));
    assert_eq!(code(&s.run(&["test", "https://down.example.com"])), 10);
    let o = with_input(s.cmd(&["test", "-"]), r#"{"spec":{"type":"http","url":"https://up.example.com"}}"#);
    assert!(o.status.success(), "{}", err(&o));
}

#[test]
fn secret_values_come_from_standard_input() {
    let s = Server::new();
    let o = with_input(s.cmd(&["secrets", "set", "db-password"]), "pa ss\r\n");
    assert!(o.status.success() && !out(&o).contains("pa ss"), "{}", err(&o));
    assert!(out(&o).contains("{{secret:db-password}}"));
    s.ok(&["secrets", "set", "db-password", "--server-env", "DB_PASSWORD"]);
    assert!(s.ok(&["secrets", "list"]).contains("db-password"));
    {
        let d = s.data.lock().unwrap();
        let sent: Vec<Value> = d.calls.iter().filter(|c| c.method != Method::GET).map(Call::json).collect();
        assert_eq!((&sent[0]["value"], &sent[0]["source"]), (&json!("pa ss"), &json!("value")));
        assert_eq!((&sent[1]["value"], &sent[1]["source"]), (&json!("DB_PASSWORD"), &json!("env")));
    }
    assert_eq!(s.writes(), ["POST /orgs/org_1/secrets", "PATCH /orgs/org_1/secrets/sec_1"]);
    assert_eq!(code(&with_input(s.cmd(&["secrets", "set", "x"]), "")), 5);
}

#[test]
fn heartbeat_send() {
    let s = Server::new();
    let beat = |args: &[&str]| {
        let mut c = s.bare();
        c.env("MONITORLY_URL", &s.url).env("MONITORLY_HEARTBEAT_TOKEN", "mhb_test");
        c.args(["heartbeat", "send", "mon_1"]).args(args).output().unwrap()
    };
    assert!(beat(&[]).status.success());
    assert!(beat(&["--start"]).status.success());
    assert!(beat(&["--exit-code", "3", "--message", "disk full"]).status.success());
    assert!(beat(&["--signing-secret", "s3cret"]).status.success());
    assert_eq!(
        s.writes(),
        ["success", "start", "fail", "success"].map(|p| format!("POST /heartbeat/mon_1/{p}"))
    );
    let d = s.data.lock().unwrap();
    assert_eq!(d.calls[2].json(), json!({"exit_code": 3, "message": "disk full"}));
    let signed = &d.calls[3];
    let ts: i64 = signed.headers["x-monitorly-timestamp"].to_str().unwrap().parse().unwrap();
    let sig = signed.headers["x-monitorly-signature"].to_str().unwrap();
    assert!(verify_signature(b"s3cret", ts, &signed.body, sig, ts));
    drop(d);
    let o = s
        .bare()
        .env("MONITORLY_URL", &s.url)
        .args(["heartbeat", "send", "mon_1", "--token", "mhb_bad"])
        .output()
        .unwrap();
    assert!(!o.status.success() && err(&o).contains("does not accept"));
}

#[test]
fn heartbeat_run_wraps_a_job() {
    let s = Server::new();
    // The program itself serves as a portable job: 0 for completions, 2 for wrong usage.
    let job = |url: &str, token: Option<&str>, command: &[&str]| {
        let mut c = s.bare();
        c.env("MONITORLY_URL", url);
        if let Some(t) = token {
            c.env("MONITORLY_HEARTBEAT_TOKEN", t);
        }
        c.args(["heartbeat", "run", "mon_1", "--"]).args(command).output().unwrap()
    };
    let o = job(&s.url, Some("mhb_test"), &[BIN, "completions", "bash"]);
    assert_eq!(code(&o), 0);
    assert!(out(&o).contains("_monitorly"), "the job's output passes through");
    assert_eq!(s.writes(), ["POST /heartbeat/mon_1/start", "POST /heartbeat/mon_1/success"]);

    s.clear();
    assert_eq!(code(&job(&s.url, Some("mhb_test"), &[BIN, "--wrong"])), 2);
    {
        let d = s.data.lock().unwrap();
        assert_eq!(d.calls[1].path, "/heartbeat/mon_1/fail");
        assert_eq!(d.calls[1].json()["exit_code"], 2);
        assert!(d.calls[1].json()["duration_ms"].is_i64());
    }

    s.clear();
    let o = job(&s.url, Some("mhb_test"), &["surely-no-such-program"]);
    assert_eq!(code(&o), 127);
    assert_eq!(s.writes()[1], "POST /heartbeat/mon_1/fail");

    // Monitorly being unreachable, misconfigured or unhappy never changes the job's result.
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    for (url, token) in [
        (format!("http://{free}"), Some("mhb_test")),
        (s.url.clone(), None),
        (s.url.clone(), Some("mhb_bad")),
    ] {
        let o = job(&url, token, &[BIN, "completions", "bash"]);
        assert!(code(&o) == 0 && err(&o).contains("heartbeat not sent"), "{}", err(&o));
    }
}

#[test]
fn heartbeat_success_is_repeated_when_the_server_is_busy() {
    let s = Server::new();
    s.data.lock().unwrap().failures = vec![StatusCode::BAD_GATEWAY];
    let o = s
        .bare()
        .env("MONITORLY_URL", &s.url)
        .args(["heartbeat", "send", "mon_1", "--token", "mhb_test"])
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", err(&o));
    assert_eq!(s.writes().len(), 2);
}

#[test]
fn completions_for_every_shell() {
    let s = Server::new();
    for shell in ["bash", "zsh", "fish", "powershell", "elvish"] {
        assert!(s.ok(&["completions", shell]).contains("monitorly"));
    }
}
