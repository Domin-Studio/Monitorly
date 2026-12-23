mod common;

use std::time::Duration;

use common::*;
use futures_util::{SinkExt, StreamExt};
use monitorly_core::check::{CheckStatus, FailureKind};
use monitorly_monitoring::{CheckContext, Checker};
use monitorly_security::NetPolicy;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_tungstenite::tungstenite::Message;

#[tokio::test]
async fn every_network_check_obeys_the_policy() {
    let ctx = CheckContext { policy: NetPolicy::public_only(), ..context() };
    let game = |p: &str| json!({"type": "game", "protocol": p, "host": "127.0.0.1", "port": 27015});
    let db = |engine: &str, url: &str| json!({"type": "database", "engine": engine, "url": url});
    for v in [
        json!({"type": "tcp", "host": "127.0.0.1", "port": 22}),
        json!({"type": "tcp", "host": "localhost", "port": 22}),
        json!({"type": "udp", "host": "10.0.0.1", "port": 53}),
        json!({"type": "ping", "host": "192.168.0.1"}),
        json!({"type": "tls", "host": "::1"}),
        json!({"type": "dns", "name": "example.com", "resolver": "127.0.0.1:53"}),
        json!({"type": "websocket", "url": "ws://127.0.0.1/"}),
        game("source"),
        game("minecraft_java"),
        game("minecraft_bedrock"),
        game("fivem"),
        db("postgres", "postgres://u:p@127.0.0.1/"),
        db("mysql", "mysql://u:p@localhost/"),
        db("redis", "redis://10.1.1.1/"),
        db("mongodb", "mongodb://u:p@169.254.169.254/"),
        json!({"type": "steps", "steps": [{"name": "a", "request": {"url": "http://127.0.0.1/"}}]}),
    ] {
        let o = Checker::new().run(&spec(v.clone()), &ctx).await;
        assert_eq!((o.status, o.failure), (CheckStatus::Down, Some(FailureKind::Blocked)), "{v} {o:?}");
        assert!(!o.message.contains("u:p"));
    }
}

#[tokio::test]
async fn passive_and_plugin_checks_are_refused() {
    let o = run(json!({"type": "heartbeat", "interval_secs": 60, "grace_secs": 1})).await;
    assert_down(&o, FailureKind::Internal, "Heartbeat");
    let o = run(json!({"type": "plugin", "plugin_id": "x"})).await;
    assert_down(&o, FailureKind::Internal, "Plugin checks only run on the Monitorly server");
}

#[tokio::test]
async fn tcp_send_and_expect() {
    let addr = tcp(|mut s| async move {
        let mut buf = [0; 64];
        let n = s.read(&mut buf).await.unwrap_or(0);
        if &buf[..n] == b"PING\r\n" {
            // Split across writes: the match must span reads.
            let _ = s.write_all(b"+PO").await;
            tokio::time::sleep(Duration::from_millis(30)).await;
            let _ = s.write_all(b"NG\r\n").await;
        }
    })
    .await;
    let spec = |send: &str, expect: &str| json!({"type": "tcp", "host": "127.0.0.1", "port": addr.port(), "send": send, "expect": expect});
    let o = run(json!({"type": "tcp", "host": "localhost", "port": addr.port()})).await;
    assert_up(&o);
    assert!(o.latency_ms.is_some());
    assert_up(&run(spec("PING\\r\\n", "+PONG")).await);
    let o = run(spec("PING\\r\\n", "+OK")).await;
    assert_down(&o, FailureKind::Assertion, "Expected a reply containing `+OK`, got `+PONG`");
    assert_down(&run(spec("QUIT", "+OK")).await, FailureKind::Assertion, "got nothing");
    let o = run(json!({"type": "tcp", "host": "127.0.0.1", "port": closed_port().await})).await;
    assert_down(&o, FailureKind::Connect, "connection refused");

    let silent = tcp(|s| async move {
        tokio::time::sleep(Duration::from_secs(30)).await;
        drop(s);
    })
    .await;
    let o =
        run_briefly(json!({"type": "tcp", "host": "127.0.0.1", "port": silent.port(), "expect": "x"})).await;
    assert_down(&o, FailureKind::Timeout, "while waiting for the expected reply");
    let flood = tcp(|mut s| async move { while s.write_all(&[b'x'; 4096]).await.is_ok() {} }).await;
    let o = run(json!({"type": "tcp", "host": "127.0.0.1", "port": flood.port(), "expect": "y"})).await;
    assert_down(&o, FailureKind::Assertion, "Expected a reply containing `y`");
}

