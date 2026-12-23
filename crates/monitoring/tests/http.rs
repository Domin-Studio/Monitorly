mod common;

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use common::*;
use monitorly_core::check::{CheckStatus, FailureKind};
use monitorly_monitoring::{CheckContext, Checker};
use monitorly_security::NetPolicy;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn get(url: String) -> Value {
    json!({"type": "http", "url": url})
}

fn with(mut spec: Value, extra: Value) -> Value {
    for (k, v) in extra.as_object().unwrap() {
        spec[k] = v.clone();
    }
    spec
}

#[tokio::test]
async fn reports_details_and_sends_the_request() {
    let seen = Arc::new(Mutex::new(String::new()));
    let log = seen.clone();
    let addr = http(move |r| {
        *log.lock().unwrap() = r.to_owned();
        response("201 Created", "X-Mode: blue\r\n", r#"{"ok":true,"n":3}"#)
    })
    .await;
    let o = run(json!({
        "type": "http", "url": format!("http://{addr}/a?key=hunter2"), "method": "POST", "body": "{\"q\":1}",
        "headers": [{"name": "X-Custom", "value": "1"}, {"name": "Content-Length", "value": "999"}],
        "auth": {"kind": "basic", "username": "u", "password": "p"},
        "assertions": [
            {"source": "json", "path": "n", "op": "equals", "value": "3"},
            {"source": "header", "path": "X-MODE", "op": "equals", "value": "blue"},
            {"source": "status", "op": "equals", "value": "201"},
            {"source": "latency_ms", "op": "less_than", "value": "5000"},
        ],
    }))
    .await;
    assert_up(&o);
    assert_eq!(o.message, "201 Created");
    assert_eq!(o.details["status_code"], 201);
    assert_eq!(o.details["final_url"], format!("http://{addr}/a"));
    assert_eq!(o.details["response_bytes"], 17);
    assert!(o.latency_ms.unwrap() > 0.0 && o.details["ttfb_ms"].as_f64().is_some());
    let request = seen.lock().unwrap().to_lowercase();
    assert!(request.starts_with("post /a?key=hunter2 http/1.1\r\n"), "{request}");
    for line in [
        &format!("host: {addr}"),
        "authorization: basic dtpw",
        "x-custom: 1",
        "content-type: application/json",
        "content-length: 7",
        "user-agent: monitorly/",
    ] {
        assert!(request.contains(line), "{line} is missing in {request}");
    }
}

#[tokio::test]
async fn status_and_assertion_failures() {
    let addr = http(|r| {
        if r.contains("/down") {
            response("503 Unavailable", "", "")
        } else {
            response("200 OK", "", "hello")
        }
    })
    .await;
    let o = run(get(format!("http://{addr}/down"))).await;
    assert_down(&o, FailureKind::Status, "Expected status 200-299, got 503");
    assert_eq!(o.details["status_code"], 503);
    assert!(o.latency_ms.is_some());
    assert_up(
        &run(with(get(format!("http://{addr}/down")), json!({"expected_status": ["200", "500-599"]}))).await,
    );
    let bye = json!({"assertions": [{"source": "body", "op": "contains", "value": "bye"}]});
    let o = run(with(get(format!("http://{addr}/")), bye)).await;
    assert_down(&o, FailureKind::Assertion, "Expected body to contain `bye`");
}

#[tokio::test]
async fn redirects_are_followed_without_leaking_credentials() {
    let seen = Arc::new(Mutex::new(String::new()));
    let log = seen.clone();
    let other = http(move |r| {
        *log.lock().unwrap() = r.to_lowercase();
        response("200 OK", "", "")
    })
    .await
    .port();
    let first = http(move |r| {
        let sent = r.to_lowercase();
        assert!(sent.contains("x-token: s3cret") && sent.contains("authorization: bearer t"));
        let headers = if r.contains("/same") {
            "Set-Cookie: sid=1; Path=/\r\nLocation: /next\r\n".to_owned()
        } else {
            assert!(
                !r.starts_with("GET /next") || sent.contains("cookie: sid=1"),
                "cookies must be returned"
            );
            format!("Location: http://localhost:{other}/landed\r\n")
        };
        response("302 Found", &headers, "")
    })
    .await;
    let spec = with(
        get(format!("http://{first}/same")),
        json!({
            "method": "POST", "body": "x",
            "auth": {"kind": "bearer", "token": "t"},
            "headers": [{"name": "X-Token", "value": "s3cret", "sensitive": true}, {"name": "X-Plain", "value": "1"}],
            "expect_final_url": format!("http://localhost:{other}/landed"),
        }),
    );
    // The credential assertion inside the first server also covers the second hop to the same origin.
    let o = run(spec.clone()).await;
    assert_up(&o);
    assert_eq!(o.details["redirects"], 2);
    let landed = seen.lock().unwrap().clone();
    assert!(landed.starts_with("get /landed") && landed.contains("x-plain: 1"), "{landed}");
    assert!(!landed.contains("s3cret") && !landed.contains("bearer") && !landed.contains("sid="), "{landed}");

    let o = run(with(spec.clone(), json!({"expect_final_url": "http://elsewhere.test/"}))).await;
    assert_down(&o, FailureKind::Assertion, "Expected the final URL to start with http://elsewhere.test/");
    let o = run(with(spec.clone(), json!({"max_redirects": 1}))).await;
    assert_down(&o, FailureKind::Protocol, "Stopped after 1 redirects");
    let o = run(with(
        spec,
        json!({"follow_redirects": false, "expected_status": ["302"], "expect_final_url": null}),
    ))
    .await;
    assert_up(&o);
}

#[tokio::test]
async fn private_targets_are_blocked() {
    let ctx = CheckContext { policy: NetPolicy::public_only(), ..context() };
    let addr = http(|_| response("200 OK", "", "")).await;
    let port = addr.port();
    for url in [
        format!("http://127.0.0.1:{port}/"),
        format!("http://localhost:{port}/"),
        format!("http://2130706433:{port}/"),
        format!("http://[::ffff:127.0.0.1]:{port}/"),
        "http://169.254.169.254/latest/meta-data/".into(),
        "https://10.0.0.1/".into(),
    ] {
        let o = Checker::new().run(&spec(get(url)), &ctx).await;
        assert_down(&o, FailureKind::Blocked, "");
    }
}

#[tokio::test]
async fn redirects_to_private_addresses_are_blocked() {
    // The first server is explicitly allowed; everything else on this machine and in the LAN is not.
    let policy = NetPolicy { allowed: vec!["127.0.0.1/32".parse().unwrap()], ..NetPolicy::default() };
    let ctx = CheckContext { policy, ..context() };
    for target in ["http://127.0.0.2/", "http://10.0.0.1/admin", "http://169.254.169.254/", "http://[::1]/"] {
        let addr = http(move |_| response("302 Found", &format!("Location: {target}\r\n"), "")).await;
        let o = Checker::new().run(&spec(get(format!("http://{addr}/"))), &ctx).await;
        assert_down(&o, FailureKind::Blocked, "");
    }
    let addr = http(|_| response("302 Found", "Location: file:///etc/passwd\r\n", "")).await;
    let o = Checker::new().run(&spec(get(format!("http://{addr}/"))), &ctx).await;
    assert_down(&o, FailureKind::Protocol, "redirected to an address that is not valid");
}

#[tokio::test]
async fn oversized_and_endless_bodies_are_cut_off() {
    // No length and no end: the check must stop reading on its own.
    let addr = tcp(|mut s| async move {
        read_request(&mut s).await;
        let _ = s.write_all(b"HTTP/1.1 200 OK\r\n\r\nstart").await;
        while s.write_all(&[b'x'; 65536]).await.is_ok() {}
    })
    .await;
    let start = json!({"assertions": [{"source": "body", "op": "contains", "value": "start"}]});
    let o = run(with(get(format!("http://{addr}/")), start)).await;
    assert_up(&o);
    assert_eq!((&o.details["response_bytes"], &o.details["body_truncated"]), (&json!(1048576), &json!(true)));
    let end = json!({"assertions": [{"source": "json", "path": "a", "op": "exists"}]});
    let o = run(with(get(format!("http://{addr}/")), end)).await;
    assert_down(&o, FailureKind::Assertion, "too large to read as JSON");
}

#[tokio::test]
async fn compressed_bodies_are_decoded_within_the_limit() {
    use std::io::Write;
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    gz.write_all(b"needle").unwrap();
    gz.write_all(&vec![0; 50 << 20]).unwrap();
    let bomb = Arc::new(gz.finish().unwrap());
    let addr = tcp(move |mut s| {
        let bomb = bomb.clone();
        async move {
            read_request(&mut s).await;
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\n\r\n",
                bomb.len()
            );
            let _ = s.write_all(head.as_bytes()).await;
            let _ = s.write_all(&bomb).await;
        }
    })
    .await;
    let needle = json!({"assertions": [{"source": "body", "op": "contains", "value": "needle"}]});
    let o = run(with(get(format!("http://{addr}/")), needle)).await;
    assert_up(&o);
    assert_eq!(o.details["response_bytes"], 1048576);
}

