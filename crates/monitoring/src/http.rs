//! HTTP checks and multi-step sequences.
//!
//! Requests run on hyper over connections opened by this crate rather than through a pooling client. Each
//! hop therefore resolves under the network policy, connects anew and exposes its own timings and
//! certificate, and credentials are only repeated to the origin they were configured for.

use std::{
    borrow::Cow,
    collections::BTreeMap,
    io::Read,
    sync::{LazyLock, OnceLock},
    time::{Duration, Instant},
};

use base64::{Engine, prelude::BASE64_STANDARD};
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::{
    HeaderMap, Method, Request, StatusCode, Uri,
    body::Incoming,
    header::{self, HeaderName, HeaderValue},
};
use hyper_util::rt::{TokioExecutor, TokioIo};
use monitorly_core::check::{
    CheckOutcome, CheckStatus, FailureKind, HttpAuth, HttpCheck, HttpStep, StepsCheck, parse_status_range,
};
use regex::{Captures, Regex};
use serde_json::{Value, json};
use url::{Position, Url};

use crate::{
    Run, assertion,
    net::{self, BoxIo, Certificate, Fail, Result, Verify, clip, connect, ms, secure},
};

/// Longer bodies are cut off here: enough for a health endpoint, small enough for many parallel checks.
const MAX_BODY: usize = 1024 * 1024;
const USER_AGENT: &str = concat!("Monitorly/", env!("CARGO_PKG_VERSION"));

pub(crate) struct Response {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
    /// The body was longer than [`MAX_BODY`].
    pub truncated: bool,
    pub url: Url,
    /// From the start of the first request to the end of the last body.
    pub total: Duration,
    parsed: OnceLock<Option<Value>>,
    timings: Timings,
    redirects: usize,
    ip: String,
    /// The certificate that expires first among all hops.
    certificate: Option<Certificate>,
}

/// Summed over all hops.
#[derive(Default)]
struct Timings {
    dns: Duration,
    connect: Duration,
    tls: Duration,
    first_byte: Duration,
}

impl Response {
    pub fn text(&self) -> Cow<'_, str> {
        String::from_utf8_lossy(&self.body)
    }

    pub fn json(&self) -> Result<&Value> {
        self.parsed.get_or_init(|| serde_json::from_slice(&self.body).ok()).as_ref().ok_or_else(|| {
            Fail::new(
                FailureKind::Assertion,
                if self.truncated {
                    "The response is too large to read as JSON; the limit is 1 MiB"
                } else {
                    "The response is not valid JSON"
                },
            )
        })
    }

    /// All values of a header, comma-separated. Names are case-insensitive.
    pub fn header(&self, name: &str) -> Option<String> {
        let values: Vec<_> =
            self.headers.get_all(name.trim()).iter().map(|v| String::from_utf8_lossy(v.as_bytes())).collect();
        (!values.is_empty()).then(|| values.join(", "))
    }

    fn details(&self) -> BTreeMap<String, Value> {
        let mut d = BTreeMap::from([
            ("status_code".into(), self.status.as_u16().into()),
            ("final_url".into(), public_url(&self.url).into()),
            ("response_bytes".into(), self.body.len().into()),
            ("ip".into(), self.ip.clone().into()),
            ("dns_ms".into(), ms(self.timings.dns).into()),
            ("connect_ms".into(), ms(self.timings.connect).into()),
            ("ttfb_ms".into(), ms(self.timings.first_byte).into()),
        ]);
        if self.url.scheme() == "https" {
            d.insert("tls_ms".into(), ms(self.timings.tls).into());
        }
        if self.redirects > 0 {
            d.insert("redirects".into(), self.redirects.into());
        }
        if self.truncated {
            d.insert("body_truncated".into(), true.into());
        }
        d
    }

    #[cfg(test)]
    pub fn for_test(
        status: u16,
        headers: &[(&'static str, &'static str)],
        body: &str,
        total: Duration,
    ) -> Self {
        Self {
            status: StatusCode::from_u16(status).unwrap(),
            headers: headers
                .iter()
                .map(|(k, v)| (HeaderName::from_bytes(k.as_bytes()).unwrap(), HeaderValue::from_static(v)))
                .collect(),
            body: body.into(),
            truncated: false,
            url: "http://example.com/".parse().unwrap(),
            total,
            parsed: OnceLock::new(),
            timings: Timings::default(),
            redirects: 0,
            ip: String::new(),
            certificate: None,
        }
    }
}

