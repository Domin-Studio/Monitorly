//! HTTP plumbing: error mapping, request extractors, client address and response headers.

use std::{
    collections::BTreeMap,
    net::IpAddr,
    sync::{Arc, Mutex},
    task::Poll,
    time::Duration,
};

use axum::{
    Json,
    body::BodyDataStream,
    extract::{ConnectInfo, FromRequest, FromRequestParts, Request},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header, request::Parts},
    middleware::Next,
    response::{IntoResponse, Response},
};
use futures_util::StreamExt;
use monitorly_core::Error;
use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use serde_json::json;

use crate::state::App;

/// Handler error. The optional code overrides the generic one, e.g. `totp_required`.
#[derive(Debug)]
pub struct ApiError {
    pub error: Error,
    pub code: Option<&'static str>,
}

impl From<Error> for ApiError {
    fn from(error: Error) -> Self {
        Self { error, code: None }
    }
}

impl ApiError {
    pub fn login(code: &'static str) -> Self {
        Self { error: Error::Unauthenticated, code: Some(code) }
    }
}

pub type ApiResult<T> = Result<T, ApiError>;

fn error_response(
    status: StatusCode,
    code: &str,
    message: &str,
    fields: &BTreeMap<String, String>,
) -> Response {
    let mut e = json!({ "code": code, "message": message });
    if !fields.is_empty() {
        e["fields"] = json!(fields);
    }
    (status, Json(json!({ "error": e }))).into_response()
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let empty = BTreeMap::new();
        let code = self.code.unwrap_or_else(|| self.error.code());
        let (status, message, fields) = match &self.error {
            Error::NotFound(_) => (StatusCode::NOT_FOUND, self.error.to_string(), &empty),
            Error::Validation { message, fields } => {
                (StatusCode::UNPROCESSABLE_ENTITY, message.clone(), fields)
            }
            Error::Conflict(m) => (StatusCode::CONFLICT, m.clone(), &empty),
            Error::Unauthenticated => {
                let m = match code {
                    "totp_required" => "Enter the code from your authenticator app",
                    "invalid_credentials" => "The e-mail address or password is not correct",
                    "email_unverified" => "Confirm your e-mail address first",
                    "locked" => "Too many failed attempts; try again later",
                    _ => "Sign in or provide a valid token",
                };
                (StatusCode::UNAUTHORIZED, m.to_owned(), &empty)
            }
            Error::Forbidden(m) => (StatusCode::FORBIDDEN, m.clone(), &empty),
            Error::RateLimited { .. } => (StatusCode::TOO_MANY_REQUESTS, self.error.to_string(), &empty),
            Error::Unavailable(m) => (StatusCode::SERVICE_UNAVAILABLE, m.clone(), &empty),
            Error::Internal(detail) => {
                tracing::error!(detail, "request failed");
                (StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong on the server".into(), &empty)
            }
        };
        let mut r = error_response(status, code, &message, fields);
        if let Error::RateLimited { retry_after_secs } = self.error {
            r.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from(retry_after_secs));
        }
        r
    }
}

pub fn bad_request(message: &str) -> Response {
    error_response(StatusCode::BAD_REQUEST, "bad_request", message, &BTreeMap::new())
}

fn rejection(status: StatusCode, text: &str) -> Response {
    let (code, fallback) = match status {
        StatusCode::PAYLOAD_TOO_LARGE => ("payload_too_large", "The request is too large"),
        StatusCode::METHOD_NOT_ALLOWED => ("method_not_allowed", "This method is not available here"),
        _ => ("bad_request", "The request could not be understood"),
    };
    error_response(status, code, if text.is_empty() { fallback } else { text }, &BTreeMap::new())
}

/// Gives errors raised by the framework, e.g. for a wrong method, the format of all other API errors.
pub async fn json_errors(req: Request, next: Next) -> Response {
    let api = req.uri().path().starts_with("/api/");
    let (req, rest) = keep_large_body(req);
    let r = next.run(req).await;
    if r.status() == StatusCode::PAYLOAD_TOO_LARGE
        && let Some(rest) = rest
    {
        discard(&rest).await;
    }
    let plain = match r.headers().get(header::CONTENT_TYPE) {
        Some(t) => t.as_bytes().starts_with(b"text/plain"),
        None => r.status() == StatusCode::METHOD_NOT_ALLOWED,
    };
    if !(api && plain && r.status().is_client_error()) {
        return r;
    }
    let (parts, body) = r.into_parts();
    let text = axum::body::to_bytes(body, 4096).await.unwrap_or_default();
    let mut new = rejection(parts.status, &String::from_utf8_lossy(&text));
    for name in [header::ALLOW, header::RETRY_AFTER] {
        if let Some(v) = parts.headers.get(&name) {
            new.headers_mut().insert(name, v.clone());
        }
    }
    new
}

type SharedBody = Arc<Mutex<BodyDataStream>>;

/// Keeps a handle on bodies that may turn out to be too large.
fn keep_large_body(req: Request) -> (Request, Option<SharedBody>) {
    let small = |h: &HeaderMap| {
        h.get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
            .is_some_and(|n| n <= 64 * 1024)
    };
    if small(req.headers()) || matches!(*req.method(), Method::GET | Method::HEAD) {
        return (req, None);
    }
    let (parts, body) = req.into_parts();
    let shared = Arc::new(Mutex::new(body.into_data_stream()));
    let rest = shared.clone();
    let stream = futures_util::stream::poll_fn(move |cx| {
        shared.lock().unwrap_or_else(|e| e.into_inner()).poll_next_unpin(cx)
    });
    (Request::from_parts(parts, axum::body::Body::from_stream(stream)), Some(rest))
}

