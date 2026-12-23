//! The bundled HTTP client against local listeners.

use std::collections::BTreeMap;

use monitorly_plugins::{HttpClient, HttpRequest};
use monitorly_security::NetPolicy;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

/// Answers every connection with `response` and returns the base URL.
async fn serve(response: String) -> String {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut s, _)) = l.accept().await {
            let mut buf = [0; 4096];
            let _ = s.read(&mut buf).await;
            let _ = s.write_all(response.as_bytes()).await;
        }
    });
    url
}

fn request(url: &str) -> HttpRequest {
    HttpRequest {
        method: "GET".into(),
        url: url.into(),
        headers: BTreeMap::from([("accept".into(), "text/plain".into())]),
        body: None,
        timeout_ms: 3000,
    }
}

fn client() -> HttpClient {
    HttpClient::new(NetPolicy::public_only(), 1000).unwrap()
}

#[tokio::test]
async fn private_addresses_need_the_permission() {
    let url = serve("HTTP/1.1 200 OK\r\nX-A: 1\r\nX-A: 2\r\ncontent-length: 2\r\n\r\nhi".into()).await;
    assert!(client().send(request(&url), false).await.unwrap_err().contains("restricted"));
    let by_name = url.replace("127.0.0.1", "localhost");
    assert!(client().send(request(&by_name), false).await.unwrap_err().contains("restricted"));
    let r = client().send(request(&url), true).await.unwrap();
    assert_eq!((r.status, r.body.as_str(), r.headers["x-a"].as_str()), (200, "hi", "1, 2"));
}

#[tokio::test]
async fn redirects_are_returned_not_followed() {
    let url =
        serve("HTTP/1.1 302 Found\r\nlocation: http://127.0.0.1:1/\r\ncontent-length: 0\r\n\r\n".into())
            .await;
    let r = client().send(request(&url), true).await.unwrap();
    assert_eq!((r.status, r.headers["location"].as_str()), (302, "http://127.0.0.1:1/"));
}

#[tokio::test]
async fn bodies_are_bounded_and_errors_hide_the_url() {
    let url = serve(format!("HTTP/1.1 200 OK\r\ncontent-length: 5000\r\n\r\n{}", "x".repeat(5000))).await;
    assert!(client().send(request(&url), true).await.unwrap_err().contains("larger than"));
    let metadata = client().send(request("http://169.254.169.254/latest"), true).await.unwrap_err();
    assert!(metadata.contains("metadata"));
    let e = client().send(request("http://127.0.0.1:1/?token=s3cret"), true).await.unwrap_err();
    assert!(!e.contains("s3cret"), "{e}");
}
