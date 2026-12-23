//! First-run wizard. It only exists until the first administrator does, and every step needs the
//! setup token from the server log, so nobody else can claim a fresh installation.

use std::{sync::Arc, time::Duration};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    middleware,
    routing::{get, post},
};
use monitorly_core::{Error, Result, new_id, now_ms};
use monitorly_db::{Db, Dialect, PoolConfig, params};
use monitorly_notifications::{Mailer, SmtpConfig};
use monitorly_security::{Vault, password, token};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{Mutex, mpsc};

use crate::{
    api::{account::normalise_email, admin::send_test_mail, ops, orgs::slugify},
    config::Config,
    http::{ApiResult, Body, security_headers},
    ratelimit::RateLimiter,
    settings::InstanceSettings,
};

struct Setup {
    config: Config,
    vault: Vault,
    /// Present when the database was configured before the wizard ran.
    db: Option<Db>,
    token: String,
    limiter: RateLimiter,
    done: Mutex<Option<mpsc::Sender<Db>>>,
}

type Shared = State<Arc<Setup>>;

pub async fn has_admin(db: &Db) -> Result<bool> {
    Ok(db.count("SELECT COUNT(*) AS n FROM users WHERE instance_admin = 1", vec![]).await? > 0)
}

/// The router and a channel that yields the database once the wizard is finished.
pub fn router(config: Config, vault: Vault, db: Option<Db>) -> (Router, mpsc::Receiver<Db>) {
    let given = config.setup_token.clone();
    let shown = given.is_none();
    let t = given.unwrap_or_else(|| token::generate("setup").plain);
    let url = config.public_url.clone().unwrap_or_else(|| format!("http://localhost:{}", config.bind.port()));
    if shown {
        tracing::info!("Open {url}/setup to finish the installation. Setup token: {t}");
    } else {
        tracing::info!(
            "Open {url}/setup to finish the installation with the token from MONITORLY_SETUP_TOKEN"
        );
    }
    let (tx, rx) = mpsc::channel(1);
    let s =
        Setup { config, vault, db, token: t, limiter: RateLimiter::default(), done: Mutex::new(Some(tx)) };
    let api = Router::new()
        .route("/setup", get(state).post(finish))
        .route("/setup/test-database", post(test_database))
        .route("/setup/test-email", post(test_email))
        .fallback(|| async {
            crate::http::ApiError::from(Error::Unavailable("the installation is not finished yet".into()))
        })
        .layer(DefaultBodyLimit::max(64 * 1024));
    let router = Router::new()
        .nest("/api/v1", api)
        .route("/healthz", get(ops::healthz))
        .route(
            "/readyz",
            get(|| async { (axum::http::StatusCode::SERVICE_UNAVAILABLE, "waiting for the setup wizard") }),
        )
        .fallback(ops::dashboard)
        .with_state(Arc::new(s))
        .layer(middleware::from_fn(security_headers));
    (router, rx)
}

async fn state(State(s): Shared) -> Json<Value> {
    Json(json!({
        "needed": true,
        "database_configured": s.db.is_some(),
        "defaults": {
            "public_url": s.config.public_url.clone().unwrap_or_default(),
            // Never the configured URL, which may contain a password.
            "database_url": s.config.default_database_url(),
        },
    }))
}

impl Setup {
    fn authorise(&self, given: &str) -> Result<()> {
        self.limiter.check("setup", 30, Duration::from_secs(60))?;
        if token::constant_time_eq(given.trim().as_bytes(), self.token.as_bytes()) {
            Ok(())
        } else {
            Err(Error::field("token", "is not the setup token from the server log"))
        }
    }
}

async fn connect(url: &str) -> Result<Db> {
    Dialect::from_url(url).map_err(|_| {
        Error::field("database_url", "must start with sqlite:, postgres://, mysql:// or mariadb://")
    })?;
    let attempt = Db::connect(url, PoolConfig { max_connections: 2, ..Default::default() });
    tokio::time::timeout(Duration::from_secs(15), attempt)
        .await
        .map_err(|_| Error::field("database_url", "the database did not answer within 15 seconds"))?
        .map_err(|e| Error::field("database_url", e.to_string()))
}

#[derive(Deserialize)]
struct TestDatabase {
    token: String,
    database_url: String,
}

