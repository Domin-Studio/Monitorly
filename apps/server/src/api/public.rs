//! Public status pages, on `/status/{slug}` and on custom domains.

use std::{net::IpAddr, time::Duration};

use axum::{
    Extension, Form, Json,
    extract::{FromRequestParts, Path, Request, State},
    http::{HeaderMap, StatusCode, Uri, header, request::Parts},
    middleware::Next,
    response::{IntoResponse, Redirect, Response},
};
use monitorly_core::{Error, Result, model::MonitorStatus, new_id, now_ms};
use monitorly_db::params;
use monitorly_notifications::email_templates;
use monitorly_security::token;
use monitorly_status_pages::{self as render, MessageOptions, RenderOptions, schema::Layout};
use serde::Deserialize;

use super::account::{normalise_email, verify_password};
use crate::{
    auth::{Auth, Org},
    http::{self, ApiResult, ClientIp, Query},
    services::{
        mail,
        pages::{self, Page, Published},
    },
    state::App,
};

/// Set on requests that arrived on a page's own domain.
#[derive(Debug, Clone, Default)]
pub struct OnDomain(bool);

fn host(req: &Request) -> Option<String> {
    let h = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .or_else(|| req.uri().authority().map(|a| a.as_str()))?;
    let h = if h.starts_with('[') { h } else { h.rsplit_once(':').map_or(h, |(h, _)| h) };
    Some(h.trim_end_matches('.').to_ascii_lowercase())
}

/// Maps a custom domain to its page. Nothing else, neither dashboard nor API, exists there.
pub async fn custom_domains(State(app): State<App>, mut req: Request, next: Next) -> Response {
    let Some(host) = host(&req) else { return next.run(req).await };
    let own = url::Url::parse(&app.settings().public_url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_ascii_lowercase));
    if own.as_deref() == Some(&host)
        || host == "localhost"
        || host.starts_with('[')
        || host.parse::<IpAddr>().is_ok()
    {
        return next.run(req).await;
    }
    let page = match pages::by_domain(&app, &host).await {
        Ok(Some(p)) => p,
        Ok(None) => return next.run(req).await,
        Err(e) => return http::ApiError::from(e).into_response(),
    };
    let path = req.uri().path().trim_end_matches('/').to_owned();
    if !path.starts_with("/assets/") {
        let known = [
            "",
            "/summary.json",
            "/feed.atom",
            "/badge.svg",
            "/subscribe",
            "/confirm",
            "/unsubscribe",
            "/unlock",
        ];
        if !known.contains(&path.as_str()) {
            return StatusCode::NOT_FOUND.into_response();
        }
        let query = req.uri().query().map(|q| format!("?{q}")).unwrap_or_default();
        match format!("/status/{}{path}{query}", page.slug).parse::<Uri>() {
            Ok(u) => *req.uri_mut() = u,
            Err(_) => return StatusCode::BAD_REQUEST.into_response(),
        }
        req.extensions_mut().insert(OnDomain(true));
    }
    next.run(req).await
}

fn nonce() -> String {
    hex::encode(monitorly_security::random_bytes::<16>())
}

fn html(status: StatusCode, nonce: &str, body: String) -> Response {
    let csp = format!(
        "default-src 'none'; style-src 'nonce-{nonce}'; script-src 'nonce-{nonce}'; img-src 'self' data:; form-action 'self'; \
         base-uri 'none'; frame-ancestors 'self'"
    );
    (
        status,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8".to_owned()),
            (header::CONTENT_SECURITY_POLICY, csp),
            (header::CACHE_CONTROL, "no-cache, private".to_owned()),
        ],
        body,
    )
        .into_response()
}

fn message(
    status: StatusCode,
    title: &str,
    layout: &Layout,
    heading: &str,
    body: &str,
    action: Option<(&str, &str)>,
) -> Response {
    let n = nonce();
    let o = MessageOptions { nonce: &n, language: &layout.settings.language, action };
    html(status, &n, render::render_message_page(title, &layout.theme, heading, body, &o))
}

fn not_found() -> Response {
    let layout =
        Layout { version: 1, theme: Default::default(), settings: Default::default(), sections: vec![] };
    message(
        StatusCode::NOT_FOUND,
        "Status page",
        &layout,
        "Page not found",
        "There is no status page at this address.",
        None,
    )
}

/// Everything a public handler needs, after the access check.
pub struct View {
    page: Page,
    content: std::sync::Arc<Published>,
    base: String,
}

fn unlock_cookie(page: &Page) -> String {
    format!("monitorly_page_{}", page.id)
}