#[tokio::test]
async fn udp_request_and_reply() {
    let addr = udp(|p| if p == b"\x01\x02" { vec![b"\xca\xfe!".to_vec()] } else { vec![] }).await;
    let spec = |payload: &str, expect: Value| json!({"type": "udp", "host": "127.0.0.1", "port": addr.port(), "payload": payload, "hex": true, "expect": expect});
    let o = run(spec("01 02", Value::Null)).await;
    assert_up(&o);
    assert_eq!(o.details["response_bytes"], 3);
    assert_up(&run(spec("0102", json!("CAFE"))).await);
    assert_down(&run(spec("0102", json!("beef"))).await, FailureKind::Assertion, "got `cafe21`");
    assert_down(&run(spec("zz", Value::Null)).await, FailureKind::Protocol, "hexadecimal");
    assert_eq!(run_briefly(spec("ff", Value::Null)).await.failure, Some(FailureKind::Timeout));
}

#[tokio::test]
async fn lost_datagrams_are_sent_again() {
    let count = std::sync::atomic::AtomicUsize::new(0);
    let addr = udp(move |_| {
        if count.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
            vec![]
        } else {
            vec![b"ok".to_vec()]
        }
    })
    .await;
    let ctx = CheckContext { timeout: Duration::from_millis(1500), ..context() };
    let v = json!({"type": "udp", "host": "127.0.0.1", "port": addr.port(), "payload": "x"});
    let o = Checker::new().run(&spec(v), &ctx).await;
    assert_up(&o);
    assert!(o.latency_ms.unwrap() < 400.0, "the wait for the lost packet does not count: {o:?}");
}

#[tokio::test]
async fn pings_this_machine() {
    let o = run(json!({"type": "ping", "host": "127.0.0.1", "count": 2})).await;
    assert_up(&o);
    assert_eq!((&o.details["packets_received"], &o.details["loss_pct"]), (&json!(2), &json!(0.0)));
}

#[tokio::test]
async fn websocket_echo() {
    let addr = tcp(|s| async move {
        let Ok(mut ws) = tokio_tungstenite::accept_async(s).await else { return };
        let _ = ws.send(Message::text("welcome")).await;
        while let Some(Ok(m)) = ws.next().await {
            if m.is_text() {
                let _ = ws.send(m).await;
            }
        }
    })
    .await;
    let spec = |extra: Value| {
        let mut v = json!({"type": "websocket", "url": format!("ws://{addr}/live?token=1")});
        v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        v
    };
    let o = run(spec(json!({}))).await;
    assert_up(&o);
    assert_eq!(o.details["status_code"], 101);
    assert_up(
        &run(spec(
            json!({"send": "hi there", "expect": "there", "headers": [{"name": "X-A", "value": "1"}]}),
        ))
        .await,
    );
    assert_eq!(run_briefly(spec(json!({"expect": "never"}))).await.failure, Some(FailureKind::Timeout));

    let plain = http(|_| response("404 Not Found", "", "")).await;
    let o = run(json!({"type": "websocket", "url": format!("ws://{plain}/")})).await;
    assert_down(&o, FailureKind::Status, "answered with status 404 instead of a WebSocket");
    let closes = tcp(|s| async move {
        if let Ok(mut ws) = tokio_tungstenite::accept_async(s).await {
            let _ = ws.close(None).await;
        }
    })
    .await;
    let o = run(json!({"type": "websocket", "url": format!("ws://{closes}/"), "expect": "x"})).await;
    assert_down(&o, FailureKind::Assertion, "got nothing");
    let huge = tcp(|s| async move {
        if let Ok(mut ws) = tokio_tungstenite::accept_async(s).await {
            let _ = ws.send(Message::binary(vec![0; 3 << 20])).await;
        }
    })
    .await;
    let o = run(json!({"type": "websocket", "url": format!("ws://{huge}/"), "expect": "x"})).await;
    assert_down(&o, FailureKind::Protocol, "larger than 1 MiB");
}

