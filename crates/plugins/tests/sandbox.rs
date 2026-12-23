//! Hostile guests, written by hand in WebAssembly text format.

mod common;

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use common::FakeHost;
use monitorly_plugins::{CallError, Limits, LoadedPlugin, Package, PackageContents, Runtime};
use serde_json::{Value, json};

const IMPORTS: &str = r#"
    (import "monitorly" "http" (func $http (param i32 i32) (result i32)))
    (import "monitorly" "kv_get" (func $kv_get (param i32 i32) (result i32)))
    (import "monitorly" "kv_set" (func $kv_set (param i32 i32) (result i32)))
    (import "monitorly" "secret" (func $secret (param i32 i32) (result i32)))
    (import "monitorly" "read" (func $read (param i32 i32) (result i32)))
    (import "monitorly" "log" (func $log (param i32 i32 i32)))
    (import "monitorly" "now" (func $now (result i64)))
    (import "monitorly" "random" (func $random (param i32 i32)))"#;

/// A module whose `monitorly_call` is `body`. `data` sits at address 16; input goes to 32768.
fn guest(data: &str, body: &str) -> String {
    let data = data.replace('\\', "\\5c").replace('"', "\\22");
    format!(
        r#"(module {IMPORTS}
        (memory (export "memory") 2)
        (data (i32.const 16) "{data}")
        (func (export "monitorly_alloc") (param i32) (result i32) (i32.const 32768))
        (func (export "monitorly_call") (param i32 i32) (result i64) (local $n i32) {body}))"#
    )
}

/// Calls a JSON host function with `args` and returns its raw reply wrapped as the plugin's output.
fn relay(function: &str, args: Value) -> String {
    let args = args.to_string();
    let len = args.len();
    guest(
        &args,
        &format!(
            r#"(i64.store (i32.const 4096) (i64.const 0x3a226b6f227b))  ;; {{"ok":
               (local.set $n (call ${function} (i32.const 16) (i32.const {len})))
               (drop (call $read (i32.const 4102) (local.get $n)))
               (i32.store8 (i32.add (i32.const 4102) (local.get $n)) (i32.const 125))
               (i64.or (i64.shl (i64.const 4096) (i64.const 32))
                       (i64.extend_i32_u (i32.add (local.get $n) (i32.const 7))))"#
        ),
    )
}

fn package(wat: &str) -> Package {
    let manifest = json!({
        "id": "test.guest", "name": "Guest", "version": "1.0.0", "api_version": 1, "min_monitorly": "*",
        "description": "d", "author": "a",
        "capabilities": [
            { "type": "action", "id": "run", "name": "Run" },
            { "type": "monitor", "name": "M" },
            { "type": "auth_provider", "name": "A" }
        ],
        "permissions": {
            "http": ["api.example.com", "*.example.org"], "storage": true, "secrets": ["TOKEN"],
            "events": true, "authenticate": true, "private_network": true
        }
    });
    let contents = PackageContents {
        manifest: manifest.to_string().into_bytes(),
        wasm: wat::parse_str(wat).unwrap(),
        ..Default::default()
    };
    Package::parse(&Package::build(&contents, None).unwrap()).unwrap()
}

fn granted(p: &Package) -> Vec<String> {
    p.permission_prompts().into_iter().map(|p| p.id).collect()
}

struct Sandbox {
    host: Arc<FakeHost>,
    runtime: Runtime,
    plugin: Arc<LoadedPlugin>,
}

fn sandbox_with(wat: &str, host: FakeHost, limits: Limits, grants: Option<&[&str]>) -> Sandbox {
    let host = host.arc();
    let runtime = Runtime::new(host.clone(), limits);
    let package = package(wat);
    let grants = grants.map_or_else(|| granted(&package), |g| g.iter().map(|s| s.to_string()).collect());
    let plugin = runtime.load(&package, &grants).unwrap();
    Sandbox { host, runtime, plugin }
}

fn sandbox(wat: &str) -> Sandbox {
    sandbox_with(wat, FakeHost::default(), Limits::default(), None)
}

impl Sandbox {
    async fn method(&self, method: &str, deadline: Duration) -> Result<Value, CallError> {
        self.runtime.call(&self.plugin, method, json!({"action": "run"}), &Value::Null, deadline).await
    }

