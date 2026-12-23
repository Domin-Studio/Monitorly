//! Guarded connections, TLS with certificate capture, and the error type shared by all checks.

use std::{
    collections::BTreeMap,
    fmt::Display,
    future::Future,
    io,
    net::SocketAddr,
    sync::{Arc, Mutex, OnceLock, PoisonError},
    time::{Duration, Instant},
};

use futures_util::{StreamExt, stream::FuturesUnordered};
use monitorly_core::{
    Millis,
    check::{CheckOutcome, CheckStatus, FailureKind},
    now_ms,
};
use monitorly_security::net::NetError;
use rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme,
    client::{
        Resumption, WebPkiServerVerifier,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
    crypto::CryptoProvider,
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use serde_json::Value;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite},
    net::TcpStream,
};
use tokio_rustls::{TlsConnector, client::TlsStream};

use crate::Run;

pub(crate) type Result<T, E = Fail> = std::result::Result<T, E>;

/// A failed check: becomes a `Down` outcome.
#[derive(Debug, Clone)]
pub(crate) struct Fail {
    pub kind: FailureKind,
    pub message: String,
    pub details: BTreeMap<String, Value>,
}

impl Fail {
    pub fn new(kind: FailureKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into(), details: BTreeMap::new() }
    }

    pub fn protocol(message: impl Into<String>) -> Self {
        Self::new(FailureKind::Protocol, message)
    }

    pub fn blocked(message: impl Into<String>) -> Self {
        Self::new(FailureKind::Blocked, message)
    }

    #[must_use]
    pub fn with(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.details.insert(key.to_owned(), value.into());
        self
    }

    /// Adds facts that were learned before the failure.
    #[must_use]
    pub fn with_all(mut self, details: BTreeMap<String, Value>) -> Self {
        self.details.extend(details);
        self
    }

    pub fn into_outcome(self) -> CheckOutcome {
        let mut outcome = CheckOutcome::down(self.kind, self.message);
        outcome.details = self.details;
        outcome
    }
}

impl From<NetError> for Fail {
    fn from(e: NetError) -> Self {
        match e {
            NetError::Blocked(_) | NetError::Metadata(_) => Self::blocked(sentence(e)),
            NetError::Resolve { host, .. } => {
                Self::new(FailureKind::Dns, format!("Could not resolve {host}"))
            }
            NetError::Url(_) => Self::protocol(sentence(e)),
        }
    }
}