/// A URL that is safe to store: user info, query and fragment regularly carry credentials.
fn public_url(u: &Url) -> String {
    let mut u = u.clone();
    let _ = u.set_password(None);
    let _ = u.set_username("");
    u.set_query(None);
    u.set_fragment(None);
    u.into()
}

/// Cookies set by earlier responses. Each is only returned to the exact host that set it.
#[derive(Default)]
struct Cookies(Vec<Cookie>);

struct Cookie {
    host: String,
    name: String,
    value: String,
    secure: bool,
}

impl Cookies {
    fn store(&mut self, url: &Url, headers: &HeaderMap) {
        let host = url.host_str().unwrap_or_default();
        for raw in headers.get_all(header::SET_COOKIE).iter().filter_map(|v| v.to_str().ok()) {
            let mut parts = raw.split(';').map(str::trim);
            let Some((name, value)) = parts.next().and_then(|p| p.split_once('=')) else { continue };
            let (mut secure, mut expired) = (false, false);
            for attr in parts {
                let (key, v) = attr.split_once('=').unwrap_or((attr, ""));
                secure |= key.eq_ignore_ascii_case("secure");
                expired |=
                    key.eq_ignore_ascii_case("max-age") && v.trim().parse::<i64>().is_ok_and(|n| n <= 0);
            }
            self.0.retain(|c| c.host != host || c.name != name);
            if !expired && self.0.len() < 100 {
                self.0.push(Cookie { host: host.into(), name: name.into(), value: value.into(), secure });
            }
        }
    }

    fn header(&self, url: &Url) -> Option<String> {
        let pairs: Vec<_> = self
            .0
            .iter()
            .filter(|c| Some(c.host.as_str()) == url.host_str() && (!c.secure || url.scheme() == "https"))
            .map(|c| format!("{}={}", c.name, c.value))
            .collect();
        (!pairs.is_empty()).then(|| pairs.join("; "))
    }
}

fn parse_url(raw: &str) -> Result<Url> {
    let url = Url::parse(raw.trim()).map_err(|e| Fail::protocol(format!("The URL is not valid: {e}")))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(Fail::protocol("The URL must start with http:// or https://"));
    }
    Ok(url)
}

/// The configured headers, and the names of those that must not follow a redirect to another origin.
fn request_headers(c: &HttpCheck, url: &Url) -> Result<(HeaderMap, Vec<HeaderName>)> {
    let invalid = |name: &str| Fail::protocol(format!("Header `{}` is not valid", clip(name, 60)));
    let mut map = HeaderMap::new();
    let mut private = vec![header::AUTHORIZATION, header::COOKIE, header::PROXY_AUTHORIZATION, header::HOST];
    let mut credential = |map: &mut HeaderMap, name: HeaderName, value: String| -> Result<()> {
        let mut v = HeaderValue::from_str(&value).map_err(|_| invalid(name.as_str()))?;
        v.set_sensitive(true);
        private.push(name.clone());
        map.insert(name, v);
        Ok(())
    };
    for h in &c.headers {
        let name = HeaderName::from_bytes(h.name.trim().as_bytes()).map_err(|_| invalid(&h.name))?;
        // Message framing belongs to hyper.
        if [header::CONTENT_LENGTH, header::TRANSFER_ENCODING, header::CONNECTION, header::UPGRADE]
            .contains(&name)
        {
            continue;
        }
        if h.sensitive || name == "x-api-key" {
            credential(&mut map, name, h.value.clone())?;
        } else {
            map.append(&name, HeaderValue::from_str(&h.value).map_err(|_| invalid(&h.name))?);
        }
    }
    let basic = |user: &str, password: &str| {
        format!("Basic {}", BASE64_STANDARD.encode(format!("{user}:{password}")))
    };
    match &c.auth {
        HttpAuth::None if !url.username().is_empty() => {
            let decode = |s: &str| percent_encoding::percent_decode_str(s).decode_utf8_lossy().into_owned();
            let value = basic(&decode(url.username()), &decode(url.password().unwrap_or_default()));
            credential(&mut map, header::AUTHORIZATION, value)?;
        }
        HttpAuth::None => {}
        HttpAuth::Basic { username, password } => {
            credential(&mut map, header::AUTHORIZATION, basic(username, password))?;
        }
        HttpAuth::Bearer { token } => {
            credential(&mut map, header::AUTHORIZATION, format!("Bearer {}", token.trim()))?;
        }
        HttpAuth::ApiKey { header, value } => {
            let name = HeaderName::from_bytes(header.trim().as_bytes()).map_err(|_| invalid(header))?;
            credential(&mut map, name, value.clone())?;
        }
    }
    map.entry(header::USER_AGENT).or_insert(HeaderValue::from_static(USER_AGENT));
    map.entry(header::ACCEPT).or_insert(HeaderValue::from_static("*/*"));
    if c.body.as_ref().is_some_and(|b| serde_json::from_str::<serde::de::IgnoredAny>(b).is_ok()) {
        map.entry(header::CONTENT_TYPE).or_insert(HeaderValue::from_static("application/json"));
    }
    Ok((map, private))
}

