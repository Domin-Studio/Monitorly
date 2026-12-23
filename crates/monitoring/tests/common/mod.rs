//! Fake servers on loopback. Nothing here touches the internet.
#![allow(dead_code)]

use std::{future::Future, net::SocketAddr, sync::Arc, time::Duration};

use monitorly_core::check::{CheckOutcome, CheckSpec, CheckStatus, FailureKind};
use monitorly_monitoring::{CertificateDer, CheckContext, Checker, LocalAccess};
use monitorly_security::NetPolicy;
use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, IsCa, KeyPair};
use serde_json::Value;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream, UdpSocket},
};
use tokio_rustls::TlsAcceptor;

pub fn context() -> CheckContext {
    CheckContext {
        policy: NetPolicy::permissive(),
        timeout: Duration::from_secs(8),
        local: LocalAccess::default(),
    }
}

pub fn spec(v: Value) -> CheckSpec {
    serde_json::from_value(v).unwrap()
}

pub async fn run(v: Value) -> CheckOutcome {
    Checker::new().run(&spec(v), &context()).await
}

/// Runs with a short deadline, for checks that are expected to hit it.
pub async fn run_briefly(v: Value) -> CheckOutcome {
    let ctx = CheckContext { timeout: Duration::from_millis(400), ..context() };
    let started = std::time::Instant::now();
    let o = Checker::new().run(&spec(v), &ctx).await;
    assert!(started.elapsed() < Duration::from_secs(3), "the deadline must hold");
    o
}

#[track_caller]
pub fn assert_up(o: &CheckOutcome) {
    assert_eq!((o.status, o.failure), (CheckStatus::Up, None), "{o:?}");
}

#[track_caller]
pub fn assert_down(o: &CheckOutcome, kind: FailureKind, message: &str) {
    assert_eq!((o.status, o.failure), (CheckStatus::Down, Some(kind)), "{o:?}");
    assert!(o.message.contains(message), "expected `{message}` in `{}`", o.message);
}

/// Accepts connections forever and hands each to `handler`.
pub async fn tcp<F, Fut>(handler: F) -> SocketAddr
where
    F: Fn(TcpStream) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((s, _)) = listener.accept().await {
            tokio::spawn(handler(s));
        }
    });
    addr
}

/// Answers each datagram with the datagrams `handler` returns.
pub async fn udp(handler: impl Fn(&[u8]) -> Vec<Vec<u8>> + Send + 'static) -> SocketAddr {
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let addr = socket.local_addr().unwrap();
    tokio::spawn(async move {
        let mut buf = [0; 2048];
        while let Ok((n, from)) = socket.recv_from(&mut buf).await {
            for reply in handler(&buf[..n]) {
                let _ = socket.send_to(&reply, from).await;
            }
        }
    });
    addr
}

/// A port nobody listens on.
pub async fn closed_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port()
}

/// Reads one HTTP request (head and declared body) as text.
pub async fn read_request(s: &mut (impl AsyncRead + Unpin)) -> String {
    let mut data = Vec::new();
    loop {
        let text = String::from_utf8_lossy(&data).into_owned();
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let len = head
                .lines()
                .find_map(|l| {
                    l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap())
                })
                .unwrap_or(0);
            if body.len() >= len {
                return text;
            }
        }
        if s.read_buf(&mut data).await.unwrap_or(0) == 0 {
            return String::from_utf8_lossy(&data).into_owned();
        }
    }
}

pub fn response(status: &str, headers: &str, body: &str) -> String {
    format!("HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\n\r\n{body}", body.len())
}

/// Answers every request with whatever `handler` makes of it.
pub async fn http(handler: impl Fn(&str) -> String + Send + Sync + 'static) -> SocketAddr {
    let handler = Arc::new(handler);
    tcp(move |mut s| {
        let handler = handler.clone();
        async move {
            let request = read_request(&mut s).await;
            let _ = s.write_all(handler(&request).as_bytes()).await;
            let _ = s.shutdown().await;
        }
    })
    .await
}

/// A private certificate authority.
pub struct Authority(CertifiedIssuer<'static, KeyPair>);

impl Authority {
    pub fn new() -> Self {
        let mut params = CertificateParams::new(vec![]).unwrap();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.distinguished_name.push(rcgen::DnType::CommonName, "Test Authority");
        Self(CertifiedIssuer::self_signed(params, KeyPair::generate().unwrap()).unwrap())
    }

    pub fn root(&self) -> CertificateDer<'static> {
        self.0.der().clone()
    }

    /// A checker that trusts this authority.
    pub fn checker(&self) -> Checker {
        Checker::with_extra_roots(&[self.root()])
    }

    /// Issues a certificate for `name` that expires in `days` (plus an hour) and returns an acceptor.
    #[allow(deprecated)]
    pub fn acceptor(&self, name: &str, days: i64, alpn: &[&[u8]]) -> TlsAcceptor {
        let key = KeyPair::generate().unwrap();
        let mut params = CertificateParams::new(vec![name.to_owned()]).unwrap();
        params.distinguished_name.push(rcgen::DnType::CommonName, name);
        let hour = Duration::from_secs(3600);
        let day = hour * 24;
        let now = std::time::SystemTime::now();
        params.not_before = (now - day * 90).into();
        let span = day * days.unsigned_abs() as u32;
        params.not_after = (if days >= 0 { now + span + hour } else { now - span + hour }).into();
        let cert = params.signed_by(&key, &self.0).unwrap();
        let mut config =
            rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(
                    vec![cert.der().clone()],
                    rustls::pki_types::PrivateKeyDer::Pkcs8(key.serialize_der().into()),
                )
                .unwrap();
        config.alpn_protocols = alpn.iter().map(|p| p.to_vec()).collect();
        TlsAcceptor::from(Arc::new(config))
    }
}

/// Serves a fixed HTTP response over TLS.
pub async fn https(acceptor: TlsAcceptor, reply: String) -> SocketAddr {
    let reply = Arc::new(reply);
    tcp(move |s| {
        let (acceptor, reply) = (acceptor.clone(), reply.clone());
        async move {
            let Ok(mut s) = acceptor.accept(s).await else { return };
            read_request(&mut s).await;
            let _ = s.write_all(reply.as_bytes()).await;
            let _ = s.shutdown().await;
        }
    })
    .await
}

pub trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}
