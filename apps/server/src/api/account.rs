//! Registration, sign-in, two-factor authentication and the signed-in user's own account.

use std::time::Duration;

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use monitorly_core::{
    Error, Result,
    model::{Organisation, Page, Session},
    new_id, now_ms,
    permission::Role,
};
use monitorly_db::{Row, clip, params};
use monitorly_notifications::email_templates;
use monitorly_plugins::Capability;
use monitorly_security::{password, token, totp};
use serde::Deserialize;
use serde_json::{Value, json};

use super::orgs;
use crate::{
    auth::{Auth, SESSION_COOKIE, SESSION_MS},
    http::{ApiError, ApiResult, Body, ClientIp, user_agent},
    repo::{self, Audit},
    services::mail,
    state::App,
};

const MINUTE: Duration = Duration::from_secs(60);

pub fn normalise_email(raw: &str) -> Result<String> {
    let e = raw.trim().to_lowercase();
    let ok = e.len() <= 254
        && !e.chars().any(|c| c.is_whitespace() || c.is_control() || "<>\",;()".contains(c))
        && e.split_once('@')
            .is_some_and(|(a, b)| !a.is_empty() && b.len() > 2 && !b.contains('@') && !b.starts_with('.'));
    if ok { Ok(e) } else { Err(Error::field("email", "is not a valid e-mail address")) }
}

async fn hash_password(p: String) -> Result<String> {
    tokio::task::spawn_blocking(move || password::hash(&p))
        .await
        .map_err(|e| Error::Internal(e.to_string()))?
}

pub async fn verify_password(p: String, hash: String) -> Result<bool> {
    tokio::task::spawn_blocking(move || password::verify(&p, &hash))
        .await
        .map_err(|e| Error::Internal(e.to_string()))
}