/// The signature covers the password hash, so changing the password signs everybody out.
fn unlock_value(app: &App, page: &Page, expires: i64) -> String {
    let body = format!("unlock:{}:{}", page.id, page.password_hash.as_deref().unwrap_or_default());
    format!("{expires}.{}", &token::sign(app.vault.signing_key(), expires, body.as_bytes())[3..])
}

fn unlocked(app: &App, page: &Page, headers: &HeaderMap) -> bool {
    let Some(v) = http::cookie(headers, &unlock_cookie(page)) else { return false };
    let Some(expires) = v.split_once('.').and_then(|(e, _)| e.parse().ok()) else { return false };
    expires > now_ms() && token::constant_time_eq(unlock_value(app, page, expires).as_bytes(), v.as_bytes())
}

impl View {
    async fn load(app: &App, parts: &mut Parts) -> Result<std::result::Result<Self, Response>> {
        let Ok(Path(slug)) = Path::<String>::from_request_parts(parts, app).await else {
            return Ok(Err(not_found()));
        };
        let on_domain = parts.extensions.get::<OnDomain>().is_some_and(|d| d.0);
        let Some(page) = pages::by_slug(app, &slug).await? else { return Ok(Err(not_found())) };
        let Some(content) = pages::published(app, &page).await? else { return Ok(Err(not_found())) };
        let base = if on_domain { String::new() } else { format!("/status/{slug}") };
        match page.access.as_str() {
            "public" => {}
            "password" if unlocked(app, &page, &parts.headers) => {}
            "password" => {
                let n = nonce();
                let l = &content.layout;
                let body = render::render_password_page_in(
                    &page.name,
                    &l.theme,
                    &base,
                    None,
                    &n,
                    &l.settings.language,
                );
                return Ok(Err(html(StatusCode::UNAUTHORIZED, &n, body)));
            }
            _ => {
                let member = match Auth::from_request_parts(parts, app).await {
                    Ok(auth) => Org::resolve(app, auth, page.org_id.clone()).await.is_ok(),
                    Err(_) => false,
                };
                if !member {
                    let login = app.link("/login");
                    let r = message(
                        StatusCode::UNAUTHORIZED,
                        "Status page",
                        &content.layout,
                        "This page is private",
                        "Sign in with an account that belongs to this organisation.",
                        Some(("Sign in", &login)),
                    );
                    return Ok(Err(r));
                }
            }
        }
        Ok(Ok(Self { page, content, base }))
    }
}

impl FromRequestParts<App> for View {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> Result<Self, Response> {
        match Self::load(app, parts).await {
            Ok(r) => r,
            Err(e) => Err(http::ApiError::from(e).into_response()),
        }
    }
}

#[derive(Deserialize)]
pub struct Notice {
    notice: Option<String>,
}

/// Fixed texts only: the page must not display words from the URL.
fn notice_text(key: &str) -> Option<&'static str> {
    Some(match key {
        "check-inbox" => {
            "Almost done. Open the link in the message we sent you to confirm your subscription."
        }
        "invalid-email" => "That e-mail address does not look right. Please check it.",
        "slow-down" => "Too many attempts. Please try again later.",
        _ => return None,
    })
}

pub async fn page(State(app): State<App>, v: View, Query(q): Query<Notice>) -> Response {
    let n = nonce();
    let url = v.page.url(&app);
    let body = render::render(
        &v.content.layout,
        &v.content.data,
        &RenderOptions {
            base_path: &v.base,
            editor: false,
            nonce: &n,
            notice: q.notice.as_deref().and_then(notice_text),
            subscriptions_enabled: app.settings().smtp.is_some(),
            canonical_url: Some(&url),
            indexable: v.page.indexable && v.page.access == "public",
        },
    );
    html(StatusCode::OK, &n, body)
}

pub async fn summary(State(app): State<App>, v: View) -> Response {
    let body = render::summary_json(&v.content.layout, &v.content.data, Some(&v.page.url(&app)));
    let open = v.page.access == "public";
    let mut r = Json(body).into_response();
    if open {
        // Public data without credentials, meant for widgets on other sites.
        r.headers_mut().insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, header::HeaderValue::from_static("*"));
    }
    r
}

pub async fn feed(State(app): State<App>, v: View) -> Response {
    let body = render::atom_feed(&v.content.layout, &v.content.data, &v.page.url(&app));
    ([(header::CONTENT_TYPE, "application/atom+xml; charset=utf-8")], body).into_response()
}