/// Reads what is left of a refused body. Closing the connection while the client is still sending would
/// show it a network error in place of the answer.
async fn discard(body: &SharedBody) {
    const MOST: usize = 64 * 1024 * 1024;
    let mut left = MOST;
    let read = std::future::poll_fn(|cx| {
        loop {
            match body.lock().unwrap_or_else(|e| e.into_inner()).poll_next_unpin(cx) {
                Poll::Ready(Some(Ok(b))) if b.len() < left => left -= b.len(),
                Poll::Ready(_) => return Poll::Ready(()),
                Poll::Pending => return Poll::Pending,
            }
        }
    });
    let _ = tokio::time::timeout(Duration::from_secs(10), read).await;
}

/// JSON body whose rejections use the API error format.
pub struct Body<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Body<T> {
    type Rejection = Response;

    async fn from_request(req: Request, state: &S) -> Result<Self, Response> {
        match Json::<T>::from_request(req, state).await {
            Ok(Json(v)) => Ok(Self(v)),
            Err(e) if e.status() == StatusCode::PAYLOAD_TOO_LARGE => Err(rejection(e.status(), "")),
            Err(e) => Err(bad_request(&e.body_text())),
        }
    }
}

/// Query string whose rejections use the API error format.
pub struct Query<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequestParts<S> for Query<T> {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Response> {
        match axum::extract::Query::<T>::from_request_parts(parts, state).await {
            Ok(q) => Ok(Self(q.0)),
            Err(e) => Err(bad_request(&e.body_text())),
        }
    }
}

/// Address of the client, taking trusted proxies into account.
#[derive(Debug, Clone)]
pub struct ClientIp(pub IpAddr);

impl std::fmt::Display for ClientIp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

pub fn client_ip(app: &App, headers: &HeaderMap, peer: IpAddr) -> IpAddr {
    let trusted = |ip: IpAddr| app.config.trusted_proxies.iter().any(|n| n.contains(&ip.to_canonical()));
    let mut ip = peer.to_canonical();
    // Walk from the nearest hop outwards and stop at the first address no proxy vouches for.
    let hops: Vec<IpAddr> = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .filter_map(|s| s.trim().parse().ok())
        .collect();
    for hop in hops.into_iter().rev() {
        if !trusted(ip) {
            break;
        }
        ip = hop.to_canonical();
    }
    ip
}

impl FromRequestParts<App> for ClientIp {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> Result<Self, Self::Rejection> {
        let peer = parts
            .extensions
            .get::<ConnectInfo<std::net::SocketAddr>>()
            .map_or(IpAddr::from([0, 0, 0, 0]), |c| c.0.ip());
        Ok(Self(client_ip(app, &parts.headers, peer)))
    }
}

pub fn user_agent(headers: &HeaderMap) -> String {
    let ua = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or_default();
    monitorly_db::clip(ua, 300)
}

pub fn bearer(headers: &HeaderMap) -> Option<&str> {
    let v = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = v.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
}

pub fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|p| p.trim().split_once('='))
        .find(|(n, _)| *n == name)
        .map(|(_, v)| v)
}

/// Distinguishes an absent field from an explicit `null` in PATCH bodies.
pub fn nullable<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

#[derive(Debug, Default, Deserialize)]
pub struct Paging {
    pub cursor: Option<String>,
    pub limit: Option<u32>,
}

impl Paging {
    pub fn limit(&self) -> i64 {
        self.limit.unwrap_or(50).clamp(1, 200).into()
    }

    /// Splits off the extra row that signals another page. Queries fetch `limit() + 1` rows.
    pub fn page<T>(&self, mut rows: Vec<T>, cursor: impl Fn(&T) -> String) -> monitorly_core::model::Page<T> {
        let limit = self.limit() as usize;
        let more = rows.len() > limit;
        rows.truncate(limit);
        let next_cursor = if more { rows.last().map(cursor) } else { None };
        monitorly_core::model::Page { data: rows, next_cursor }
    }
}

/// Dashboard and API responses. Public status pages set their own, looser policy.
pub async fn security_headers(req: Request, next: Next) -> Response {
    let api = req.uri().path().starts_with("/api/");
    let mut r = next.run(req).await;
    let h = r.headers_mut();
    let mut set = |name: header::HeaderName, value: &'static str| {
        h.entry(name).or_insert(HeaderValue::from_static(value));
    };
    set(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    set(header::REFERRER_POLICY, "strict-origin-when-cross-origin");
    set(header::X_FRAME_OPTIONS, "SAMEORIGIN");
    set(
        header::CONTENT_SECURITY_POLICY,
        "default-src 'self'; img-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; script-src 'self'; \
         connect-src 'self'; font-src 'self'; frame-src 'self' blob:; object-src 'none'; base-uri 'none'; \
         form-action 'self'; frame-ancestors 'self'",
    );
    set(header::HeaderName::from_static("permissions-policy"), "camera=(), geolocation=(), microphone=()");
    if api {
        set(header::CACHE_CONTROL, "no-store");
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookies_and_bearer() {
        let mut h = HeaderMap::new();
        h.insert(header::COOKIE, "a=1; monitorly_session=xyz".parse().unwrap());
        h.insert(header::AUTHORIZATION, "bearer tok".parse().unwrap());
        assert_eq!(cookie(&h, "monitorly_session"), Some("xyz"));
        assert_eq!(cookie(&h, "session"), None);
        assert_eq!(bearer(&h), Some("tok"));
    }

    #[test]
    fn paging_detects_more_rows() {
        let p = Paging { cursor: None, limit: Some(2) };
        let page = p.page(vec![3, 2, 1], |n| n.to_string());
        assert_eq!((page.data, page.next_cursor), (vec![3, 2], Some("2".into())));
        assert_eq!(p.page(vec![3, 2], |n| n.to_string()).next_cursor, None);
    }
}