#[tokio::test]
async fn broken_servers() {
    let garbage = tcp(|mut s| async move {
        let _ = s.write_all(b"SSH-2.0-OpenSSH_9.6\r\n").await;
        let _ = s.read(&mut [0; 1024]).await;
    })
    .await;
    assert_down(&run(get(format!("http://{garbage}/"))).await, FailureKind::Protocol, "valid HTTP");
    let short = http(|_| "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nabc".into()).await;
    assert_eq!(run(get(format!("http://{short}/"))).await.status, CheckStatus::Down);
    let silent = tcp(|s| async move {
        tokio::time::sleep(Duration::from_secs(30)).await;
        drop(s);
    })
    .await;
    let o = run_briefly(get(format!("http://{silent}/"))).await;
    assert_down(&o, FailureKind::Timeout, "Timed out after 400 ms while waiting for the response");
    let port = closed_port().await;
    assert_down(
        &run(get(format!("http://127.0.0.1:{port}/"))).await,
        FailureKind::Connect,
        "connection refused",
    );
    assert_down(
        &run(get("http://name.invalid/".into())).await,
        FailureKind::Dns,
        "Could not resolve name.invalid",
    );
    for bad in ["ftp://x/", "nonsense", "http://"] {
        assert_eq!(run(get(bad.into())).await.failure, Some(FailureKind::Protocol));
    }
    let header = json!({"headers": [{"name": "X-A", "value": "a\r\nX-B: b"}]});
    let o = run(with(get(format!("http://{short}/")), header)).await;
    assert_down(&o, FailureKind::Protocol, "Header `X-A` is not valid");
}