    async fn run(&self) -> Result<Value, CallError> {
        self.method("action.run", Duration::from_secs(20)).await
    }
}

fn ok_guest() -> String {
    guest(r#"{"ok":7}"#, "(i64.const 0x1000000008)")
}

#[tokio::test]
async fn a_well_behaved_guest_works() {
    assert_eq!(sandbox(&ok_guest()).run().await, Ok(json!(7)));
}

#[tokio::test]
async fn an_endless_loop_is_stopped_by_the_deadline() {
    let unlimited = Limits { fuel: u64::MAX, ..Limits::default() };
    let s = sandbox_with(&guest("", "(loop $l (br $l)) (unreachable)"), FakeHost::default(), unlimited, None);
    let started = Instant::now();
    assert_eq!(s.method("action.run", Duration::from_millis(200)).await, Err(CallError::Timeout));
    assert!(started.elapsed() < Duration::from_secs(15), "{:?}", started.elapsed());
}

#[tokio::test]
async fn an_endless_loop_is_stopped_by_fuel() {
    let limits = Limits { fuel: 5_000_000, ..Limits::default() };
    let s = sandbox_with(&guest("", "(loop $l (br $l)) (unreachable)"), FakeHost::default(), limits, None);
    assert_eq!(s.method("action.run", Duration::from_secs(60)).await, Err(CallError::OutOfFuel));
}

#[tokio::test]
async fn a_loop_in_the_allocator_is_stopped_too() {
    let wat = r#"(module (memory (export "memory") 1)
        (func (export "monitorly_alloc") (param i32) (result i32) (loop $l (br $l)) (unreachable))
        (func (export "monitorly_call") (param i32 i32) (result i64) (i64.const 0)))"#;
    assert_eq!(sandbox(wat).method("action.run", Duration::from_millis(100)).await, Err(CallError::Timeout));
}

#[tokio::test]
async fn dropping_the_call_frees_its_slot() {
    let limits = Limits { fuel: u64::MAX, concurrency: 1, ..Limits::default() };
    let s = sandbox_with(&guest("", "(loop $l (br $l)) (unreachable)"), FakeHost::default(), limits, None);
    let dropped =
        tokio::time::timeout(Duration::from_millis(100), s.method("action.run", Duration::from_secs(100)));
    assert!(dropped.await.is_err());
    // The only slot is free again long before the first call's own deadline.
    assert_eq!(s.method("action.run", Duration::from_secs(5)).await, Err(CallError::Timeout));
}