#[tokio::test]
async fn websocket_over_tls() {
    let ca = Authority::new();
    let acceptor = ca.acceptor("localhost", 60, &[]);
    let addr = tcp(move |s| {
        let acceptor = acceptor.clone();
        async move {
            let Ok(s) = acceptor.accept(s).await else { return };
            if let Ok(mut ws) = tokio_tungstenite::accept_async(s).await {
                while ws.next().await.is_some_and(|m| m.is_ok()) {}
            }
        }
    })
    .await;
    let v = |verify: bool| json!({"type": "websocket", "url": format!("wss://localhost:{}/", addr.port()), "verify_tls": verify});
    assert_up(&ca.checker().run(&spec(v(true)), &context()).await);
    assert_down(&run(v(true)).await, FailureKind::Tls, "not trusted");
    assert_up(&run(v(false)).await);
}

#[tokio::test]
async fn tls_verdicts() {
    let ca = Authority::new();
    let serve = async |name: &str, days: i64| https(ca.acceptor(name, days, &[]), String::new()).await.port();
    let v = |port: u16, extra: Value| {
        let mut v = json!({"type": "tls", "host": "127.0.0.1", "port": port, "server_name": "site.test"});
        v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        spec(v)
    };
    let ctx = context();
    let checker = ca.checker();
    let good = serve("site.test", 60).await;
    let o = checker.run(&v(good, json!({})), &ctx).await;
    assert_up(&o);
    assert_eq!((&o.details["days_left"], &o.details["tls_version"]), (&json!(60), &json!("TLS 1.3")));
    assert_eq!(o.details["cert_subject"], "site.test");
    let o = checker.run(&v(good, json!({"warn_days": 90})), &ctx).await;
    assert_eq!((o.status, o.failure), (CheckStatus::Degraded, Some(FailureKind::Expiry)));
    let o = checker.run(&v(good, json!({"warn_days": 90, "critical_days": 61})), &ctx).await;
    assert_down(&o, FailureKind::Expiry, "The certificate expires in 60 days");
    let o = checker.run(&v(good, json!({"server_name": "other.test"})), &ctx).await;
    assert_down(&o, FailureKind::Tls, "The certificate is not valid for other.test");
    assert_eq!(o.details["days_left"], 60);
    assert_down(&Checker::new().run(&v(good, json!({})), &ctx).await, FailureKind::Tls, "not trusted");
    assert_up(&Checker::new().run(&v(good, json!({"verify_chain": false})), &ctx).await);

    let expired = serve("site.test", -2).await;
    for verify in [true, false] {
        let o = checker.run(&v(expired, json!({"verify_chain": verify})), &ctx).await;
        assert_down(&o, FailureKind::Expiry, "The certificate expired on");
        assert_eq!(o.details["days_left"], -2);
    }
    let silent = tcp(|s| async move {
        tokio::time::sleep(Duration::from_secs(30)).await;
        drop(s);
    })
    .await;
    let o = run_briefly(json!({"type": "tls", "host": "127.0.0.1", "port": silent.port()})).await;
    assert_down(&o, FailureKind::Timeout, "while negotiating TLS");
    let rude = tcp(|mut s| async move {
        let _ = s.write_all(b"220 mail ready\r\n").await;
        let _ = s.read(&mut [0; 512]).await;
    })
    .await;
    let o = run(json!({"type": "tls", "host": "127.0.0.1", "port": rude.port()})).await;
    assert_down(&o, FailureKind::Tls, "");
}