#[tokio::test]
async fn https_reports_and_judges_certificates() {
    let ca = Authority::new();
    let ctx = context();
    let page = || response("200 OK", "", "ok");
    let healthy = https(ca.acceptor("localhost", 60, &[b"http/1.1"]), page()).await;
    let url = |port: u16| get(format!("https://localhost:{port}/"));
    let o = ca.checker().run(&spec(url(healthy.port())), &ctx).await;
    assert_up(&o);
    assert_eq!(o.details["cert_issuer"], "Test Authority");
    assert_eq!(o.details["cert_days_left"], 60);
    assert!(o.details["cert_expires_at"].as_i64().unwrap() > monitorly_core::now_ms());
    assert!(o.details.contains_key("tls_ms"));

    let o = Checker::new().run(&spec(url(healthy.port())), &ctx).await;
    assert_down(&o, FailureKind::Tls, "issuer Test Authority is not trusted");
    let o = Checker::new().run(&spec(with(url(healthy.port()), json!({"verify_tls": false}))), &ctx).await;
    assert_up(&o);
    let o = ca.checker().run(&spec(get(format!("https://{healthy}/"))), &ctx).await;
    assert_down(&o, FailureKind::Tls, "not valid for 127.0.0.1");

    let soon = https(ca.acceptor("localhost", 5, &[]), page()).await;
    let o = ca.checker().run(&spec(url(soon.port())), &ctx).await;
    assert_eq!((o.status, o.failure), (CheckStatus::Degraded, Some(FailureKind::Expiry)));
    assert_eq!(o.message, "The certificate expires in 5 days");
    let o = ca.checker().run(&spec(with(url(soon.port()), json!({"cert_warn_days": null}))), &ctx).await;
    assert_up(&o);
    assert!(!o.details.contains_key("cert_expires_at"));

    let expired = https(ca.acceptor("localhost", -3, &[]), page()).await;
    let o = ca.checker().run(&spec(url(expired.port())), &ctx).await;
    assert_down(&o, FailureKind::Expiry, "The certificate expired on");
    assert_eq!(o.details["cert_days_left"], -3);

    let plain = tcp(|mut s| async move {
        let _ = s.read(&mut [0; 1024]).await;
        let _ = s.write_all(response("400 Bad Request", "", "plain HTTP").as_bytes()).await;
    })
    .await;
    let o = ca.checker().run(&spec(url(plain.port())), &ctx).await;
    assert_down(&o, FailureKind::Tls, "The server did not answer with TLS");
}