pub async fn config(State(app): State<App>) -> Json<Value> {
    let s = app.settings();
    let plugins: Vec<Value> = app
        .plugins
        .capabilities()
        .into_iter()
        .filter_map(|(id, c)| match c {
            Capability::AuthProvider { name } => Some(json!({ "id": id, "name": name })),
            _ => None,
        })
        .collect();
    Json(json!({
        "registration": s.registration,
        "email_enabled": s.smtp.is_some(),
        "auth_plugins": plugins,
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

pub struct NewUser<'a> {
    pub email: &'a str,
    pub name: &'a str,
    /// Empty for accounts that sign in through a plugin.
    pub password: String,
    pub external_id: Option<String>,
    pub verified: bool,
    pub instance_admin: bool,
}

pub async fn create_user(app: &App, u: NewUser<'_>) -> Result<String> {
    let name = u.name.trim();
    if name.is_empty() || name.chars().count() > 120 {
        return Err(Error::field("name", "must have between 1 and 120 characters"));
    }
    let hash = if u.external_id.is_some() {
        String::new()
    } else {
        password::validate(&u.password, u.email)?;
        hash_password(u.password).await?
    };
    let id = new_id("usr");
    app.db
        .exec(
            "INSERT INTO users (id, email, name, password_hash, external_id, email_verified, totp_enabled, totp_last_step, instance_admin, \
             disabled, timezone, failed_logins, locked_until, created_at) VALUES (?, ?, ?, ?, ?, ?, 0, 0, ?, 0, 'UTC', 0, 0, ?)",
            params![&id, u.email, name, hash, u.external_id, u.verified, u.instance_admin, now_ms()],
        )
        .await
        .map_err(|e| match e {
            Error::Conflict(_) => Error::field("email", "is already registered"),
            e => e,
        })?;
    Ok(id)
}

#[derive(Deserialize)]
pub struct Register {
    email: String,
    name: String,
    password: String,
    invite: Option<String>,
}

pub async fn register(
    State(app): State<App>,
    ip: ClientIp,
    headers: HeaderMap,
    Body(b): Body<Register>,
) -> ApiResult<Response> {
    app.limiter.check(&format!("register:{ip}"), 10, MINUTE * 60)?;
    let email = normalise_email(&b.email)?;
    let s = app.settings();
    let invite = match &b.invite {
        Some(t) => Some(invitation(&app, t).await?),
        None => None,
    };
    let invited = invite.as_ref().is_some_and(|i| i.email == email);
    if invite.is_some() && !invited {
        return Err(Error::field("email", "must be the address the invitation was sent to").into());
    }
    match s.registration.as_str() {
        "open" => {}
        "invite" if invited => {}
        "invite" => return Err(Error::Forbidden("registration needs an invitation".into()).into()),
        _ if invited => {}
        _ => return Err(Error::Forbidden("registration is closed".into()).into()),
    }
    let id = create_user(
        &app,
        NewUser {
            email: &email,
            name: &b.name,
            password: b.password,
            external_id: None,
            // An invitation link sent by mail proves the address, but links can also be copied.
            verified: false,
            instance_admin: false,
        },
    )
    .await?;
    if let Some(i) = invite {
        orgs::join(&app, &i.org_id, &id, i.role).await?;
        app.db.exec("DELETE FROM invitations WHERE id = ?", params![i.id]).await?;
    } else {
        orgs::create_org(&app, &format!("{}'s organisation", b.name.trim()), &id).await?;
    }
    Audit {
        org: None,
        actor: &email,
        ip: &ip.to_string(),
        action: "user.registered",
        target: &id,
        details: Value::Null,
    }
    .write(&app.db)
    .await?;
    if s.smtp.is_some() {
        send_verification(&app, &id, &email).await?;
    }
    let user = repo::user(&app.db, &id).await?;
    let body = json!({ "user": user, "verification_required": s.require_email_verification });
    if s.require_email_verification {
        return Ok((StatusCode::CREATED, Json(body)).into_response());
    }
    let cookie = start_session(&app, &id, &ip, &headers).await?;
    Ok((StatusCode::CREATED, [(header::SET_COOKIE, cookie)], Json(body)).into_response())
}

async fn link(app: &App, user: &str, purpose: &str, hours: i64) -> Result<String> {
    let t = token::generate("mln");
    app.db.exec("DELETE FROM user_links WHERE user_id = ? AND purpose = ?", params![user, purpose]).await?;
    app.db
        .exec(
            "INSERT INTO user_links (token_hash, user_id, purpose, expires_at) VALUES (?, ?, ?, ?)",
            params![t.hash, user, purpose, now_ms() + hours * 3_600_000],
        )
        .await?;
    Ok(t.plain)
}

/// Consumes a single-use link and returns its user.
async fn redeem(app: &App, t: &str, purpose: &str) -> Result<String> {
    let hash = token::hash(t);
    let user = app
        .db
        .opt(
            "SELECT user_id FROM user_links WHERE token_hash = ? AND purpose = ? AND expires_at > ?",
            params![&hash, purpose, now_ms()],
            |r| r.text("user_id"),
        )
        .await?;
    // The delete decides a race between two requests with the same link.
    match user {
        Some(u) if app.db.exec("DELETE FROM user_links WHERE token_hash = ?", params![hash]).await? == 1 => {
            Ok(u)
        }
        _ => Err(Error::field("token", "is not valid or has expired")),
    }
}

async fn send_verification(app: &App, user: &str, email: &str) -> Result<()> {
    let t = link(app, user, "verify", 48).await?;
    let url = app.link(&format!("/verify-email?token={t}"));
    mail::queue(app, email, email_templates::verify_address("Monitorly", &url), None).await
}

pub async fn start_session(app: &App, user: &str, ip: &ClientIp, headers: &HeaderMap) -> Result<String> {
    let t = token::generate("mse");
    let now = now_ms();
    app.db
        .exec(
            "INSERT INTO sessions (id, token_hash, user_id, ip, user_agent, created_at, last_seen_at, expires_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            params![new_id("ses"), t.hash, user, ip.to_string(), user_agent(headers), now, now, now + SESSION_MS],
        )
        .await?;
    app.db
        .exec(
            "UPDATE users SET last_login_at = ?, failed_logins = 0, locked_until = 0 WHERE id = ?",
            params![now, user],
        )
        .await?;
    Ok(session_cookie(app, &t.plain, SESSION_MS / 1000))
}

fn session_cookie(app: &App, value: &str, max_age: i64) -> String {
    let secure = if app.settings().secure_cookies() { "; Secure" } else { "" };
    format!("{SESSION_COOKIE}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{secure}")
}

#[derive(Deserialize)]
pub struct Login {
    email: String,
    password: String,
    code: Option<String>,
    provider: Option<String>,
}

struct Account {
    id: String,
    hash: String,
    verified: bool,
    totp: Option<String>,
    last_step: i64,
    disabled: bool,
    failed: i64,
    locked_until: i64,
}

fn account_row(r: &Row) -> Result<Account> {
    Ok(Account {
        id: r.text("id")?,
        hash: r.text("password_hash")?,
        verified: r.bool("email_verified")?,
        totp: if r.bool("totp_enabled")? { r.opt_text("totp_secret")? } else { None },
        last_step: r.int("totp_last_step")?,
        disabled: r.bool("disabled")?,
        failed: r.int("failed_logins")?,
        locked_until: r.int("locked_until")?,
    })
}

pub async fn login(
    State(app): State<App>,
    ip: ClientIp,
    headers: HeaderMap,
    Body(b): Body<Login>,
) -> ApiResult<Response> {
    app.limiter.check(&format!("login:{ip}"), 20, MINUTE)?;
    if b.password.len() > 512 {
        return Err(ApiError::login("invalid_credentials"));
    }
    let account = match &b.provider {
        Some(plugin) => external_account(&app, plugin, &b.email, &b.password).await?,
        None => local_account(&app, &ip, &b).await?,
    };
    if account.disabled {
        return Err(ApiError::login("invalid_credentials"));
    }
    if let Some(sealed) = &account.totp {
        // Only someone who knows the password gets here, so nobody else can cause this pause.
        if account.locked_until > now_ms() {
            return Err(ApiError::login("locked"));
        }
        let Some(code) = b.code.as_deref().map(str::trim).filter(|c| !c.is_empty()) else {
            return Err(ApiError::login("totp_required"));
        };
        if !check_second_factor(&app, &account.id, sealed, account.last_step, code).await? {
            failed_code(&app, &account).await?;
            return Err(ApiError::login("totp_required"));
        }
    }
    if b.provider.is_none() && !account.verified && app.settings().require_email_verification {
        return Err(ApiError::login("email_unverified"));
    }
    let cookie = start_session(&app, &account.id, &ip, &headers).await?;
    let user = repo::user(&app.db, &account.id).await?;
    Audit {
        org: None,
        actor: &user.email,
        ip: &ip.to_string(),
        action: "user.signed_in",
        target: &user.id,
        details: json!({ "provider": b.provider }),
    }
    .write(&app.db)
    .await?;
    Ok(([(header::SET_COOKIE, cookie)], Json(json!({ "user": user }))).into_response())
}

/// Failures are counted for the address typed in, whether an account exists or not, so the answer
/// says nothing about that. They count per client address: a stranger's guesses do not lock out the
/// owner. The higher limit for all clients together slows down guessing from many addresses.
async fn local_account(app: &App, ip: &ClientIp, b: &Login) -> ApiResult<Account> {
    let email = clip(&b.email.trim().to_lowercase(), 254);
    let (here, anywhere) = (format!("login-failed:{email}|{ip}"), format!("login-failed:{email}"));
    if app.limiter.peek(&here, 10, MINUTE * 15).and(app.limiter.peek(&anywhere, 200, MINUTE * 60)).is_err() {
        return Err(ApiError::login("locked"));
    }
    let failed = || {
        let _ = app.limiter.check(&here, 10, MINUTE * 15);
        let _ = app.limiter.check(&anywhere, 200, MINUTE * 60);
        Err(ApiError::login("invalid_credentials"))
    };
    let account = app.db.opt("SELECT * FROM users WHERE email = ?", params![&email], account_row).await?;
    let Some(a) = account.filter(|a| !a.hash.is_empty()) else {
        // Costs the same as a real check, so response time does not reveal which accounts exist.
        verify_password(b.password.clone(), DUMMY_HASH.into()).await?;
        return failed();
    };
    if !verify_password(b.password.clone(), a.hash.clone()).await? {
        return failed();
    }
    Ok(a)
}

const DUMMY_HASH: &str =
    "$argon2id$v=19$m=19456,t=2,p=1$c29tZXNhbHRzb21lc2FsdA$Rf4yZ0Yd2Tz5m8T0Y1m6s0b8b3H1n3m3h8o3l0o2r5E";

/// After ten wrong codes in a row the account pauses for a while, longer each time.
async fn failed_code(app: &App, a: &Account) -> Result<()> {
    let failed = a.failed + 1;
    let lock = if failed % 10 == 0 { now_ms() + (failed / 10).min(12) * 5 * 60_000 } else { 0 };
    app.db
        .exec(
            "UPDATE users SET failed_logins = ?, locked_until = ? WHERE id = ?",
            params![failed, lock, &a.id],
        )
        .await
        .map(drop)
}

/// Signs in through a plugin. The account is linked by the external identifier. An existing local
/// account is never taken over just because the external service claims the same address.
async fn external_account(app: &App, plugin: &str, username: &str, password: &str) -> ApiResult<Account> {
    let Some(i) = app.plugins.authenticate(plugin, username, password).await? else {
        return Err(ApiError::login("invalid_credentials"));
    };
    let external = clip(&format!("{plugin}:{}", i.external_id), 255);
    let find = || app.db.opt("SELECT * FROM users WHERE external_id = ?", params![&external], account_row);
    if let Some(a) = find().await? {
        return Ok(a);
    }
    let email = normalise_email(&i.email)?;
    let id = create_user(
        app,
        NewUser {
            email: &email,
            name: &i.name,
            password: String::new(),
            external_id: Some(external.clone()),
            verified: true,
            instance_admin: false,
        },
    )
    .await
    .map_err(|e| match e {
        Error::Validation { fields, .. } if fields.contains_key("email") => Error::Conflict(
            "an account with this e-mail address already exists; sign in with its password".into(),
        ),
        e => e,
    })?;
    orgs::create_org(app, &format!("{}'s organisation", i.name.trim()), &id).await?;
    find().await?.ok_or_else(|| Error::Internal("account vanished".into()).into())
}

pub fn totp_context(user: &str) -> String {
    format!("totp:{user}")
}

async fn totp_secret(app: &App, user: &str, sealed: &str) -> Result<Vec<u8>> {
    hex::decode(app.vault.decrypt(sealed, &totp_context(user))?.as_bytes())
        .map_err(|_| Error::Internal("stored TOTP secret is malformed".into()))
}

/// Accepts an authenticator code or a recovery code; both work once.
async fn check_second_factor(
    app: &App,
    user: &str,
    sealed: &str,
    last_step: i64,
    code: &str,
) -> Result<bool> {
    let secret = totp_secret(app, user, sealed).await?;
    if let Some(step) = totp::verify(&secret, code, now_ms(), last_step) {
        let n = app
            .db
            .exec(
                "UPDATE users SET totp_last_step = ? WHERE id = ? AND totp_last_step < ?",
                params![step, user, step],
            )
            .await?;
        return Ok(n == 1);
    }
    let hash = token::hash(&code.to_uppercase());
    Ok(app
        .db
        .exec("DELETE FROM recovery_codes WHERE user_id = ? AND code_hash = ?", params![user, hash])
        .await?
        == 1)
}

pub async fn logout(State(app): State<App>, auth: Auth) -> ApiResult<Response> {
    let id = auth.session()?;
    app.db.exec("DELETE FROM sessions WHERE id = ?", params![id]).await?;
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, session_cookie(&app, "", 0))]).into_response())
}