/// A GET request without any expectations, for checks that merely use HTTP as a transport.
pub(crate) async fn get(run: &Run<'_>, url: &str, accept: &str) -> Result<Response> {
    let request = HttpCheck {
        url: url.into(),
        method: "GET".into(),
        headers: vec![monitorly_core::check::Header {
            name: "Accept".into(),
            value: accept.into(),
            sensitive: false,
        }],
        body: None,
        auth: HttpAuth::None,
        expected_status: vec![],
        assertions: vec![],
        follow_redirects: true,
        max_redirects: 5,
        expect_final_url: None,
        verify_tls: true,
        cert_warn_days: None,
    };
    fetch(run, &request, &mut Cookies::default()).await
}

/// Sends the request and follows redirects.
async fn fetch(run: &Run<'_>, c: &HttpCheck, cookies: &mut Cookies) -> Result<Response> {
    let started = Instant::now();
    let mut url = parse_url(&c.url)?;
    let mut method = Method::from_bytes(c.method.as_bytes())
        .map_err(|_| Fail::protocol(format!("`{}` is not an HTTP method", clip(&c.method, 20))))?;
    let (mut headers, private) = request_headers(c, &url)?;
    let mut body = Bytes::from(c.body.clone().unwrap_or_default());
    let limit = if c.follow_redirects { usize::from(c.max_redirects) } else { 0 };
    let mut redirects = 0;
    let mut timings = Timings::default();
    let mut certificate: Option<Certificate> = None;
    loop {
        let hop =
            exchange(run, c.verify_tls, &method, &url, &headers, cookies, body.clone(), &mut timings).await?;
        cookies.store(&url, &hop.headers);
        certificate = match (certificate, hop.certificate) {
            (Some(a), Some(b)) => Some(if b.expires_at < a.expires_at { b } else { a }),
            (a, b) => a.or(b),
        };
        let next = hop
            .headers
            .get(header::LOCATION)
            .filter(|_| limit > 0 && matches!(hop.status.as_u16(), 301 | 302 | 303 | 307 | 308));
        let Some(next) = next else {
            run.stage("reading the response");
            let (body, truncated) = if method == Method::HEAD {
                (Vec::new(), false)
            } else {
                read_body(hop.body, &hop.headers).await?
            };
            return Ok(Response {
                status: hop.status,
                headers: hop.headers,
                body,
                truncated,
                url,
                total: started.elapsed(),
                parsed: OnceLock::new(),
                timings,
                redirects,
                ip: hop.ip,
                certificate,
            });
        };
        redirects += 1;
        if redirects > limit {
            return Err(Fail::protocol(format!("Stopped after {limit} redirects"))
                .with("status_code", hop.status.as_u16())
                .with("final_url", public_url(&url)));
        }
        let target = std::str::from_utf8(next.as_bytes())
            .ok()
            .and_then(|l| url.join(l).ok())
            .filter(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
            .ok_or_else(|| Fail::protocol("The server redirected to an address that is not valid"))?;
        if target.origin() != url.origin() {
            for name in &private {
                headers.remove(name);
            }
        }
        let rewrite = match hop.status.as_u16() {
            303 => method != Method::HEAD,
            301 | 302 => method == Method::POST,
            _ => false,
        };
        if rewrite {
            method = Method::GET;
            body = Bytes::new();
            headers.remove(header::CONTENT_TYPE);
        }
        url = target;
    }
}

struct Hop {
    status: StatusCode,
    headers: HeaderMap,
    body: Incoming,
    ip: String,
    certificate: Option<Certificate>,
    _driver: Driver,
}

/// Stops the connection task as soon as the response is no longer needed.
struct Driver(tokio::task::JoinHandle<()>);

impl Drop for Driver {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[allow(clippy::too_many_arguments)]
async fn exchange(
    run: &Run<'_>,
    verify_tls: bool,
    method: &Method,
    url: &Url,
    headers: &HeaderMap,
    cookies: &Cookies,
    body: Bytes,
    timings: &mut Timings,
) -> Result<Hop> {
    let host = url.host_str().ok_or_else(|| Fail::protocol("The URL has no host"))?;
    let port = url.port_or_known_default().unwrap_or(80);
    let conn = connect(run, host, port).await?;
    timings.dns += conn.dns;
    timings.connect += conn.connect;
    let ip = conn.addr.ip().to_string();
    let (stream, certificate, h2): (BoxIo, _, _) = if url.scheme() == "https" {
        let verify = if verify_tls { Verify::Full } else { Verify::None };
        let tls = secure(run, conn.stream, host, verify, &[b"h2", b"http/1.1"]).await?;
        timings.tls += tls.handshake;
        let h2 = tls.stream.get_ref().1.alpn_protocol() == Some(b"h2");
        (Box::new(tls.stream), tls.certificate, h2)
    } else {
        (Box::new(conn.stream), None, false)
    };

    let mut headers = headers.clone();
    if let Some(jar) = cookies.header(url) {
        let own = headers.get(header::COOKIE).and_then(|v| v.to_str().ok());
        let all = own.map_or(jar.clone(), |own| format!("{own}; {jar}"));
        if let Ok(v) = HeaderValue::from_str(&all) {
            headers.insert(header::COOKIE, v);
        }
    }
    let authority = &url[Position::BeforeHost..Position::AfterPort];
    let path = &url[Position::BeforePath..Position::AfterQuery];
    // HTTP/2 carries the host in the request target, HTTP/1.1 in a header.
    let target = if h2 {
        let host = headers.remove(header::HOST);
        let host = host.as_ref().and_then(|h| h.to_str().ok()).unwrap_or(authority);
        format!("https://{host}{path}")
    } else {
        if !headers.contains_key(header::HOST) {
            let host =
                HeaderValue::from_str(authority).map_err(|_| Fail::protocol("The URL is not valid"))?;
            headers.insert(header::HOST, host);
        }
        path.to_owned()
    };
    let uri: Uri =
        target.parse().map_err(|_| Fail::protocol("The URL contains characters HTTP does not allow"))?;
    let mut request = Request::new(Full::new(body));
    *request.method_mut() = method.clone();
    *request.uri_mut() = uri;
    *request.headers_mut() = headers;

    run.stage("waiting for the response");
    let sent = Instant::now();
    let io = TokioIo::new(stream);
    let (response, driver) = if h2 {
        let (mut tx, conn) = hyper::client::conn::http2::handshake(TokioExecutor::new(), io)
            .await
            .map_err(|e| http_fail(&e))?;
        let driver = Driver(tokio::spawn(async move { drop(conn.await) }));
        (tx.send_request(request).await, driver)
    } else {
        let (mut tx, conn) = hyper::client::conn::http1::handshake(io).await.map_err(|e| http_fail(&e))?;
        let driver = Driver(tokio::spawn(async move { drop(conn.await) }));
        (tx.send_request(request).await, driver)
    };
    let (parts, body) = response.map_err(|e| http_fail(&e))?.into_parts();
    timings.first_byte += sent.elapsed();
    Ok(Hop { status: parts.status, headers: parts.headers, body, ip, certificate, _driver: driver })
}

fn http_fail(e: &hyper::Error) -> Fail {
    let io = std::error::Error::source(e).and_then(|s| s.downcast_ref::<std::io::Error>());
    if e.is_incomplete_message() {
        Fail::protocol("The server closed the connection without a complete response")
    } else if e.is_parse() {
        Fail::protocol("The server did not answer with valid HTTP")
    } else if let Some(io) = io {
        net::io_fail(io, "The request failed")
    } else {
        Fail::protocol(format!("The request failed: {}", clip(&e.to_string(), 120)))
    }
}

async fn read_body(mut body: Incoming, headers: &HeaderMap) -> Result<(Vec<u8>, bool)> {
    let mut out = Vec::new();
    let mut truncated = false;
    while let Some(frame) = body.frame().await {
        let Ok(data) = frame.map_err(|e| http_fail(&e))?.into_data() else { continue };
        let room = MAX_BODY - out.len();
        out.extend_from_slice(&data[..data.len().min(room)]);
        if data.len() > room {
            truncated = true;
            break;
        }
    }
    // Compression is never requested, but some servers send it regardless.
    if headers.get(header::CONTENT_ENCODING).is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"gzip")) {
        let mut plain = Vec::new();
        let decoded =
            flate2::read::MultiGzDecoder::new(&out[..]).take(MAX_BODY as u64 + 1).read_to_end(&mut plain);
        if decoded.is_err() && !truncated {
            return Err(Fail::protocol("The response body is not valid gzip data"));
        }
        truncated |= plain.len() > MAX_BODY;
        plain.truncate(MAX_BODY);
        out = plain;
    }
    Ok((out, truncated))
}