async fn test_database(State(s): Shared, Body(b): Body<TestDatabase>) -> ApiResult<Json<Value>> {
    s.authorise(&b.token)?;
    Ok(Json(match connect(&b.database_url).await {
        Ok(db) => {
            let version = db.version().await.unwrap_or_default();
            db.close().await;
            json!({ "ok": true, "message": "The connection works.", "version": version })
        }
        Err(e) => {
            let message = match e {
                Error::Validation { fields, message } => fields.into_values().next().unwrap_or(message),
                e => e.to_string(),
            };
            json!({ "ok": false, "message": message })
        }
    }))
}

#[derive(Deserialize)]
struct TestEmail {
    token: String,
    smtp: SmtpConfig,
    to: String,
}

async fn test_email(State(s): Shared, Body(b): Body<TestEmail>) -> ApiResult<Json<Value>> {
    s.authorise(&b.token)?;
    Ok(Json(send_test_mail(&b.smtp, &b.to).await?))
}

#[derive(Deserialize)]
struct Admin {
    email: String,
    name: String,
    password: String,
}

#[derive(Deserialize)]
struct Finish {
    token: String,
    admin: Admin,
    organisation: String,
    database_url: Option<String>,
    public_url: String,
    smtp: Option<SmtpConfig>,
    #[serde(default = "invite")]
    registration: String,
    #[serde(default)]
    allow_private_targets: bool,
}

fn invite() -> String {
    "invite".into()
}

async fn finish(State(s): Shared, Body(b): Body<Finish>) -> ApiResult<Json<Value>> {
    s.authorise(&b.token)?;
    // Held to the end, so two submissions cannot both create an administrator.
    let mut done = s.done.lock().await;
    let tx = done.as_ref().ok_or_else(|| Error::Conflict("the installation is already finished".into()))?;

    let email = normalise_email(&b.admin.email)?;
    let name = crate::api::orgs::valid_name(&b.admin.name, 120)?;
    let organisation = crate::api::orgs::valid_name(&b.organisation, 120)
        .map_err(|_| Error::field("organisation", "is required"))?;
    password::validate(&b.admin.password, &email)?;
    if let Some(m) = &b.smtp {
        Mailer::new(m)?;
    }
    let settings = InstanceSettings {
        public_url: b.public_url.trim().trim_end_matches('/').to_owned(),
        registration: b.registration,
        allow_private_targets: b.allow_private_targets,
        smtp: b.smtp,
        ..Default::default()
    };
    settings.validate()?;

    let pool = PoolConfig { max_connections: s.config.database_connections, ..Default::default() };
    let db = match &s.db {
        Some(db) => db.clone(),
        None => {
            let url = b
                .database_url
                .filter(|u| !u.trim().is_empty())
                .unwrap_or_else(|| s.config.default_database_url());
            connect(&url).await?.close().await;
            let db = Db::open(&url, pool).await.map_err(|e| Error::field("database_url", e.to_string()))?;
            s.config.store_database_url(&url).map_err(|e| Error::Internal(e.to_string()))?;
            db
        }
    };
    if !has_admin(&db).await? {
        let hash = tokio::task::spawn_blocking(move || password::hash(&b.admin.password))
            .await
            .map_err(|e| Error::Internal(e.to_string()))??;
        let (user, org, now) = (new_id("usr"), new_id("org"), now_ms());
        settings.save(&db, &s.vault).await?;
        let mut t = db.begin().await?;
        t.exec(
            "INSERT INTO orgs (id, name, slug, settings, created_at) VALUES (?, ?, ?, ?, ?)",
            params![
                &org,
                &organisation,
                format!("{}-{}", slugify(&organisation), &org[org.len() - 6..]),
                monitorly_db::json(&monitorly_core::model::OrgSettings::default()),
                now
            ],
        )
        .await?;
        t.exec(
            "INSERT INTO members (org_id, user_id, role, joined_at) VALUES (?, ?, 'owner', ?)",
            params![&org, &user, now],
        )
        .await?;
        t.exec(
            "INSERT INTO users (id, email, name, password_hash, email_verified, totp_enabled, totp_last_step, instance_admin, disabled, \
             timezone, failed_logins, locked_until, created_at) VALUES (?, ?, ?, ?, 1, 0, 0, 1, 0, 'UTC', 0, 0, ?)",
            params![&user, &email, name, hash, now],
        )
        .await?;
        t.commit().await?;
    }
    tx.send(db).await.map_err(|_| Error::Unavailable("the server is stopping".into()))?;
    *done = None;
    Ok(Json(json!({ "ok": true })))
}
