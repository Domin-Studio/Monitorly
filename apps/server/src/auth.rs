//! Who is calling and what they may do. Every organisation route goes through [`Org`], so access
//! control cannot be forgotten in a handler: without it there is no organisation ID to query with.

use std::time::Duration;

use axum::{
    extract::{FromRequestParts, RawPathParams},
    http::{Method, request::Parts},
};
use monitorly_core::{
    Error, Millis,
    model::User,
    now_ms,
    permission::{Role, Scope},
};
use monitorly_db::params;
use monitorly_security::token;

use crate::{
    http::{self, ApiError, ClientIp},
    repo,
    state::App,
};

pub const SESSION_COOKIE: &str = "monitorly_session";
pub const SESSION_MS: Millis = 30 * 86_400_000;

#[derive(Debug, Clone)]
pub enum Credential {
    Session { id: String },
    ApiToken { id: String, org_id: String, scopes: Vec<Scope> },
}

#[derive(Debug, Clone)]
pub struct Auth {
    pub user: User,
    pub credential: Credential,
    pub ip: String,
}

impl Auth {
    /// Account and instance management is not available to API tokens.
    pub fn session(&self) -> Result<&str, Error> {
        match &self.credential {
            Credential::Session { id } => Ok(id),
            Credential::ApiToken { .. } => {
                Err(Error::Forbidden("this action needs a signed-in user, not an API token".into()))
            }
        }
    }

    pub fn instance_admin(&self) -> Result<(), Error> {
        self.session()?;
        if self.user.instance_admin {
            Ok(())
        } else {
            Err(Error::Forbidden("only instance administrators can do this".into()))
        }
    }
}

impl FromRequestParts<App> for Auth {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> Result<Self, ApiError> {
        if let Some(a) = parts.extensions.get::<Auth>() {
            return Ok(a.clone());
        }
        let Ok(ClientIp(ip)) = ClientIp::from_request_parts(parts, app).await;
        let ip = ip.to_string();
        let now = now_ms();
        let auth = if let Some(t) = http::bearer(&parts.headers) {
            let hash = token::hash(t);
            let found = app
                .db
                .opt(
                    "SELECT id, org_id, user_id, scopes, expires_at, last_used_at FROM api_tokens WHERE token_hash = ?",
                    params![&hash],
                    |r| {
                        Ok((
                            r.text("id")?,
                            r.text("org_id")?,
                            r.text("user_id")?,
                            r.json::<Vec<String>>("scopes")?,
                            r.opt_int("expires_at")?,
                            r.opt_int("last_used_at")?,
                        ))
                    },
                )
                .await?;
            let Some((id, org_id, user_id, scopes, expires, used)) = found else {
                // Slows guessing without affecting valid clients behind the same address.
                app.limiter.check(&format!("badtoken:{ip}"), 30, Duration::from_secs(60))?;
                return Err(Error::Unauthenticated.into());
            };
            if expires.is_some_and(|e| e <= now) {
                return Err(Error::Unauthenticated.into());
            }
            app.limiter.check(&format!("token:{id}"), 600, Duration::from_secs(60))?;
            if used.is_none_or(|u| now - u > 60_000) {
                app.db.exec("UPDATE api_tokens SET last_used_at = ? WHERE id = ?", params![now, &id]).await?;
            }
            let scopes = scopes.iter().filter_map(|s| Scope::parse(s)).collect();
            let user = repo::user(&app.db, &user_id).await?;
            Auth { user, credential: Credential::ApiToken { id, org_id, scopes }, ip }
        } else {
            let Some(t) = http::cookie(&parts.headers, SESSION_COOKIE) else {
                return Err(Error::Unauthenticated.into());
            };
            // A cross-site form cannot set custom headers, and a cross-origin script needs a CORS
            // preflight that this server never grants.
            let safe = matches!(parts.method, Method::GET | Method::HEAD);
            if !safe && !parts.headers.contains_key("x-monitorly-csrf") {
                return Err(Error::Forbidden("the X-Monitorly-Csrf header is missing".into()).into());
            }
            let session = app
                .db
                .opt(
                    "SELECT id, user_id, last_seen_at FROM sessions WHERE token_hash = ? AND expires_at > ?",
                    params![token::hash(t), now],
                    |r| Ok((r.text("id")?, r.text("user_id")?, r.int("last_seen_at")?)),
                )
                .await?;
            let Some((id, user_id, seen)) = session else { return Err(Error::Unauthenticated.into()) };
            app.limiter.check(&format!("session:{id}"), 1200, Duration::from_secs(60))?;
            if now - seen > 300_000 {
                app.db
                    .exec(
                        "UPDATE sessions SET last_seen_at = ?, expires_at = ?, ip = ? WHERE id = ?",
                        params![now, now + SESSION_MS, &ip, &id],
                    )
                    .await?;
            }
            Auth { user: repo::user(&app.db, &user_id).await?, credential: Credential::Session { id }, ip }
        };
        if auth.user.disabled {
            return Err(Error::Unauthenticated.into());
        }
        parts.extensions.insert(auth.clone());
        Ok(auth)
    }
}

/// The caller inside the organisation named by `{org}` in the path.
#[derive(Debug, Clone)]
pub struct Org {
    pub id: String,
    pub role: Role,
    pub auth: Auth,
}

impl Org {
    pub fn allows(&self, scope: Scope) -> bool {
        self.role.allows(scope)
            && match &self.auth.credential {
                Credential::Session { .. } => true,
                Credential::ApiToken { scopes, .. } => scopes.contains(&scope),
            }
    }

    pub fn require(&self, scope: Scope) -> Result<(), Error> {
        if self.allows(scope) {
            Ok(())
        } else {
            Err(Error::Forbidden(format!("this needs the `{}` permission", scope.as_str())))
        }
    }
}

impl FromRequestParts<App> for Org {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> Result<Self, ApiError> {
        let params = RawPathParams::from_request_parts(parts, app)
            .await
            .map_err(|e| Error::Internal(format!("path parameters: {e}")))?;
        let id = params
            .iter()
            .find(|(k, _)| *k == "org")
            .map(|(_, v)| v.to_owned())
            .ok_or_else(|| Error::Internal("route has no {org} parameter".into()))?;
        Org::resolve(app, Auth::from_request_parts(parts, app).await?, id).await
    }
}

impl Org {
    pub async fn resolve(app: &App, auth: Auth, id: String) -> Result<Self, ApiError> {
        if let Credential::ApiToken { org_id, .. } = &auth.credential
            && *org_id != id
        {
            return Err(Error::NotFound("organisation").into());
        }
        let role = app
            .db
            .opt(
                "SELECT role FROM members WHERE org_id = ? AND user_id = ?",
                params![&id, &auth.user.id],
                |r| r.text("role"),
            )
            .await?
            .and_then(|r| Role::parse(&r));
        // Outsiders learn nothing about which organisations exist.
        let role = role.ok_or(Error::NotFound("organisation"))?;
        Ok(Self { id, role, auth })
    }
}