fn status_matches(expected: &[String], status: u16) -> bool {
    expected.iter().filter_map(|r| parse_status_range(r)).any(|(a, b)| (a..=b).contains(&status))
}

/// Compares scheme, host and port exactly, so `https://example.com` does not accept
/// `https://example.com.evil.test`, and the rest as a prefix.
fn url_starts_with(url: &Url, expected: &str) -> bool {
    match Url::parse(expected.trim()) {
        Ok(e) => {
            e.origin() == url.origin() && url[Position::BeforePath..].starts_with(&e[Position::BeforePath..])
        }
        Err(_) => url.as_str().starts_with(expected.trim()),
    }
}

/// Applies the expectations of `c`. `template` is the same check before variables were filled in and
/// supplies the values quoted in messages.
fn judge(c: &HttpCheck, template: &HttpCheck, r: &Response) -> Result<()> {
    let default = ["200-299".to_owned()];
    let expected = if c.expected_status.is_empty() { &default[..] } else { &c.expected_status };
    if !status_matches(expected, r.status.as_u16()) {
        let message = format!("Expected status {}, got {}", expected.join(", "), r.status.as_u16());
        return Err(Fail::new(FailureKind::Status, message));
    }
    if let (Some(want), Some(shown)) = (&c.expect_final_url, &template.expect_final_url)
        && !want.trim().is_empty()
        && !url_starts_with(&r.url, want)
    {
        let message = format!(
            "Expected the final URL to start with {}, got {}",
            clip(shown, 200),
            clip(&public_url(&r.url), 200)
        );
        return Err(Fail::new(FailureKind::Assertion, message));
    }
    c.assertions.iter().zip(&template.assertions).try_for_each(|(a, t)| assertion::check(r, a, &t.value))
}