fn sentence(e: impl Display) -> String {
    let s = e.to_string();
    let mut chars = s.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// Shortens text from a remote peer for display: one line, no control characters.
pub(crate) fn clip(s: &str, max: usize) -> String {
    let mut out: String =
        s.trim().chars().take(max + 1).map(|c| if c.is_control() { ' ' } else { c }).collect();
    if out.chars().count() > max {
        out = out.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
    }
    out
}

pub(crate) fn seconds(d: Duration) -> String {
    if d.as_millis().is_multiple_of(1000) {
        format!("{} s", d.as_secs())
    } else {
        format!("{} ms", d.as_millis())
    }
}

pub(crate) fn ms(d: Duration) -> f64 {
    (d.as_secs_f64() * 100_000.0).round() / 100.0
}

/// `Down`/`Degraded`/`Up` with details attached.
pub(crate) fn outcome(
    status: CheckStatus,
    kind: Option<FailureKind>,
    latency: Option<Duration>,
    message: String,
    details: BTreeMap<String, Value>,
) -> CheckOutcome {
    CheckOutcome { status, latency_ms: latency.map(ms), message, failure: kind, details }
}

pub(crate) fn host_port(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// Detail that marks an outcome caused by a limit of the checking machine.
pub const LOCAL_LIMIT: &str = "local_limit";

/// This machine has no network ports, files or buffers left. That says nothing about the target.
fn local_limit(e: &io::Error) -> bool {
    match e.raw_os_error() {
        // WSAEMFILE, WSAEADDRINUSE (no free port for an outgoing connection), WSAENOBUFS.
        Some(n) if cfg!(windows) => [10024, 10048, 10055].contains(&n),
        // ENFILE and EMFILE; ENOBUFS and EADDRNOTAVAIL on Linux.
        Some(n) if cfg!(target_os = "linux") => [23, 24, 99, 105].contains(&n),
        Some(n) => [23, 24].contains(&n),
        None => false,
    }
}

/// Explains an I/O error in terms of what was being done.
pub(crate) fn io_fail(e: &io::Error, doing: &str) -> Fail {
    use io::ErrorKind as K;
    if local_limit(e) {
        let why = "the machine that runs this check has no free network ports or files left";
        return Fail::new(FailureKind::Internal, format!("{doing}: {why}")).with(LOCAL_LIMIT, true);
    }
    let why = match e.kind() {
        K::ConnectionRefused => "connection refused",
        K::ConnectionReset => "connection reset by the server",
        K::ConnectionAborted | K::BrokenPipe | K::UnexpectedEof => "the server closed the connection",
        K::TimedOut => return Fail::new(FailureKind::Timeout, format!("{doing}: no answer from the server")),
        K::HostUnreachable => "host unreachable",
        K::NetworkUnreachable => "network unreachable",
        _ => return Fail::new(FailureKind::Connect, format!("{doing}: {}", clip(&e.to_string(), 120))),
    };
    Fail::new(FailureKind::Connect, format!("{doing}: {why}"))
}

pub(crate) struct Connected {
    pub stream: TcpStream,
    pub addr: SocketAddr,
    pub dns: Duration,
    pub connect: Duration,
}

impl Connected {
    pub fn timings(&self) -> BTreeMap<String, Value> {
        BTreeMap::from([
            ("ip".into(), self.addr.ip().to_string().into()),
            ("dns_ms".into(), ms(self.dns).into()),
            ("connect_ms".into(), ms(self.connect).into()),
        ])
    }
}

/// Resolves `host` under the policy and connects to one of the permitted addresses.
///
/// Further addresses are tried 250 ms apart without giving up on earlier ones, so a broken IPv6 route
/// does not make a healthy dual-stack host look down.
pub(crate) async fn connect(run: &Run<'_>, host: &str, port: u16) -> Result<Connected> {
    run.stage("resolving the host name");
    let started = Instant::now();
    let addrs = run.policy.resolve(host, port).await?;
    let dns = started.elapsed();
    run.stage("connecting");
    let started = Instant::now();
    let mut attempts: FuturesUnordered<_> = addrs
        .into_iter()
        .take(8)
        .enumerate()
        .map(|(i, addr)| async move {
            tokio::time::sleep(Duration::from_millis(250) * i as u32).await;
            let begun = Instant::now();
            (TcpStream::connect(addr).await, addr, begun)
        })
        .collect();
    let mut last = None;
    while let Some((result, addr, begun)) = attempts.next().await {
        match result {
            Ok(stream) => {
                let _ = stream.set_nodelay(true);
                return Ok(Connected { stream, addr, dns, connect: begun.elapsed() });
            }
            // With IPv6 switched off, its addresses fail like this. It is not a shortage.
            Err(e) if addr.is_ipv6() && e.kind() == io::ErrorKind::AddrNotAvailable => {
                last = last.or_else(|| Some(io::ErrorKind::NetworkUnreachable.into()));
            }
            Err(e) => last = Some(e),
        }
    }
    let doing = format!("Could not connect to {}", host_port(host, port));
    let fail = match last {
        Some(e) => io_fail(&e, &doing),
        None => Fail::new(FailureKind::Dns, format!("{host} has no addresses")),
    };
    tracing::trace!(elapsed = ?started.elapsed(), "connection failed");
    Err(fail.with("dns_ms", ms(dns)))
}

/// How strictly a server certificate is checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verify {
    Full,
    /// Trusted issuer and validity, any host name (PostgreSQL `verify-ca`).
    Chain,
    None,
}

/// Trust anchors shared by all checks. Loaded on first use because reading them is slow on some hosts.
pub(crate) struct Trust {
    extra: Vec<CertificateDer<'static>>,
    provider: Arc<CryptoProvider>,
    webpki: OnceLock<std::result::Result<Arc<WebPkiServerVerifier>, String>>,
}

impl Trust {
    // The deprecation only points out the lack of post-quantum key exchange; see docs/adr/0005-ring.md.
    #[allow(deprecated)]
    pub fn new(extra: &[CertificateDer<'static>]) -> Self {
        Self {
            extra: extra.to_vec(),
            provider: Arc::new(rustls::crypto::ring::default_provider()),
            webpki: OnceLock::new(),
        }
    }

    fn verifier(&self) -> Result<Arc<WebPkiServerVerifier>> {
        self.webpki
            .get_or_init(|| {
                let mut roots = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
                roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
                roots.add_parsable_certificates(self.extra.iter().cloned());
                WebPkiServerVerifier::builder_with_provider(Arc::new(roots), self.provider.clone())
                    .build()
                    .map_err(|e| e.to_string())
            })
            .clone()
            .map_err(|e| {
                Fail::new(FailureKind::Internal, format!("Could not load trusted certificates: {e}"))
            })
    }
}

/// Facts about the certificate a server presented.
#[derive(Debug, Clone)]
pub(crate) struct Certificate {
    pub expires_at: Millis,
    pub issuer: String,
    pub subject: String,
    self_signed: bool,
}

impl Certificate {
    fn parse(der: &[u8]) -> Option<Self> {
        let (_, cert) = x509_parser::parse_x509_certificate(der).ok()?;
        let name = |n: &x509_parser::x509::X509Name<'_>| {
            let first = |v: Option<&str>| v.map(str::to_owned);
            let cn = first(n.iter_common_name().next().and_then(|a| a.as_str().ok()));
            let org = first(n.iter_organization().next().and_then(|a| a.as_str().ok()));
            (cn, org)
        };
        let (issuer_cn, issuer_org) = name(cert.issuer());
        let issuer = match (issuer_org, issuer_cn) {
            (Some(o), Some(c)) if o != c => format!("{o} ({c})"),
            (Some(v), _) | (None, Some(v)) => v,
            (None, None) => cert.issuer().to_string(),
        };
        let subject = name(cert.subject()).0.unwrap_or_else(|| cert.subject().to_string());
        Some(Self {
            expires_at: cert.validity().not_after.timestamp().saturating_mul(1000),
            issuer: clip(&issuer, 200),
            subject: clip(&subject, 200),
            self_signed: cert.issuer().as_raw() == cert.subject().as_raw(),
        })
    }

    /// Whole days until expiry; negative once expired.
    pub fn days_left(&self) -> i64 {
        days_until(self.expires_at)
    }

    pub fn details(&self) -> BTreeMap<String, Value> {
        BTreeMap::from([
            ("cert_expires_at".into(), self.expires_at.into()),
            ("cert_issuer".into(), self.issuer.clone().into()),
            ("cert_subject".into(), self.subject.clone().into()),
            ("cert_days_left".into(), self.days_left().into()),
        ])
    }
}

pub(crate) fn days_until(at: Millis) -> i64 {
    (at - now_ms()).div_euclid(86_400_000)
}

/// `5 days`, `1 day`.
pub(crate) fn days(n: i64) -> String {
    format!("{n} day{}", if n == 1 { "" } else { "s" })
}

pub(crate) fn date(at: Millis) -> String {
    monitorly_core::time::utc(at)
        .map_or_else(|| "an unknown date".into(), |d| d.strftime("%-d %B %Y").to_string())
}

/// Records the certificate before judging it, so that expiry is known even when verification fails.
#[derive(Debug)]
struct Capture {
    mode: Verify,
    webpki: Option<Arc<WebPkiServerVerifier>>,
    schemes: Vec<SignatureScheme>,
    seen: Mutex<Option<Certificate>>,
}

impl ServerCertVerifier for Capture {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        *self.seen.lock().unwrap_or_else(PoisonError::into_inner) = Certificate::parse(end_entity);
        let Some(webpki) = &self.webpki else { return Ok(ServerCertVerified::assertion()) };
        match webpki.verify_server_cert(end_entity, intermediates, server_name, ocsp_response, now) {
            Err(rustls::Error::InvalidCertificate(
                CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. },
            )) if self.mode == Verify::Chain => Ok(ServerCertVerified::assertion()),
            other => other,
        }
    }

    // Without verification the peer is unauthenticated anyway, and legacy certificates that webpki
    // cannot parse must still be reachable.
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        match &self.webpki {
            Some(v) => v.verify_tls12_signature(message, cert, dss),
            None => Ok(HandshakeSignatureValid::assertion()),
        }
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        match &self.webpki {
            Some(v) => v.verify_tls13_signature(message, cert, dss),
            None => Ok(HandshakeSignatureValid::assertion()),
        }
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.schemes.clone()
    }
}