#[derive(Deserialize)]
pub struct Badge {
    monitor: Option<String>,
    label: Option<String>,
}

pub async fn badge(v: View, Query(q): Query<Badge>) -> Response {
    let (label, status) = match &q.monitor {
        Some(id) => match v.content.data.monitors.get(id) {
            Some(m) => (m.name.clone(), m.status),
            None => ("unknown".into(), MonitorStatus::Pending),
        },
        None => ("status".into(), render::overall_status(&v.content.layout, &v.content.data)),
    };
    let label = monitorly_db::clip(q.label.as_deref().unwrap_or(&label), 60);
    (
        [(header::CONTENT_TYPE, "image/svg+xml"), (header::CACHE_CONTROL, "public, max-age=60")],
        render::badge_svg(&label, status),
    )
        .into_response()
}

#[derive(Deserialize)]
pub struct Unlock {
    password: String,
}

/// Not a [`View`]: the visitor has no access yet.
pub async fn unlock(
    State(app): State<App>,
    Path(slug): Path<String>,
    on: Option<Extension<OnDomain>>,
    ip: ClientIp,
    Form(f): Form<Unlock>,
) -> ApiResult<Response> {
    app.limiter.check(&format!("unlock:{ip}"), 10, Duration::from_secs(60))?;
    let Some(page) = pages::by_slug(&app, &slug).await? else { return Ok(not_found()) };
    let Some(content) = pages::published(&app, &page).await? else { return Ok(not_found()) };
    let on_domain = on.is_some_and(|d| d.0.0);
    let base = if on_domain { String::new() } else { format!("/status/{slug}") };
    let target = if on_domain { "/".to_owned() } else { base.clone() };
    let (true, Some(hash)) = (page.access == "password", page.password_hash.clone()) else {
        return Ok(Redirect::to(&target).into_response());
    };
    if f.password.len() > 512 || !verify_password(f.password, hash).await? {
        let n = nonce();
        let l = &content.layout;
        let body = render::render_password_page_in(
            &page.name,
            &l.theme,
            &base,
            Some("That password is not correct."),
            &n,
            &l.settings.language,
        );
        return Ok(html(StatusCode::UNAUTHORIZED, &n, body));
    }
    let age = 7 * 86_400;
    let value = unlock_value(&app, &page, now_ms() + age * 1000);
    let secure = if on_domain || app.settings().secure_cookies() { "; Secure" } else { "" };
    let cookie =
        format!("{}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={age}{secure}", unlock_cookie(&page));
    Ok(([(header::SET_COOKIE, cookie)], Redirect::to(&target)).into_response())
}

#[derive(Deserialize)]
pub struct Subscribe {
    email: String,
}

/// The answer never reveals whether an address is already subscribed.
pub async fn subscribe(
    State(app): State<App>,
    v: View,
    ip: ClientIp,
    Form(f): Form<Subscribe>,
) -> ApiResult<Response> {
    let back = |notice: &str| {
        let base = if v.base.is_empty() { "/" } else { &v.base };
        Redirect::to(&format!("{base}?notice={notice}")).into_response()
    };
    if app.settings().smtp.is_none() {
        return Err(Error::Unavailable("e-mail subscriptions are not available".into()).into());
    }
    let Ok(email) = normalise_email(&f.email) else { return Ok(back("invalid-email")) };
    let hour = Duration::from_secs(3600);
    let limited = app.limiter.check(&format!("subscribe:{ip}"), 10, hour).is_err()
        // Protects one mailbox from being flooded through many addresses.
        || app.limiter.check(&format!("subscribe-to:{email}"), 3, hour).is_err();
    if limited {
        return Ok(back("slow-down"));
    }
    let existing = app
        .db
        .opt(
            "SELECT id, confirmed FROM subscribers WHERE page_id = ? AND email = ?",
            params![&v.page.id, &email],
            |r| Ok((r.text("id")?, r.bool("confirmed")?)),
        )
        .await?;
    if matches!(existing, Some((_, true))) {
        return Ok(back("check-inbox"));
    }
    let t = token::generate("msb");
    match existing {
        Some((id, _)) => {
            app.db
                .exec(
                    "UPDATE subscribers SET token_hash = ?, created_at = ? WHERE id = ?",
                    params![t.hash, now_ms(), id],
                )
                .await?;
        }
        None => {
            app.db
                .exec(
                    "INSERT INTO subscribers (id, page_id, email, token_hash, confirmed, created_at) VALUES (?, ?, ?, ?, 0, ?)",
                    params![new_id("sub"), &v.page.id, &email, t.hash, now_ms()],
                )
                .await?;
        }
    }
    let url = format!("{}/confirm?token={}", v.page.url(&app), t.plain);
    mail::queue(&app, &email, email_templates::subscription_confirmation(&v.page.name, &url), None).await?;
    Ok(back("check-inbox"))
}