/// Explains why a certificate needs attention, if it does.
fn expiring(warn_days: Option<u32>, cert: Option<&Certificate>) -> Option<String> {
    let (warn, cert) = (i64::from(warn_days?), cert?);
    match cert.days_left() {
        left if left < 0 => Some(format!("The certificate expired on {}", net::date(cert.expires_at))),
        left if left < warn => Some(format!("The certificate expires in {}", net::days(left))),
        _ => None,
    }
}

pub(crate) async fn check(run: &Run<'_>, c: &HttpCheck) -> Result<CheckOutcome> {
    let r = fetch(run, c, &mut Cookies::default()).await?;
    let mut details = r.details();
    if let (Some(_), Some(cert)) = (c.cert_warn_days, &r.certificate) {
        details.extend(cert.details());
    }
    let (status, kind, message) = match judge(c, c, &r) {
        Err(fail) => (CheckStatus::Down, Some(fail.kind), fail.message),
        Ok(()) => match expiring(c.cert_warn_days, r.certificate.as_ref()) {
            Some(message) => (CheckStatus::Degraded, Some(FailureKind::Expiry), message),
            None => (CheckStatus::Up, None, status_line(r.status)),
        },
    };
    Ok(net::outcome(status, kind, Some(r.total), message, details))
}

fn status_line(s: StatusCode) -> String {
    match s.canonical_reason() {
        Some(reason) => format!("{} {reason}", s.as_u16()),
        None => s.as_u16().to_string(),
    }
}

