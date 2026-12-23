//! Checks against the real internet: `cargo test -p monitorly-monitoring --test live -- --ignored`

mod common;

use common::*;
use monitorly_core::check::{CheckOutcome, FailureKind};
use monitorly_monitoring::{CheckContext, Checker};
use monitorly_security::NetPolicy;
use serde_json::{Value, json};

async fn live(v: Value) -> CheckOutcome {
    let ctx = CheckContext { policy: NetPolicy::public_only(), ..context() };
    Checker::new().run(&spec(v), &ctx).await
}

#[tokio::test]
#[ignore = "needs internet access"]
async fn http() {
    let o =
        live(json!({"type": "http", "url": "http://github.com/", "expect_final_url": "https://github.com"}))
            .await;
    assert_up(&o);
    assert_eq!(o.details["redirects"], 1);
    assert!(o.details["cert_expires_at"].as_i64().unwrap() > monitorly_core::now_ms());
    let body = json!([{"source": "body", "op": "contains", "value": "Example Domain"}]);
    assert_up(&live(json!({"type": "http", "url": "https://example.com", "assertions": body})).await);
}

#[tokio::test]
#[ignore = "needs internet access"]
async fn dns() {
    assert_up(&live(json!({"type": "dns", "name": "example.com"})).await);
    let mx = json!({"type": "dns", "name": "gmail.com", "record": "MX", "resolver": "1.1.1.1", "expected": ["gmail-smtp-in.l.google.com"]});
    assert_up(&live(mx).await);
    let ptr = json!({"type": "dns", "name": "8.8.8.8", "record": "PTR", "resolver": "8.8.8.8:53", "expected": ["dns.google"], "exact": true});
    assert_up(&live(ptr).await);
    assert_down(
        &live(json!({"type": "dns", "name": "nothing.invalid"})).await,
        FailureKind::Dns,
        "does not exist",
    );
}

#[tokio::test]
#[ignore = "needs internet access"]
async fn tls() {
    let o = live(json!({"type": "tls", "host": "example.com", "warn_days": 5})).await;
    assert_up(&o);
    let o =
        live(json!({"type": "tls", "host": "1.1.1.1", "server_name": "wrong.example", "warn_days": 5})).await;
    assert_down(&o, FailureKind::Tls, "");
}

#[tokio::test]
#[ignore = "needs internet access"]
async fn domain() {
    let o = live(json!({"type": "domain", "domain": "github.com"})).await;
    assert_up(&o);
    assert!(o.details["registrar"].is_string() && o.details["domain_expires_at"].is_i64());
    let o = live(json!({"type": "domain", "domain": "denic.de"})).await;
    assert_down(&o, FailureKind::Protocol, "The .de registry does not offer RDAP");
}

#[tokio::test]
#[ignore = "needs internet access"]
async fn ping() {
    assert_up(&live(json!({"type": "ping", "host": "one.one.one.one"})).await);
}