/// Builds a DNS answer: question echoed, `answers` as (type, rdata) for the queried name.
fn dns_reply(query: &[u8], rcode: u8, answers: &[(u16, Vec<u8>)]) -> Vec<u8> {
    let end = 12 + query[12..].iter().position(|b| *b == 0).unwrap() + 5;
    let mut r = query[..2].to_vec();
    r.extend([0x81, 0x80 | rcode, 0, 1, 0, answers.len() as u8, 0, 0, 0, 0]);
    r.extend(&query[12..end]);
    for (kind, data) in answers {
        r.extend([0xc0, 12]);
        r.extend(kind.to_be_bytes());
        r.extend([0, 1, 0, 0, 0, 60]);
        r.extend((data.len() as u16).to_be_bytes());
        r.extend(data);
    }
    r
}

#[tokio::test]
async fn dns_with_a_custom_resolver() {
    let addr = udp(|q| {
        let first = &q[13..13 + usize::from(q[12])];
        let end = 12 + q[12..].iter().position(|b| *b == 0).unwrap();
        let kind = u16::from_be_bytes([q[end + 1], q[end + 2]]);
        vec![match (first, kind) {
            (b"web", 1) => dns_reply(q, 0, &[(1, vec![192, 0, 2, 1]), (1, vec![192, 0, 2, 2])]),
            (b"web", 15) => dns_reply(q, 0, &[(15, b"\0\x0a\x02mx\x04test\0".to_vec())]),
            (b"web", 16) => dns_reply(q, 0, &[(16, b"\x03abc\x03def".to_vec())]),
            (b"fail", _) => dns_reply(q, 2, &[]),
            (b"junk", _) => vec![1, 2, 3],
            (b"gone", _) => dns_reply(q, 3, &[]),
            _ => dns_reply(q, 0, &[]),
        }]
    })
    .await;
    let query = |name: &str, record: &str, expected: Value, exact: bool| json!({"type": "dns", "name": name, "record": record, "resolver": addr.to_string(), "expected": expected, "exact": exact});
    let o = run(query("web.test", "A", json!([]), false)).await;
    assert_up(&o);
    assert_eq!(o.details["records"], json!(["192.0.2.1", "192.0.2.2"]));
    assert_up(&run(query("web.test", "A", json!(["192.0.2.2"]), false)).await);
    assert_up(&run(query("web.test", "A", json!(["192.0.2.2", "192.0.2.1"]), true)).await);
    let o = run(query("web.test", "A", json!(["192.0.2.2"]), true)).await;
    assert_down(&o, FailureKind::Assertion, "Unexpected A record: 192.0.2.1");
    let o = run(query("web.test", "A", json!(["192.0.2.9"]), false)).await;
    assert_down(
        &o,
        FailureKind::Assertion,
        "Expected A record 192.0.2.9 is missing; found 192.0.2.1, 192.0.2.2",
    );
    assert_up(&run(query("web.test", "MX", json!(["mx.test"]), true)).await);
    assert_up(&run(query("web.test", "TXT", json!(["abcdef"]), true)).await);
    assert_down(
        &run(query("gone.test", "A", json!([]), false)).await,
        FailureKind::Dns,
        "gone.test does not exist",
    );
    assert_down(
        &run(query("bare.test", "A", json!([]), false)).await,
        FailureKind::Dns,
        "bare.test has no A records",
    );
    assert_down(&run(query("fail.test", "A", json!([]), false)).await, FailureKind::Dns, "failed to answer");
    let o = run_briefly(query("junk.test", "A", json!([]), false)).await;
    assert_eq!(o.status, CheckStatus::Down);
    let o = run(json!({"type": "dns", "name": "a.test", "resolver": "dns.google"})).await;
    assert_down(&o, FailureKind::Dns, "`dns.google` is not a resolver address");
}