static VARIABLE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"\{\{\s*var:\s*([^{}]*?)\s*\}\}").ok());

/// Replaces `{{var:NAME}}` in every text field of a request.
fn fill(c: &HttpCheck, vars: &BTreeMap<String, String>) -> Result<HttpCheck> {
    let mut missing = None;
    let mut fill = |s: &mut String| {
        if !s.contains("{{") {
            return;
        }
        if let Some(pattern) = VARIABLE.as_ref() {
            *s = pattern
                .replace_all(s, |m: &Captures<'_>| {
                    vars.get(&m[1]).cloned().unwrap_or_else(|| {
                        missing.get_or_insert_with(|| m[1].to_owned());
                        String::new()
                    })
                })
                .into_owned();
        }
    };
    let mut c = c.clone();
    fill(&mut c.url);
    c.headers.iter_mut().for_each(|h| fill(&mut h.value));
    c.body.iter_mut().for_each(&mut fill);
    c.expect_final_url.iter_mut().for_each(&mut fill);
    c.assertions.iter_mut().for_each(|a| fill(&mut a.value));
    match &mut c.auth {
        HttpAuth::None => {}
        HttpAuth::Basic { username, password } => {
            fill(username);
            fill(password);
        }
        HttpAuth::Bearer { token } => fill(token),
        HttpAuth::ApiKey { value, .. } => fill(value),
    }
    match missing {
        Some(name) => {
            Err(Fail::protocol(format!("Variable `{}` was not set by an earlier step", clip(&name, 60))))
        }
        None => Ok(c),
    }
}

async fn step(
    run: &Run<'_>,
    s: &HttpStep,
    vars: &mut BTreeMap<String, String>,
    cookies: &mut Cookies,
    report: &mut BTreeMap<String, Value>,
) -> Result<Option<Certificate>> {
    let request = fill(&s.request, vars)?;
    // Ends just before the check's own deadline so that the finished steps can still be reported.
    let left = run.remaining().saturating_sub(Duration::from_millis(20));
    let r = net::within(left, fetch(run, &request, cookies)).await.ok_or_else(|| {
        let outcome = run.timed_out();
        Fail::new(FailureKind::Timeout, outcome.message)
    })??;
    report.insert("status_code".into(), r.status.as_u16().into());
    report.insert("latency_ms".into(), ms(r.total).into());
    judge(&request, &s.request, &r)?;
    for e in &s.extract {
        let value =
            assertion::extract(&r, e.source, &e.path)?.filter(|v| v.len() <= 16 * 1024).ok_or_else(|| {
                Fail::new(
                    FailureKind::Assertion,
                    format!("Could not read `{}` from the response", clip(&e.var, 60)),
                )
            })?;
        vars.insert(e.var.trim().to_owned(), value);
    }
    Ok(r.certificate)
}

