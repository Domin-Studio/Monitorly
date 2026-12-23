//! Shared application state.

use std::{ops::Deref, sync::Arc, time::Instant};

use arc_swap::ArcSwap;
use monitorly_core::{
    Result,
    event::{Event, LiveMessage},
};
use monitorly_db::Db;
use monitorly_monitoring::Checker;
use monitorly_security::Vault;
use tokio::sync::{Notify, broadcast, mpsc};
use tokio_util::{sync::CancellationToken, task::TaskTracker};

use crate::{
    config::Config,
    ratelimit::RateLimiter,
    services::{agents::AgentHub, engine::Engine, pages::PageCache, plugins::Plugins, writer::Writer},
    settings::InstanceSettings,
};

/// HTTP-based clients whose network policy follows the instance settings.
pub struct Clients {
    pub notifier: monitorly_notifications::Notifier,
    /// For channels an administrator has allowed to reach private addresses.
    pub private_notifier: monitorly_notifications::Notifier,
    pub fetcher: monitorly_providers::Fetcher,
    pub plugin_http: monitorly_plugins::HttpClient,
}

impl Clients {
    fn new(s: &InstanceSettings) -> Result<Self> {
        Ok(Self {
            notifier: monitorly_notifications::Notifier::new(s.policy(false)),
            private_notifier: monitorly_notifications::Notifier::new(s.policy(true)),
            fetcher: monitorly_providers::Fetcher::new(s.policy(false)),
            plugin_http: monitorly_plugins::HttpClient::new(s.policy(false), 2 * 1024 * 1024)
                .map_err(monitorly_core::Error::Internal)?,
        })
    }
}

pub struct Inner {
    pub config: Config,
    pub db: Db,
    pub vault: Vault,
    settings: ArcSwap<InstanceSettings>,
    clients: ArcSwap<Clients>,
    pub limiter: RateLimiter,
    /// `(organisation, message)`; WebSocket handlers filter by organisation.
    pub live: broadcast::Sender<(String, LiveMessage)>,
    pub events: mpsc::Sender<Event>,
    pub checker: Checker,
    pub engine: Engine,
    pub writer: Writer,
    pub agents: AgentHub,
    pub plugins: Plugins,
    pub pages: PageCache,
    /// Wakes the delivery worker.
    pub outbox: Notify,
    /// Wakes the provider poller after subscriptions change.
    pub providers: Notify,
    /// Wakes the maintenance clock after a change.
    pub maintenance: Notify,
    pub started: Instant,
    pub shutdown: CancellationToken,
    /// Background work that must finish before the process exits.
    pub tasks: TaskTracker,
}

#[derive(Clone)]
pub struct App(Arc<Inner>);

impl Deref for App {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.0
    }
}

/// Receiving ends consumed by the background services.
pub struct Receivers {
    pub events: mpsc::Receiver<Event>,
    pub writes: mpsc::Receiver<crate::services::writer::Write>,
}

impl App {
    pub async fn new(
        config: Config,
        db: Db,
        shutdown: CancellationToken,
    ) -> anyhow::Result<(Self, Receivers)> {
        let vault = config.vault()?;
        let settings = InstanceSettings::load(&db, &vault).await?;
        let (events, events_rx) = mpsc::channel(10_000);
        let (writer, writes) = Writer::new();
        let inner = Inner {
            engine: Engine::new(config.max_concurrent_checks),
            config,
            db,
            vault,
            clients: ArcSwap::from_pointee(Clients::new(&settings)?),
            settings: ArcSwap::from_pointee(settings),
            limiter: RateLimiter::default(),
            live: broadcast::channel(2048).0,
            events,
            checker: Checker::new(),
            writer,
            agents: AgentHub::default(),
            plugins: Plugins::default(),
            pages: PageCache::default(),
            outbox: Notify::new(),
            providers: Notify::new(),
            maintenance: Notify::new(),
            started: Instant::now(),
            shutdown,
            tasks: TaskTracker::new(),
        };
        Ok((Self(Arc::new(inner)), Receivers { events: events_rx, writes }))
    }

    pub fn settings(&self) -> Arc<InstanceSettings> {
        self.settings.load_full()
    }

    pub fn clients(&self) -> Arc<Clients> {
        self.clients.load_full()
    }

    pub async fn update_settings(&self, new: InstanceSettings) -> Result<()> {
        new.validate()?;
        let clients = Clients::new(&new)?;
        new.save(&self.db, &self.vault).await?;
        self.clients.store(Arc::new(clients));
        self.settings.store(Arc::new(new));
        Ok(())
    }

    /// Absolute link into the dashboard.
    pub fn link(&self, path: &str) -> String {
        format!("{}{path}", self.settings().public_url.trim_end_matches('/'))
    }

    pub fn push(&self, org: &str, message: LiveMessage) {
        // An error only means that no dashboard is open.
        let _ = self.live.send((org.to_owned(), message));
    }

    pub fn changed(&self, org: &str, collection: &str, id: Option<&str>) {
        self.push(org, LiveMessage::Changed { collection: collection.into(), id: id.map(str::to_owned) });
    }

    /// Hands an event to the alerting pipeline. Waits when the pipeline is saturated.
    pub async fn emit(&self, event: Event) {
        if self.events.send(event).await.is_err() {
            tracing::warn!("event dropped during shutdown");
        }
    }

    pub fn spawn(&self, f: impl Future<Output = ()> + Send + 'static) {
        self.tasks.spawn(f);
    }
}