pub(crate) struct Secured<S> {
    pub stream: TlsStream<S>,
    pub certificate: Option<Certificate>,
    pub handshake: Duration,
}

/// Performs a full TLS handshake over an established connection. Sessions are never resumed, so every
/// check sees the certificate that is currently installed.
pub(crate) async fn secure<S: AsyncRead + AsyncWrite + Unpin>(
    run: &Run<'_>,
    stream: S,
    server_name: &str,
    verify: Verify,
    alpn: &[&[u8]],
) -> Result<Secured<S>> {
    run.stage("negotiating TLS");
    let bare = server_name.trim_start_matches('[').trim_end_matches(']').trim_end_matches('.');
    let name = ServerName::try_from(bare.to_owned()).map_err(|_| {
        Fail::new(FailureKind::Tls, format!("`{}` is not a valid TLS server name", clip(bare, 100)))
    })?;
    let capture = Arc::new(Capture {
        mode: verify,
        webpki: if verify == Verify::None { None } else { Some(run.tls.verifier()?) },
        schemes: run.tls.provider.signature_verification_algorithms.supported_schemes(),
        seen: Mutex::new(None),
    });
    let mut config = ClientConfig::builder_with_provider(run.tls.provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| Fail::new(FailureKind::Internal, e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(capture.clone())
        .with_no_client_auth();
    config.resumption = Resumption::disabled();
    config.alpn_protocols = alpn.iter().map(|p| p.to_vec()).collect();
    let started = Instant::now();
    let result = TlsConnector::from(Arc::new(config)).connect(name, stream).await;
    let certificate = capture.seen.lock().unwrap_or_else(PoisonError::into_inner).clone();
    match result {
        Ok(stream) => Ok(Secured { stream, certificate, handshake: started.elapsed() }),
        Err(e) => {
            let fail = tls_fail(&e, bare, certificate.as_ref());
            Err(fail.with_all(certificate.map(|c| c.details()).unwrap_or_default()))
        }
    }
}

fn tls_fail(e: &io::Error, name: &str, cert: Option<&Certificate>) -> Fail {
    use CertificateError as C;
    let Some(tls) = e.get_ref().and_then(|inner| inner.downcast_ref::<rustls::Error>()) else {
        let mut fail = io_fail(e, "TLS handshake failed");
        if fail.kind == FailureKind::Connect {
            fail.kind = FailureKind::Tls;
        }
        return fail;
    };
    let message = match tls {
        rustls::Error::InvalidCertificate(c) => match c {
            C::Expired | C::ExpiredContext { .. } => {
                let when = cert.map(|c| format!(" on {}", date(c.expires_at))).unwrap_or_default();
                return Fail::new(FailureKind::Expiry, format!("The certificate expired{when}"));
            }
            C::NotValidYet | C::NotValidYetContext { .. } => "The certificate is not valid yet".into(),
            C::NotValidForName | C::NotValidForNameContext { .. } => {
                format!("The certificate is not valid for {name}")
            }
            C::UnknownIssuer => match cert {
                Some(c) if c.self_signed => "The certificate is self-signed and not trusted".into(),
                Some(c) => format!("The certificate issuer {} is not trusted", clip(&c.issuer, 80)),
                None => "The certificate issuer is not trusted".into(),
            },
            C::Revoked => "The certificate has been revoked".into(),
            other => format!("The certificate is not valid: {}", clip(&other.to_string(), 120)),
        },
        rustls::Error::AlertReceived(a) => format!("The server refused the TLS handshake ({a:?})"),
        rustls::Error::PeerIncompatible(_) => {
            "The server does not support TLS 1.2 or newer with a modern cipher suite".into()
        }
        rustls::Error::InvalidMessage(_) => "The server did not answer with TLS".into(),
        other => format!("TLS handshake failed: {}", clip(&other.to_string(), 120)),
    };
    Fail::new(FailureKind::Tls, message)
}

/// Any byte stream a protocol can run over.
pub(crate) trait Io: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Io for T {}
pub(crate) type BoxIo = Box<dyn Io>;

/// Reads exactly `n` bytes, refusing sizes a peer has no business announcing.
pub(crate) async fn read_exact<S: AsyncRead + Unpin>(s: &mut S, n: usize, max: usize) -> Result<Vec<u8>> {
    if n > max {
        return Err(Fail::protocol(format!("The server announced a {n} byte message; the limit is {max}")));
    }
    let mut buf = vec![0; n];
    s.read_exact(&mut buf).await.map_err(|e| io_fail(&e, "Reading the reply failed"))?;
    Ok(buf)
}

/// Bounded cursor over a reply from an untrusted peer. Every read is checked.
pub(crate) struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (head, tail) =
            self.0.split_at_checked(n).ok_or_else(|| Fail::protocol("The server sent a truncated reply"))?;
        self.0 = tail;
        Ok(head)
    }

    pub fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut out = [0; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    pub fn u8(&mut self) -> Result<u8> {
        Ok(self.array::<1>()?[0])
    }

    /// Text up to a zero byte, which is consumed.
    pub fn cstr(&mut self) -> Result<String> {
        let end = self
            .0
            .iter()
            .position(|b| *b == 0)
            .ok_or_else(|| Fail::protocol("The server sent a truncated reply"))?;
        let s = String::from_utf8_lossy(self.take(end)?).into_owned();
        self.take(1)?;
        Ok(s)
    }
}

/// Applies a shorter limit than the check's own to an optional step.
pub(crate) async fn within<T>(limit: Duration, f: impl Future<Output = T>) -> Option<T> {
    tokio::time::timeout(limit, f).await.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortage_on_this_machine_is_not_blamed_on_the_target() {
        let code = if cfg!(windows) { 10048 } else { 24 };
        let o = io_fail(&io::Error::from_raw_os_error(code), "Could not connect").into_outcome();
        assert_eq!(o.failure, Some(FailureKind::Internal));
        assert!(o.details.contains_key(LOCAL_LIMIT));
        let o = io_fail(&io::ErrorKind::ConnectionRefused.into(), "Could not connect").into_outcome();
        assert!(!o.details.contains_key(LOCAL_LIMIT));
    }

    #[test]
    fn clip_flattens_and_shortens() {
        assert_eq!(clip(" a\r\nb ", 10), "a  b");
        assert_eq!(clip("ααααα", 3), "αα…");
        assert_eq!(clip("abc", 3), "abc");
    }

    #[test]
    fn reader_never_reads_past_the_end() {
        let mut r = Reader(b"ab\0c");
        assert_eq!(r.cstr().unwrap(), "ab");
        assert!(r.array::<2>().is_err());
        assert_eq!(r.u8().unwrap(), b'c');
        assert!(r.u8().is_err() && r.cstr().is_err());
    }

    #[test]
    fn certificate_garbage_is_ignored() {
        assert!(Certificate::parse(b"not a certificate").is_none());
    }

    #[test]
    fn day_arithmetic_rounds_down() {
        assert_eq!(days_until(now_ms() + 86_400_000 * 3 + 5_000), 3);
        assert_eq!(days_until(now_ms() - 5_000), -1);
        assert_eq!((days(1), days(2)), ("1 day".into(), "2 days".into()));
    }
}