#[tokio::test]
async fn memory_growth_is_capped() {
    // Grows a page at a time, and traps unless growth failed at exactly 512 pages (32 MiB).
    let body = r#"
        (block $done (loop $grow
            (br_if $done (i32.eq (memory.grow (i32.const 1)) (i32.const -1)))
            (br $grow)))
        (if (i32.ne (memory.size) (i32.const 512)) (then (unreachable)))
        (i64.const 0x1000000008)"#;
    assert_eq!(sandbox(&guest(r#"{"ok":7}"#, body)).run().await, Ok(json!(7)));
}

#[tokio::test]
async fn oversized_initial_memory_is_refused_at_load() {
    let wat = ok_guest().replace("(export \"memory\") 2", "(export \"memory\") 1000");
    let runtime = Runtime::new(FakeHost::default().arc(), Limits::default());
    assert!(runtime.load(&package(&wat), &[]).is_err());
}

#[tokio::test]
async fn stack_exhaustion_is_contained() {
    let wat = guest("", "(call $f) (i64.const 0)").replacen(
        "(func (export \"monitorly_alloc\")",
        "(func $f (call $f)) (func (export \"monitorly_alloc\")",
        1,
    );
    assert!(matches!(sandbox(&wat).run().await, Err(CallError::Crashed(_))));
}

#[tokio::test]
async fn traps_are_isolated_and_counted() {
    let s = sandbox(&guest("", "(unreachable)"));
    for n in 1..=3 {
        assert!(matches!(s.run().await, Err(CallError::Crashed(_))));
        assert_eq!(s.plugin.consecutive_failures(), n);
    }
    assert!(s.host.log_text().contains("crashed"));
    // Another plugin in the same runtime is unaffected.
    let good = s.runtime.load(&package(&ok_guest()), &[]).unwrap();
    let call =
        s.runtime.call(&good, "action.run", json!({"action": "run"}), &Value::Null, Duration::from_secs(5));
    assert_eq!(call.await, Ok(json!(7)));
    s.plugin.reset_failures();
    assert_eq!(s.plugin.consecutive_failures(), 0);
}

#[tokio::test]
async fn reported_failures_are_not_faults() {
    let s = sandbox(&guest(r#"{"error":{"message":"no","retryable":true}}"#, "(i64.const 0x100000002b)"));
    let e = s.run().await.unwrap_err();
    assert_eq!(e, CallError::Failed { message: "no".into(), retryable: true });
    assert!(e.is_retryable() && !e.is_fault());
    assert_eq!(s.plugin.consecutive_failures(), 0);
}

#[tokio::test]
async fn bad_pointers() {
    let crashed = |r: Result<Value, CallError>| assert!(matches!(r, Err(CallError::Crashed(_))), "{r:?}");
    // Result outside memory, and result whose end is outside memory.
    crashed(sandbox(&guest("", "(i64.const 0x7fffffff00000010)")).run().await);
    crashed(sandbox(&guest("", "(i64.const 0x0001fff000000020)")).run().await);
    // Host functions reading and writing outside memory, including negative values.
    for call in [
        "(drop (call $http (i32.const 0x7ffffff0) (i32.const 32)))",
        "(drop (call $http (i32.const -8) (i32.const 32)))",
        "(drop (call $kv_get (i32.const 0) (i32.const -1)))",
        "(call $log (i32.const 0) (i32.const 131060) (i32.const 100))",
        "(call $random (i32.const 131070) (i32.const 32))",
        "(call $random (i32.const 0) (i32.const 1000000))",
        "(drop (call $secret (i32.const 16) (i32.const 0))) (drop (call $read (i32.const 131071) (i32.const 9)))",
    ] {
        crashed(sandbox(&guest("", &format!("{call} (i64.const 0)"))).run().await);
    }
    // An allocator that points outside memory.
    let wat = ok_guest().replace("(i32.const 32768)", "(i32.const -4)");
    crashed(sandbox(&wat).run().await);
}

#[tokio::test]
async fn huge_and_invalid_output() {
    let huge = guest("", "(drop (memory.grow (i32.const 100))) (i64.const 0x200000)");
    let invalid =
        |r: Result<Value, CallError>| assert!(matches!(r, Err(CallError::InvalidOutput(_))), "{r:?}");
    invalid(sandbox(&huge).run().await);
    invalid(sandbox(&guest("not json", "(i64.const 0x1000000008)")).run().await);
    invalid(sandbox(&guest("", "(i64.const 0)")).run().await);
    // Valid JSON, but not a CheckOutcome.
    let s = sandbox(&ok_guest());
    invalid(s.method("monitor.check", Duration::from_secs(5)).await);
    assert_eq!(s.plugin.consecutive_failures(), 1);
}

#[tokio::test]
async fn oversized_input_never_reaches_the_guest() {
    let s = sandbox(&ok_guest());
    let input = json!({"action": "run", "input": "x".repeat(2 * 1024 * 1024)});
    let r = s.runtime.call(&s.plugin, "action.run", input, &Value::Null, Duration::from_secs(5)).await;
    assert_eq!(r, Err(CallError::InputTooLarge));
}

#[tokio::test]
async fn host_call_flood() {
    for call in [
        "(call $log (i32.const 1) (i32.const 16) (i32.const 2))",
        "(call $random (i32.const 16) (i32.const 8))",
    ] {
        let s = sandbox(&guest("hi", &format!("(loop $l {call} (br $l)) (unreachable)")));
        let r = s.run().await;
        assert!(matches!(&r, Err(CallError::Crashed(m)) if m.contains("too many host calls")), "{r:?}");
        assert!(s.host.logs.lock().unwrap().len() <= 101, "log lines are capped");
    }
}

#[tokio::test]
async fn http_flood_is_refused() {
    let args = json!({"url": "https://api.example.com/"}).to_string();
    let body = format!(
        "(loop $l (drop (call $http (i32.const 16) (i32.const {}))) (br $l)) (unreachable)",
        args.len()
    );
    let s = sandbox(&guest(&args, &body));
    assert!(matches!(s.run().await, Err(CallError::Crashed(_))));
    assert_eq!(s.host.requests.lock().unwrap().len(), 25);
}

#[tokio::test]
async fn http_permissions() {
    let host = || FakeHost::default().on("https://", 200, json!("hi"));
    let get = |url: &str| relay("http", json!({ "url": url }));
    let run = async |wat: &str, grants: Option<&[&str]>| {
        let s = sandbox_with(wat, host(), Limits::default(), grants);
        let v = s.run().await.unwrap();
        let sent: Vec<_> = s.host.requests.lock().unwrap().clone();
        (v, sent)
    };
    let (v, sent) = run(&get("https://api.example.com/v1?q=1"), None).await;
    assert_eq!((&v["ok"]["status"], sent.len(), sent[0].1), (&json!(200), 1, true));
    let (v, _) = run(&get("https://a.example.org/"), None).await;
    assert_eq!(v["ok"]["status"], 200);
    // Without the private-network grant the services are told so.
    let (_, sent) = run(&get("https://api.example.com/"), Some(&["http:api.example.com"])).await;
    assert!(!sent[0].1);

    for (url, grants) in [
        ("https://evil.example/", None),
        ("https://example.org/", None),
        ("https://api.example.com@evil.example/", None),
        ("https://u:p@api.example.com/", None),
        ("https://api.example.com.evil.example/", None),
        ("https://evil.example\\@api.example.com/", None),
        ("file:///etc/passwd", None),
        ("nonsense", None),
        // In the manifest, but not granted.
        ("https://api.example.com/", Some(&["http:*.example.org"] as &[_])),
        // Granted, but not in the manifest.
        ("https://evil.example/", Some(&["http:evil.example", "http:*"])),
    ] {
        let (v, sent) = run(&get(url), grants).await;
        assert!(v["error"].is_string() && sent.is_empty(), "{url}: {v}");
    }
}

#[tokio::test]
async fn rerouting_headers_are_refused() {
    let wat = relay("http", json!({"url": "https://api.example.com/", "headers": {"Host": "internal"}}));
    let s = sandbox(&wat);
    assert_eq!(s.run().await.unwrap()["error"], "the header Host cannot be set");
    assert!(s.host.requests.lock().unwrap().is_empty());
}

#[tokio::test]
async fn storage_and_secret_permissions() {
    let host = || FakeHost {
        secrets: [("TOKEN".into(), "s3cret".into()), ("OTHER".into(), "x".into())].into(),
        ..Default::default()
    };
    let run = async |wat: String, grants: Option<&[&str]>| {
        let s = sandbox_with(&wat, host(), Limits::default(), grants);
        (s.run().await.unwrap(), s)
    };
    assert_eq!(run(relay("secret", json!({"name": "TOKEN"})), None).await.0, json!({"ok": "s3cret"}));
    let (v, s) = run(relay("secret", json!({"name": "OTHER"})), None).await;
    assert!(v["error"].as_str().unwrap().contains("secret:OTHER"));
    assert!(s.host.log_text().contains("has not been granted"));
    assert!(run(relay("secret", json!({"name": "TOKEN"})), Some(&["storage"])).await.0["error"].is_string());

    let (v, s) = run(relay("kv_set", json!({"key": "a", "value": "1"})), None).await;
    assert_eq!(v, json!({"ok": null}));
    assert_eq!(s.host.kv.lock().unwrap()["test.guest/a"], "1");
    assert!(run(relay("kv_set", json!({"key": "a", "value": "1"})), Some(&[])).await.0["error"].is_string());
    assert!(run(relay("kv_get", json!({"key": ""})), None).await.0["error"].is_string());
    assert!(run(relay("kv_get", json!({"key": "k".repeat(300)})), None).await.0["error"].is_string());
    assert!(run(relay("kv_get", json!({"wrong": 1})), None).await.0["error"].is_string());
}

#[tokio::test]
async fn a_slow_host_call_leaves_the_guest_no_extra_time() {
    let host = FakeHost { delay: Duration::from_secs(30), ..Default::default() };
    let wat = relay("http", json!({"url": "https://api.example.com/", "timeout_ms": 60_000}));
    let s = sandbox_with(&wat, host, Limits::default(), None);
    let started = Instant::now();
    assert_eq!(s.method("action.run", Duration::from_secs(3)).await, Err(CallError::Timeout));
    assert!(started.elapsed() < Duration::from_secs(15));
    assert!(s.host.requests.lock().unwrap()[0].0.timeout_ms <= 2700);
}

#[tokio::test]
async fn method_permissions() {
    let s = sandbox_with(&ok_guest(), FakeHost::default(), Limits::default(), Some(&[]));
    let d = Duration::from_secs(5);
    assert_eq!(s.method("event", d).await, Err(CallError::NotPermitted("events")));
    assert_eq!(s.method("auth.authenticate", d).await, Err(CallError::NotPermitted("authenticate")));
    assert_eq!(s.method("notifier.send", d).await, Err(CallError::Unsupported("notifier.send".into())));
    let undeclared =
        s.runtime.call(&s.plugin, "action.run", json!({"action": "other"}), &Value::Null, d).await;
    assert_eq!(undeclared, Err(CallError::Unsupported("action.run".into())));
    assert_eq!(s.method("anything", d).await, Err(CallError::Unsupported("anything".into())));
    assert_eq!(s.plugin.consecutive_failures(), 0);
}

#[tokio::test]
async fn calls_do_not_share_state() {
    // Traps if a previous call left its mark in memory.
    let body = r#"
        (if (i32.load (i32.const 8192)) (then (unreachable)))
        (i32.store (i32.const 8192) (i32.const 1))
        (i64.const 0x1000000008)"#;
    let s = sandbox(&guest(r#"{"ok":7}"#, body));
    for _ in 0..3 {
        assert_eq!(s.run().await, Ok(json!(7)));
    }
}

#[tokio::test]
async fn one_plugin_cannot_take_every_slot() {
    let limits = Limits { fuel: u64::MAX, concurrency: 2, concurrency_per_plugin: 1, ..Limits::default() };
    let s = sandbox_with(&guest("", "(loop $l (br $l)) (unreachable)"), FakeHost::default(), limits, None);
    let good = s.runtime.load(&package(&ok_guest()), &[]).unwrap();
    let slow = Duration::from_secs(4);
    let quick = async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        s.runtime
            .call(&good, "action.run", json!({"action": "run"}), &Value::Null, Duration::from_secs(3))
            .await
    };
    let (a, b, c) =
        tokio::join!(s.method("action.run", slow), s.method("action.run", Duration::from_secs(1)), quick);
    assert_eq!((a, b, c), (Err(CallError::Timeout), Err(CallError::Busy), Ok(json!(7))));
}

#[test]
fn unusable_modules_are_refused_at_load() {
    let runtime = Runtime::new(FakeHost::default().arc(), Limits::default());
    let load = |wat: &str| runtime.load(&package(wat), &[]).unwrap_err().to_string();
    let exports = r#"(memory (export "memory") 1)
        (func (export "monitorly_alloc") (param i32) (result i32) (i32.const 0))
        (func (export "monitorly_call") (param i32 i32) (result i64) (i64.const 0))"#;
    let wasi = format!(r#"(module (import "wasi_snapshot_preview1" "fd_write" (func)) {exports})"#);
    assert!(load(&wasi).contains("wasi_snapshot_preview1.fd_write"));
    assert!(load(&format!(r#"(module (import "monitorly" "exec" (func)) {exports})"#)).contains("exec"));
    assert!(
        load(&format!(r#"(module (import "monitorly" "http" (func (param i64))) {exports})"#))
            .contains("http")
    );
    assert!(load(r#"(module (memory (export "memory") 1))"#).contains("monitorly_alloc"));
    assert!(load("(module)").contains("memory"));
    let start = format!("(module {exports} (func $s (loop $l (br $l))) (start $s))");
    assert!(runtime.load(&package(&start), &[]).is_err(), "start functions would run outside the limits");
    assert!(runtime.load(&package(&format!("(module {exports})")), &[]).is_ok());

    let mut broken = package("(module)");
    broken.wasm = b"\0asm\x01\0\0\0\xff\xff\xff".to_vec();
    assert!(runtime.load(&broken, &[]).is_err());
}