/// Runs the steps in order and stops at the first failure. Cookies carry over between steps.
pub(crate) async fn steps(run: &Run<'_>, c: &StepsCheck) -> Result<CheckOutcome> {
    let mut vars = BTreeMap::new();
    let mut cookies = Cookies::default();
    let mut reports = Vec::new();
    let mut warning = None;
    let mut failed = None;
    for (i, s) in c.steps.iter().enumerate() {
        let mut report = BTreeMap::from([("name".to_owned(), Value::from(s.name.clone()))]);
        let result = step(run, s, &mut vars, &mut cookies, &mut report).await;
        let label = format!("Step {} ({})", i + 1, clip(&s.name, 60));
        let status = match result {
            Ok(cert) => match expiring(s.request.cert_warn_days, cert.as_ref()) {
                Some(message) => {
                    report.insert("message".into(), message.clone().into());
                    warning.get_or_insert(format!("{label}: {message}"));
                    CheckStatus::Degraded
                }
                None => CheckStatus::Up,
            },
            Err(fail) => {
                report.insert("message".into(), fail.message.clone().into());
                failed = Some((fail.kind, format!("{label}: {}", fail.message)));
                CheckStatus::Down
            }
        };
        report.insert("status".into(), json!(status));
        reports.push(json!(report));
        if failed.is_some() {
            break;
        }
    }
    let details = BTreeMap::from([
        ("steps".to_owned(), Value::from(reports)),
        ("steps_total".to_owned(), c.steps.len().into()),
    ]);
    let (status, kind, message) = match (failed, warning) {
        (Some((kind, message)), _) => (CheckStatus::Down, Some(kind), message),
        (None, Some(message)) => (CheckStatus::Degraded, Some(FailureKind::Expiry), message),
        (None, None) => {
            let n = c.steps.len();
            (CheckStatus::Up, None, format!("{n} step{} passed", if n == 1 { "" } else { "s" }))
        }
    };
    let latency = (status != CheckStatus::Down).then(|| run.started.elapsed());
    Ok(net::outcome(status, kind, latency, message, details))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        s.parse().unwrap()
    }

    #[test]
    fn stored_urls_carry_no_credentials() {
        assert_eq!(public_url(&url("https://u:p@example.com/a?api_key=1#t")), "https://example.com/a");
    }

    #[test]
    fn final_url_comparison_respects_the_origin() {
        assert!(url_starts_with(&url("https://example.com/app/x"), "https://example.com/app"));
        assert!(url_starts_with(&url("https://example.com/app"), "https://EXAMPLE.com"));
        assert!(!url_starts_with(&url("https://example.com.evil.test/"), "https://example.com"));
        assert!(!url_starts_with(&url("http://example.com/"), "https://example.com"));
    }

    #[test]
    fn cookies_stay_with_their_host() {
        let mut jar = Cookies::default();
        let mut h = HeaderMap::new();
        h.append(header::SET_COOKIE, HeaderValue::from_static("sid=1; Path=/; HttpOnly"));
        h.append(header::SET_COOKIE, HeaderValue::from_static("safe=2; Secure"));
        jar.store(&url("https://a.test/"), &h);
        assert_eq!(jar.header(&url("https://a.test/x")).as_deref(), Some("sid=1; safe=2"));
        assert_eq!(jar.header(&url("http://a.test/x")).as_deref(), Some("sid=1"));
        assert_eq!(jar.header(&url("https://b.test/")), None);
        let mut gone = HeaderMap::new();
        gone.append(header::SET_COOKIE, HeaderValue::from_static("sid=; Max-Age=0"));
        jar.store(&url("https://a.test/"), &gone);
        assert_eq!(jar.header(&url("http://a.test/x")), None);
    }

    #[test]
    fn variables_are_filled_everywhere() {
        let c: HttpCheck = serde_json::from_value(json!({
            "url": "https://a.test/{{var:id}}",
            "headers": [{"name": "X-T", "value": "{{ var:t }}"}],
            "body": "{\"t\":\"{{var:t}}\"}",
            "auth": {"kind": "bearer", "token": "{{var:t}}"},
            "assertions": [{"source": "body", "op": "contains", "value": "{{var:id}}"}],
        }))
        .unwrap();
        let mut vars = BTreeMap::from([("id".to_owned(), "7".to_owned()), ("t".to_owned(), "$1".to_owned())]);
        let f = fill(&c, &vars).unwrap();
        assert_eq!((f.url.as_str(), f.headers[0].value.as_str()), ("https://a.test/7", "$1"));
        assert_eq!(f.body.as_deref(), Some("{\"t\":\"$1\"}"));
        assert_eq!(f.auth, HttpAuth::Bearer { token: "$1".into() });
        assert_eq!(f.assertions[0].value, "7");
        vars.remove("t");
        assert_eq!(fill(&c, &vars).unwrap_err().message, "Variable `t` was not set by an earlier step");
    }
}