#[tokio::test]
async fn http2_is_negotiated() {
    let ca = Authority::new();
    let acceptor = ca.acceptor("localhost", 60, &[b"h2"]);
    let addr = tcp(move |s| {
        let acceptor = acceptor.clone();
        async move {
            let s = acceptor.accept(s).await.unwrap();
            let service = hyper::service::service_fn(|r: hyper::Request<hyper::body::Incoming>| async move {
                let seen = format!("{:?} {}", r.version(), r.uri());
                Ok::<_, std::convert::Infallible>(hyper::Response::new(http_body_util::Full::new(
                    bytes::Bytes::from(seen),
                )))
            });
            let _ = hyper::server::conn::http2::Builder::new(hyper_util::rt::TokioExecutor::new())
                .serve_connection(hyper_util::rt::TokioIo::new(s), service)
                .await;
        }
    })
    .await;
    let host = format!("virtual.test:{}", addr.port());
    let o = ca
        .checker()
        .run(
            &spec(json!({
                "type": "http", "url": format!("https://localhost:{}/x?y=1", addr.port()),
                "headers": [{"name": "Host", "value": host}],
                "assertions": [{"source": "body", "op": "equals", "value": format!("HTTP/2.0 https://{host}/x?y=1")}],
            })),
            &context(),
        )
        .await;
    assert_up(&o);
}

#[tokio::test]
async fn steps_pass_values_and_cookies_on() {
    let addr = http(|r| {
        if r.starts_with("POST /login") {
            response(
                "200 OK",
                "Set-Cookie: sid=abc; HttpOnly\r\nX-Next: /me\r\n",
                r#"{"token":"t0k3n","id":7}"#,
            )
        } else if r.starts_with("GET /me/7")
            && r.contains("cookie: sid=abc")
            && r.contains("authorization: Bearer t0k3n")
        {
            response("200 OK", "", "name=Ada")
        } else {
            response("403 Forbidden", "", "")
        }
    })
    .await;
    let login = json!({"name": "Log in", "request": {"url": format!("http://{addr}/login"), "method": "POST"}, "extract": [
        {"var": "token", "source": "json", "path": "token"},
        {"var": "id", "source": "json", "path": "$.id"},
        {"var": "next", "source": "header", "path": "x-next"},
    ]});
    let me = json!({"name": "Profile", "request": {
        "url": format!("http://{addr}{{{{var:next}}}}/{{{{var:id}}}}"),
        "auth": {"kind": "bearer", "token": "{{var:token}}"},
        "assertions": [{"source": "body", "op": "contains", "value": "Ada"}],
    }, "extract": [{"var": "name", "source": "body", "path": "name=(\\w+)"}]});
    let o = run(json!({"type": "steps", "steps": [login, me]})).await;
    assert_up(&o);
    assert_eq!(o.message, "2 steps passed");
    let steps = o.details["steps"].as_array().unwrap();
    assert_eq!(
        (steps.len(), &steps[1]["name"], &steps[1]["status_code"]),
        (2, &json!("Profile"), &json!(200))
    );

    // Values taken from responses may be credentials, so messages show the template instead.
    let mut secret = me.clone();
    secret["request"]["assertions"][0]["value"] = json!("{{var:token}}");
    let o = run(json!({"type": "steps", "steps": [login, secret, me]})).await;
    assert_down(&o, FailureKind::Assertion, "Step 2 (Profile): Expected body to contain `{{var:token}}`");
    assert_eq!(o.details["steps"].as_array().unwrap().len(), 2, "later steps do not run");
    assert!(!serde_json::to_string(&o).unwrap().contains("t0k3n"));

    let o = run(json!({"type": "steps", "steps": [me]})).await;
    assert_down(
        &o,
        FailureKind::Protocol,
        "Step 1 (Profile): Variable `next` was not set by an earlier step",
    );
    let mut missing = login.clone();
    missing["extract"][0]["path"] = json!("nope");
    let o = run(json!({"type": "steps", "steps": [missing]})).await;
    assert_down(&o, FailureKind::Assertion, "Could not read `token` from the response");
}

#[tokio::test]
async fn steps_report_what_finished_before_the_deadline() {
    let addr = tcp(|mut s| async move {
        if read_request(&mut s).await.contains("/slow") {
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
        let _ = s.write_all(response("200 OK", "", "").as_bytes()).await;
    })
    .await;
    let step = |name: &str| json!({"name": name, "request": {"url": format!("http://{addr}/{name}")}});
    let o = run_briefly(json!({"type": "steps", "steps": [step("fast"), step("slow")]})).await;
    assert_down(&o, FailureKind::Timeout, "Step 2 (slow): Timed out");
    assert_eq!(o.details["steps"][0]["status"], "up");
}