#[derive(Deserialize)]
pub struct Token {
    token: String,
    #[serde(default)]
    yes: Option<String>,
}

/// Links from mails work without access to a protected page.
async fn mail_target(app: &App, slug: &str) -> Result<Option<(Page, std::sync::Arc<Published>)>> {
    let Some(page) = pages::by_slug(app, slug).await? else { return Ok(None) };
    Ok(pages::published(app, &page).await?.map(|c| (page, c)))
}

pub async fn confirm(
    State(app): State<App>,
    Path(slug): Path<String>,
    Query(q): Query<Token>,
) -> ApiResult<Response> {
    let Some((page, c)) = mail_target(&app, &slug).await? else { return Ok(not_found()) };
    let n = app
        .db
        .exec(
            "UPDATE subscribers SET confirmed = 1 WHERE page_id = ? AND token_hash = ?",
            params![&page.id, token::hash(&q.token)],
        )
        .await?;
    // MySQL reports 0 changed rows for a second click on the same link.
    let known = n > 0
        || app
            .db
            .count(
                "SELECT COUNT(*) AS n FROM subscribers WHERE page_id = ? AND token_hash = ?",
                params![&page.id, token::hash(&q.token)],
            )
            .await?
            > 0;
    let url = page.url(&app);
    let action = Some(("View status page", url.as_str()));
    Ok(if known {
        message(
            StatusCode::OK,
            &page.name,
            &c.layout,
            "You are subscribed",
            "We will write to you when there is news about an incident or planned maintenance.",
            action,
        )
    } else {
        message(
            StatusCode::NOT_FOUND,
            &page.name,
            &c.layout,
            "This link has expired",
            "Subscribe again to get a new link.",
            action,
        )
    })
}

/// Mail scanners open links, so a plain visit only asks. One-click unsubscribe uses POST.
pub async fn unsubscribe(
    State(app): State<App>,
    Path(slug): Path<String>,
    Query(q): Query<Token>,
) -> ApiResult<Response> {
    if q.yes.is_some() {
        return remove(app, slug, q.token).await;
    }
    let Some((page, c)) = mail_target(&app, &slug).await? else { return Ok(not_found()) };
    let url = format!("{}/unsubscribe?token={}&yes=1", page.url(&app), q.token);
    Ok(message(
        StatusCode::OK,
        &page.name,
        &c.layout,
        "Stop receiving updates?",
        "You will no longer get e-mail about incidents and maintenance on this page.",
        Some(("Unsubscribe", &url)),
    ))
}

pub async fn unsubscribe_now(
    State(app): State<App>,
    Path(slug): Path<String>,
    Query(q): Query<Token>,
) -> ApiResult<Response> {
    remove(app, slug, q.token).await
}

async fn remove(app: App, slug: String, t: String) -> ApiResult<Response> {
    let Some((page, c)) = mail_target(&app, &slug).await? else { return Ok(not_found()) };
    let url = page.url(&app);
    let action = Some(("View status page", url.as_str()));
    let Some(id) = pages::verify_unsubscribe(&app, &t) else {
        return Ok(message(
            StatusCode::BAD_REQUEST,
            &page.name,
            &c.layout,
            "This link is not valid",
            "Use the link from your latest message.",
            action,
        ));
    };
    app.db.exec("DELETE FROM subscribers WHERE page_id = ? AND id = ?", params![&page.id, id]).await?;
    Ok(message(
        StatusCode::OK,
        &page.name,
        &c.layout,
        "You are unsubscribed",
        "You will not receive further messages about this page.",
        action,
    ))
}

/// Asked by a TLS proxy before it requests a certificate for a host name.
#[derive(Deserialize)]
pub struct Domain {
    domain: String,
}

pub async fn tls_ask(State(app): State<App>, Query(q): Query<Domain>) -> ApiResult<StatusCode> {
    let own = url::Url::parse(&app.settings().public_url).ok().and_then(|u| u.host_str().map(str::to_owned));
    let ok = own.is_some_and(|h| h.eq_ignore_ascii_case(&q.domain))
        || pages::by_domain(&app, &q.domain).await?.is_some();
    Ok(if ok { StatusCode::OK } else { StatusCode::NOT_FOUND })
}