#[derive(Deserialize)]
pub struct EmailOnly {
    email: String,
}

/// Always 204: the response must not reveal whether an account exists.
pub async fn forgot(State(app): State<App>, ip: ClientIp, Body(b): Body<EmailOnly>) -> ApiResult<StatusCode> {
    app.limiter.check(&format!("forgot:{ip}"), 5, MINUTE * 15)?;
    let user = app
        .db
        .opt(
            "SELECT id, email FROM users WHERE email = ? AND disabled = 0 AND external_id IS NULL",
            params![b.email.trim().to_lowercase()],
            |r| Ok((r.text("id")?, r.text("email")?)),
        )
        .await?;
    if let Some((id, email)) = user {
        let t = link(&app, &id, "reset", 1).await?;
        let url = app.link(&format!("/reset-password?token={t}"));
        mail::queue(&app, &email, email_templates::password_reset("Monitorly", &url, "1 hour"), None).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct Reset {
    token: String,
    password: String,
}

pub async fn reset(State(app): State<App>, ip: ClientIp, Body(b): Body<Reset>) -> ApiResult<StatusCode> {
    app.limiter.check(&format!("reset:{ip}"), 10, MINUTE * 15)?;
    password::validate(&b.password, "")?;
    let user = redeem(&app, &b.token, "reset").await?;
    set_password(&app, &user, b.password).await?;
    app.db.exec("DELETE FROM sessions WHERE user_id = ?", params![&user]).await?;
    // Receiving the link proves control of the address.
    app.db.exec("UPDATE users SET email_verified = 1 WHERE id = ?", params![&user]).await?;
    Audit {
        org: None,
        actor: &user,
        ip: &ip.to_string(),
        action: "user.password_reset",
        target: &user,
        details: Value::Null,
    }
    .write(&app.db)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn set_password(app: &App, user: &str, p: String) -> Result<()> {
    let hash = hash_password(p).await?;
    app.db
        .exec(
            "UPDATE users SET password_hash = ?, failed_logins = 0, locked_until = 0 WHERE id = ?",
            params![hash, user],
        )
        .await
        .map(drop)
}

#[derive(Deserialize)]
pub struct TokenOnly {
    token: String,
}

pub async fn verify_email(
    State(app): State<App>,
    ip: ClientIp,
    Body(b): Body<TokenOnly>,
) -> ApiResult<StatusCode> {
    app.limiter.check(&format!("verify:{ip}"), 20, MINUTE)?;
    let user = redeem(&app, &b.token, "verify").await?;
    app.db.exec("UPDATE users SET email_verified = 1 WHERE id = ?", params![user]).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn resend_verification(
    State(app): State<App>,
    ip: ClientIp,
    Body(b): Body<EmailOnly>,
) -> ApiResult<StatusCode> {
    app.limiter.check(&format!("resend:{ip}"), 5, MINUTE * 15)?;
    let user = app
        .db
        .opt(
            "SELECT id, email FROM users WHERE email = ? AND email_verified = 0 AND disabled = 0",
            params![b.email.trim().to_lowercase()],
            |r| Ok((r.text("id")?, r.text("email")?)),
        )
        .await?;
    if let Some((id, email)) = user {
        send_verification(&app, &id, &email).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn me(State(app): State<App>, auth: Auth) -> ApiResult<Json<Value>> {
    let mut organisations = orgs::of_user(&app, &auth.user.id).await?;
    if let crate::auth::Credential::ApiToken { org_id, .. } = &auth.credential {
        organisations.retain(|o| o.id == *org_id);
    }
    Ok(Json(json!({ "user": auth.user, "organisations": organisations })))
}

#[derive(Deserialize)]
pub struct Profile {
    name: Option<String>,
    timezone: Option<String>,
}

pub async fn update_me(State(app): State<App>, auth: Auth, Body(b): Body<Profile>) -> ApiResult<Response> {
    auth.session()?;
    let name = b.name.unwrap_or(auth.user.name.clone());
    if name.trim().is_empty() || name.chars().count() > 120 {
        return Err(Error::field("name", "must have between 1 and 120 characters").into());
    }
    let timezone = b.timezone.unwrap_or(auth.user.timezone.clone());
    monitorly_engine::time::timezone(&timezone)?;
    app.db
        .exec(
            "UPDATE users SET name = ?, timezone = ? WHERE id = ?",
            params![name.trim(), timezone, &auth.user.id],
        )
        .await?;
    Ok(Json(repo::user(&app.db, &auth.user.id).await?).into_response())
}

/// Asks for the password again before a sensitive change.
pub async fn confirm_password(app: &App, auth: &Auth, given: &str) -> Result<()> {
    auth.session()?;
    app.limiter.check(&format!("confirm:{}", auth.user.id), 10, MINUTE * 5)?;
    let hash = app
        .db
        .opt("SELECT password_hash FROM users WHERE id = ?", params![&auth.user.id], |r| {
            r.text("password_hash")
        })
        .await?
        .unwrap_or_default();
    if hash.is_empty() {
        return Err(Error::Forbidden(
            "this account signs in through a plugin and has no local password".into(),
        ));
    }
    if given.len() <= 512 && verify_password(given.to_owned(), hash).await? {
        Ok(())
    } else {
        Err(Error::field("password", "is not correct"))
    }
}

#[derive(Deserialize)]
pub struct ChangePassword {
    current: String,
    password: String,
}

pub async fn change_password(
    State(app): State<App>,
    auth: Auth,
    Body(b): Body<ChangePassword>,
) -> ApiResult<StatusCode> {
    confirm_password(&app, &auth, &b.current).await.map_err(|e| match e {
        Error::Validation { .. } => Error::field("current", "is not correct"),
        e => e,
    })?;
    password::validate(&b.password, &auth.user.email)?;
    set_password(&app, &auth.user.id, b.password).await?;
    app.db
        .exec("DELETE FROM sessions WHERE user_id = ? AND id <> ?", params![&auth.user.id, auth.session()?])
        .await?;
    Audit {
        org: None,
        actor: &auth.user.email,
        ip: &auth.ip,
        action: "user.password_changed",
        target: &auth.user.id,
        details: Value::Null,
    }
    .write(&app.db)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct PasswordOnly {
    password: String,
}

pub async fn totp_start(
    State(app): State<App>,
    auth: Auth,
    Body(b): Body<PasswordOnly>,
) -> ApiResult<Json<Value>> {
    confirm_password(&app, &auth, &b.password).await?;
    if auth.user.totp_enabled {
        return Err(Error::Conflict("two-factor authentication is already on".into()).into());
    }
    let secret = totp::new_secret();
    let sealed = app.vault.encrypt(&hex::encode(secret), &totp_context(&auth.user.id))?;
    app.db
        .exec(
            "UPDATE users SET totp_secret = ?, totp_last_step = 0 WHERE id = ?",
            params![sealed, &auth.user.id],
        )
        .await?;
    let url = totp::otpauth_url(&secret, &auth.user.email);
    let qr = qrcode::QrCode::new(&url)
        .map_err(|e| Error::Internal(e.to_string()))?
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(200, 200)
        .build();
    Ok(Json(json!({ "secret": totp::base32(&secret), "otpauth_url": url, "qr_svg": qr })))
}

#[derive(Deserialize)]
pub struct CodeOnly {
    code: String,
}

pub async fn totp_confirm(
    State(app): State<App>,
    auth: Auth,
    Body(b): Body<CodeOnly>,
) -> ApiResult<Json<Value>> {
    auth.session()?;
    app.limiter.check(&format!("totp:{}", auth.user.id), 10, MINUTE)?;
    let sealed = app
        .db
        .opt("SELECT totp_secret FROM users WHERE id = ? AND totp_enabled = 0", params![&auth.user.id], |r| {
            r.opt_text("totp_secret")
        })
        .await?
        .flatten()
        .ok_or_else(|| Error::Conflict("start the setup first".into()))?;
    let secret = totp_secret(&app, &auth.user.id, &sealed).await?;
    let step =
        totp::verify(&secret, &b.code, now_ms(), 0).ok_or_else(|| Error::field("code", "is not correct"))?;
    let codes = totp::recovery_codes();
    let mut tx = app.db.begin().await?;
    tx.exec(
        "UPDATE users SET totp_enabled = 1, totp_last_step = ? WHERE id = ?",
        params![step, &auth.user.id],
    )
    .await?;
    tx.exec("DELETE FROM recovery_codes WHERE user_id = ?", params![&auth.user.id]).await?;
    for c in &codes {
        tx.exec(
            "INSERT INTO recovery_codes (user_id, code_hash) VALUES (?, ?)",
            params![&auth.user.id, token::hash(c)],
        )
        .await?;
    }
    tx.commit().await?;
    Audit {
        org: None,
        actor: &auth.user.email,
        ip: &auth.ip,
        action: "user.totp_enabled",
        target: &auth.user.id,
        details: Value::Null,
    }
    .write(&app.db)
    .await?;
    Ok(Json(json!({ "recovery_codes": codes })))
}

#[derive(Deserialize)]
pub struct DisableTotp {
    password: String,
    code: String,
}

pub async fn totp_disable(
    State(app): State<App>,
    auth: Auth,
    Body(b): Body<DisableTotp>,
) -> ApiResult<StatusCode> {
    confirm_password(&app, &auth, &b.password).await?;
    let a = app
        .db
        .opt("SELECT * FROM users WHERE id = ?", params![&auth.user.id], account_row)
        .await?
        .ok_or(Error::Unauthenticated)?;
    let sealed = a.totp.ok_or_else(|| Error::Conflict("two-factor authentication is not on".into()))?;
    if !check_second_factor(&app, &a.id, &sealed, a.last_step, &b.code).await? {
        return Err(Error::field("code", "is not correct").into());
    }
    app.db.exec("UPDATE users SET totp_enabled = 0, totp_secret = NULL WHERE id = ?", params![&a.id]).await?;
    app.db.exec("DELETE FROM recovery_codes WHERE user_id = ?", params![&a.id]).await?;
    Audit {
        org: None,
        actor: &auth.user.email,
        ip: &auth.ip,
        action: "user.totp_disabled",
        target: &a.id,
        details: Value::Null,
    }
    .write(&app.db)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn sessions(State(app): State<App>, auth: Auth) -> ApiResult<Json<Page<Session>>> {
    let current = auth.session()?;
    let list = app
        .db
        .all(
            "SELECT * FROM sessions WHERE user_id = ? AND expires_at > ? ORDER BY last_seen_at DESC LIMIT 200",
            params![&auth.user.id, now_ms()],
            |r| {
                let id = r.text("id")?;
                Ok(Session {
                    current: id == current,
                    id,
                    ip: r.text("ip")?,
                    user_agent: r.text("user_agent")?,
                    created_at: r.int("created_at")?,
                    last_seen_at: r.int("last_seen_at")?,
                    expires_at: r.int("expires_at")?,
                })
            },
        )
        .await?;
    Ok(Json(list.into()))
}

pub async fn end_session(
    State(app): State<App>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    auth.session()?;
    app.db.exec("DELETE FROM sessions WHERE user_id = ? AND id = ?", params![&auth.user.id, id]).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn end_other_sessions(State(app): State<App>, auth: Auth) -> ApiResult<StatusCode> {
    app.db
        .exec("DELETE FROM sessions WHERE user_id = ? AND id <> ?", params![&auth.user.id, auth.session()?])
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub struct Invite {
    pub id: String,
    pub org_id: String,
    pub email: String,
    pub role: Role,
}

pub async fn invitation(app: &App, t: &str) -> Result<Invite> {
    app.db
        .opt(
            "SELECT id, org_id, email, role FROM invitations WHERE token_hash = ? AND expires_at > ?",
            params![token::hash(t), now_ms()],
            |r| {
                Ok(Invite {
                    id: r.text("id")?,
                    org_id: r.text("org_id")?,
                    email: r.text("email")?,
                    role: Role::parse(&r.text("role")?).unwrap_or(Role::Viewer),
                })
            },
        )
        .await?
        .ok_or_else(|| Error::field("token", "is not valid or has expired"))
}

pub async fn accept_invitation(
    State(app): State<App>,
    auth: Auth,
    Body(b): Body<TokenOnly>,
) -> ApiResult<Json<Organisation>> {
    auth.session()?;
    let i = invitation(&app, &b.token).await?;
    if i.email != auth.user.email {
        return Err(Error::Forbidden(format!("this invitation is for {}", i.email)).into());
    }
    orgs::join(&app, &i.org_id, &auth.user.id, i.role).await?;
    app.db.exec("DELETE FROM invitations WHERE id = ?", params![i.id]).await?;
    let org = orgs::of_user(&app, &auth.user.id).await?.into_iter().find(|o| o.id == i.org_id);
    Ok(Json(org.ok_or(Error::NotFound("organisation"))?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emails() {
        assert_eq!(normalise_email(" Ada@Example.COM ").unwrap(), "ada@example.com");
        for bad in ["", "a", "a@b@c.d", "a b@c.de", "a@.com", "x\r\nBcc: y@z.com", "<a@b.com>"] {
            assert!(normalise_email(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_dummy_hash_is_well_formed() {
        // A malformed hash would return immediately and reveal unknown accounts by timing.
        let start = std::time::Instant::now();
        assert!(!password::verify("x", DUMMY_HASH));
        assert!(start.elapsed() > Duration::from_millis(2));
    }
}
