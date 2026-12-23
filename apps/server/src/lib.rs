//! The Monitorly server: monitoring engine, REST API, dashboard and status pages in one process.

pub mod api;
pub mod auth;
pub mod config;
pub mod http;
pub mod ratelimit;
pub mod repo;
pub mod services;
pub mod settings;
pub mod setup;
pub mod state;

use std::{net::SocketAddr, sync::Arc, time::Duration};

use anyhow::{Context, Result};
use arc_swap::ArcSwap;
use axum::{
    Router,
    extract::{Request, State},
    response::IntoResponse,
};
use monitorly_db::{Db, PoolConfig};
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

use crate::{config::Config, services as svc, state::App};

/// Starts every background service.
async fn start(config: Config, db: Db, stop: &CancellationToken) -> Result<App> {
    let (app, rx) = App::new(config, db, stop.child_token()).await?;
    let last_alive = settings::get(&app.db, svc::retention::ALIVE).await?.and_then(|v| v.parse().ok());
    app.spawn(svc::writer::run(app.clone(), rx.writes));
    app.spawn(svc::events::run(app.clone(), rx.events));
    svc::plugins::start(&app).await?;
    svc::engine::load(&app, last_alive).await?;
    svc::incidents::resume(&app, last_alive).await?;
    svc::agents::start(&app).await?;
    app.spawn(svc::engine::run_scheduler(app.clone()));
    app.spawn(svc::outbox::run(app.clone()));
    app.spawn(svc::maintenance::run(app.clone()));
    app.spawn(svc::retention::run(app.clone()));
    app.spawn(svc::providers::run(app.clone()));
    app.spawn(svc::automations::run_schedule(app.clone()));
    app.spawn(svc::plugins::supervise(app.clone()));
    Ok(app)
}

/// Waits for a database that is still starting, as is normal with Docker Compose.
async fn open_database(url: &str, connections: u32, stop: &CancellationToken) -> Result<Db> {
    let mut wait = Duration::from_secs(1);
    for attempt in 1.. {
        let error =
            match Db::open(url, PoolConfig { max_connections: connections, ..Default::default() }).await {
                Ok(db) => return Ok(db),
                Err(e) => e,
            };
        if attempt >= 12 || !matches!(error, monitorly_core::Error::Unavailable(_)) {
            return Err(error).context("the database could not be opened");
        }
        tracing::warn!(%error, "waiting for the database");
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = stop.cancelled() => anyhow::bail!("stopped while waiting for the database"),
        }
        wait = (wait * 2).min(Duration::from_secs(15));
    }
    unreachable!("the loop only ends by returning")
}

type Current = Arc<ArcSwap<Router>>;

async fn forward(State(current): State<Current>, req: Request) -> axum::response::Response {
    let router = Router::clone(&current.load());
    router.oneshot(req).await.into_response()
}

/// Runs until `stop` is cancelled. `ready` receives the bound address.
pub async fn serve(config: Config, stop: CancellationToken, ready: impl FnOnce(SocketAddr)) -> Result<()> {
    monitorly_security::install_crypto_provider();
    let vault = config.vault()?;
    let db = match &config.database_url {
        Some(url) => Some(open_database(url, config.database_connections, &stop).await?),
        None => None,
    };
    let listener = std::net::TcpListener::bind(config.bind)
        .with_context(|| format!("cannot listen on {}", config.bind))?;
    listener.set_nonblocking(true)?;
    let address = listener.local_addr()?;

    let current: Current = Arc::new(ArcSwap::from_pointee(Router::new()));
    let service = Router::new()
        .fallback(forward)
        .with_state(current.clone())
        .into_make_service_with_connect_info::<SocketAddr>();
    let handle = axum_server::Handle::new();
    let web = match &config.tls {
        Some((cert, key)) => {
            let tls = axum_server::tls_rustls::RustlsConfig::from_pem_file(cert, key)
                .await
                .context("TLS certificate")?;
            tokio::spawn(reload_certificates(tls.clone(), cert.clone(), key.clone(), stop.clone()));
            tokio::spawn(axum_server::from_tcp_rustls(listener, tls)?.handle(handle.clone()).serve(service))
        }
        None => tokio::spawn(axum_server::from_tcp(listener)?.handle(handle.clone()).serve(service)),
    };

    let configured = match db {
        Some(db) if setup::has_admin(&db).await? => Some(db),
        db => {
            let (router, mut finished) = setup::router(config.clone(), vault, db);
            current.store(Arc::new(router));
            ready(address);
            tokio::select! {
                db = finished.recv() => db,
                () = stop.cancelled() => None,
            }
        }
    };
    let app = match configured {
        Some(db) => {
            let app = start(config, db, &stop).await?;
            current.store(Arc::new(api::router(app.clone())));
            tracing::info!(%address, version = env!("CARGO_PKG_VERSION"), database = app.db.dialect().name(), "Monitorly is running");
            Some(app)
        }
        None => None,
    };
    tokio::select! {
        () = stop.cancelled() => {}
        r = web => r?.context("the web server stopped")?,
    }
    tracing::info!("stopping");
    handle.graceful_shutdown(Some(Duration::from_secs(10)));
    if let Some(app) = app {
        // Every check that has finished is stored before the process exits.
        app.tasks.close();
        if tokio::time::timeout(Duration::from_secs(20), app.tasks.wait()).await.is_err() {
            tracing::warn!("some background work did not finish in time");
        }
        app.db.close().await;
    }
    Ok(())
}

/// Picks up renewed certificates without a restart.
async fn reload_certificates(
    tls: axum_server::tls_rustls::RustlsConfig,
    cert: std::path::PathBuf,
    key: std::path::PathBuf,
    stop: CancellationToken,
) {
    let changed = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let mut last = changed(&cert);
    loop {
        tokio::select! {
            () = tokio::time::sleep(Duration::from_secs(60)) => {}
            () = stop.cancelled() => return,
        }
        let now = changed(&cert);
        if now != last {
            match tls.reload_from_pem_file(&cert, &key).await {
                Ok(()) => {
                    last = now;
                    tracing::info!("TLS certificate reloaded");
                }
                Err(error) => tracing::warn!(%error, "the new TLS certificate could not be loaded"),
            }
        }
    }
}
