//! The connection to the server: handshake, task execution, buffering and reconnection.

use std::{
    collections::{HashSet, VecDeque},
    future::Future,
    panic::AssertUnwindSafe,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use futures_util::{FutureExt, SinkExt, StreamExt};
use monitorly_core::{
    agent::{AgentMessage, HostMetrics, PROTOCOL_VERSION, ServerMessage},
    check::{CheckOutcome, CheckSpec, FailureKind},
    now_ms,
};
use rustls::pki_types::{CertificateDer, pem::PemObject};
use tokio::{
    net::TcpStream,
    sync::{Semaphore, watch},
    time::{Instant, MissedTickBehavior, interval, interval_at, timeout},
};
use tokio_tungstenite::{
    Connector, MaybeTlsStream, WebSocketStream, connect_async_tls_with_config,
    tungstenite::{
        Error as WsError, Message, Utf8Bytes, client::IntoClientRequest, http::HeaderValue,
        protocol::WebSocketConfig,
    },
};
use tracing::{debug, info, warn};
use url::Url;

use crate::{
    config::Config,
    outbox::Outbox,
    policy::{TaskPolicy, bound, redactor},
    state::State,
};

/// Fits the largest valid task: 20 steps with a 256 KiB body each.
const MAX_MESSAGE: usize = 6 * 1024 * 1024;
const MAX_ID: usize = 128;
const REMEMBERED_TASKS: usize = 4_096;
/// Messages written before incoming traffic is looked at again.
const BATCH: usize = 64;

/// Performs checks. A trait so that the connection logic can be tested without real targets.
pub trait Executor: Send + Sync + 'static {
    fn run(&self, spec: &CheckSpec, timeout: Duration) -> impl Future<Output = CheckOutcome> + Send;
    fn host_metrics(&self) -> HostMetrics;
}

#[derive(Debug, Clone)]
pub struct Timing {
    pub handshake: Duration,
    pub ping: Duration,
    /// Silence after which the connection counts as dead.
    pub dead: Duration,
    pub metrics: Duration,
    pub backoff: Duration,
    pub max_backoff: Duration,
    /// Wait after the server rejected the token: retrying quickly cannot help.
    pub rejected: Duration,
    /// A connection must last this long before the backoff starts over.
    pub stable: Duration,
    /// Time running checks get to finish on shutdown.
    pub drain: Duration,
    /// Extra time a check gets beyond its own timeout before it is abandoned.
    pub grace: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            handshake: Duration::from_secs(15),
            ping: Duration::from_secs(20),
            dead: Duration::from_secs(60),
            metrics: Duration::from_secs(30),
            backoff: Duration::from_secs(1),
            max_backoff: Duration::from_secs(60),
            rejected: Duration::from_secs(15 * 60),
            stable: Duration::from_secs(30),
            drain: Duration::from_secs(5),
            grace: Duration::from_secs(5),
        }
    }
}

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

enum End {
    Shutdown,
    Lost(String),
    /// The server does not want this agent.
    Rejected(String),
}

pub struct Agent<E> {
    exec: Arc<E>,
    timing: Timing,
    url: Url,
    auth: HeaderValue,
    tls: Arc<rustls::ClientConfig>,
    policy: TaskPolicy,
    metrics: bool,
    max_concurrent: usize,
    slots: Arc<Semaphore>,
    outbox: Outbox,
    state: Mutex<State>,
    state_dir: PathBuf,
}

/// Recently accepted task ids: the server may repeat a task after a reconnect.
#[derive(Default)]
struct Seen {
    set: HashSet<String>,
    order: VecDeque<String>,
}

impl Seen {
    fn insert(&mut self, id: &str) -> bool {
        if !self.set.insert(id.to_owned()) {
            return false;
        }
        self.order.push_back(id.to_owned());
        if self.order.len() > REMEMBERED_TASKS
            && let Some(old) = self.order.pop_front()
        {
            self.set.remove(&old);
        }
        true
    }
}

fn tls_config(cfg: &Config) -> Result<rustls::ClientConfig> {
    monitorly_security::install_crypto_provider();
    let ring = rustls::crypto::CryptoProvider::get_default().context("no TLS implementation")?.clone();
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    if let Some(f) = &cfg.ca_file {
        let certs: Vec<_> = CertificateDer::pem_file_iter(f)
            .and_then(Iterator::collect)
            .with_context(|| format!("could not read certificates from {}", f.display()))?;
        ensure!(!certs.is_empty(), "{} contains no certificates", f.display());
        for c in certs {
            roots.add(c).with_context(|| format!("{} contains an unusable certificate", f.display()))?;
        }
    }
    Ok(rustls::ClientConfig::builder_with_provider(ring)
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth())
}

impl<E: Executor> Agent<E> {
    pub fn new(cfg: &Config, exec: E, timing: Timing) -> Result<Arc<Self>> {
        let url = cfg.connect_url()?;
        let mut auth = HeaderValue::from_str(&format!("Bearer {}", cfg.token()))
            .context("the token contains characters that are not allowed")?;
        auth.set_sensitive(true);
        let now = now_ms();
        Ok(Arc::new(Self {
            exec: Arc::new(exec),
            timing,
            auth,
            tls: Arc::new(tls_config(cfg)?),
            policy: TaskPolicy::new(cfg),
            metrics: cfg.policy.system,
            max_concurrent: cfg.policy.max_concurrent,
            slots: Arc::new(Semaphore::new(cfg.policy.max_concurrent)),
            outbox: Outbox::default(),
            state: Mutex::new(State {
                pid: std::process::id(),
                version: env!("CARGO_PKG_VERSION").into(),
                server: url.origin().ascii_serialization(),
                since: now,
                started_at: now,
                ..State::default()
            }),
            state_dir: cfg.state_dir(),
            url,
        }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs until `shutdown` becomes true.
    pub async fn run(self: Arc<Self>, mut shutdown: watch::Receiver<bool>) {
        let reporter = tokio::spawn(self.clone().report());
        let mut seen = Seen::default();
        let mut failures = 0u32;
        loop {
            let started = Instant::now();
            let end = self.session(&mut seen, &mut shutdown).await;
            self.outbox.requeue();
            let delay = match end {
                End::Shutdown => break,
                End::Lost(why) => {
                    if started.elapsed() >= self.timing.stable {
                        failures = 0;
                    }
                    let d = jitter(backoff(self.timing.backoff, self.timing.max_backoff, failures));
                    failures = failures.saturating_add(1);
                    warn!(retry_in_ms = d.as_millis() as u64, "Not connected: {why}");
                    self.disconnected(why);
                    d
                }
                End::Rejected(why) => {
                    let d = jitter(self.timing.rejected);
                    tracing::error!(
                        retry_in_secs = d.as_secs(),
                        "The server rejected this agent: {why}. Create a new token in the dashboard and put it \
                         in agent.toml, then restart the agent."
                    );
                    self.disconnected(why);
                    d
                }
            };
            tokio::select! {
                () = tokio::time::sleep(delay) => {}
                () = stopped(&mut shutdown) => break,
            }
        }
        reporter.abort();
        let mut s = self.snapshot();
        (s.connected, s.stopped) = (false, true);
        if let Err(e) = s.write(&self.state_dir) {
            debug!("{e:#}");
        }
        info!("Agent stopped");
    }

    fn disconnected(&self, why: String) {
        {
            let mut s = self.state();
            if s.connected {
                (s.connected, s.since) = (false, now_ms());
            }
            s.last_error = Some(why);
        }
        self.save_state();
    }

    fn snapshot(&self) -> State {
        let mut s = self.state();
        s.running = self.max_concurrent - self.slots.available_permits();
        s.waiting = self.outbox.len();
        s.dropped = self.outbox.dropped();
        s.updated_at = now_ms();
        s.clone()
    }

    fn save_state(&self) {
        if let Err(e) = self.snapshot().write(&self.state_dir) {
            debug!("The status file was not updated: {e:#}");
        }
    }

    /// Collects metrics and refreshes the status file, whether or not the server is reachable.
    async fn report(self: Arc<Self>) {
        if let Err(e) = self.snapshot().write(&self.state_dir) {
            warn!("`status` and `healthcheck` will not work: {e:#}");
        }
        if self.metrics {
            // Rates need two samples; the first one is only a baseline.
            self.exec.host_metrics();
        }
        let first = self.timing.metrics.min(Duration::from_secs(5));
        let mut tick = interval_at(Instant::now() + first, self.timing.metrics);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if self.metrics {
                self.outbox.push(AgentMessage::Metrics(self.exec.host_metrics()));
            }
            self.save_state();
        }
    }

    async fn connect(&self) -> Result<Socket, End> {
        let mut req = self
            .url
            .as_str()
            .into_client_request()
            .map_err(|e| End::Lost(format!("invalid address: {e}")))?;
        req.headers_mut().insert("authorization", self.auth.clone());
        req.headers_mut().insert(
            "user-agent",
            HeaderValue::from_static(concat!("monitorly-agent/", env!("CARGO_PKG_VERSION"))),
        );
        let limits =
            WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE)).max_frame_size(Some(MAX_MESSAGE));
        let attempt =
            connect_async_tls_with_config(req, Some(limits), true, Some(Connector::Rustls(self.tls.clone())));
        match timeout(self.timing.handshake, attempt).await {
            Err(_) => Err(End::Lost("the server did not answer in time".into())),
            Ok(Ok((ws, _))) => Ok(ws),
            Ok(Err(WsError::Http(r))) => {
                let status = r.status();
                Err(match status.as_u16() {
                    401 | 403 => {
                        End::Rejected(format!("the token is not valid or was revoked (HTTP {status})"))
                    }
                    300..=399 => End::Lost(format!(
                        "the server redirects elsewhere (HTTP {status}); put its final address in `server`"
                    )),
                    404 => End::Lost("no Monitorly server at this address (HTTP 404)".into()),
                    _ => End::Lost(format!("the server answered with HTTP {status}")),
                })
            }
            Ok(Err(e)) => Err(End::Lost(e.to_string())),
        }
    }

    async fn session(self: &Arc<Self>, seen: &mut Seen, shutdown: &mut watch::Receiver<bool>) -> End {
        let ws = tokio::select! {
            r = self.connect() => match r { Ok(ws) => ws, Err(end) => return end },
            () = stopped(shutdown) => return End::Shutdown,
        };
        let mut ws = ws;
        let hello = AgentMessage::Hello {
            protocol: PROTOCOL_VERSION,
            version: env!("CARGO_PKG_VERSION").into(),
            hostname: gethostname::gethostname().to_string_lossy().into_owned(),
            os: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
            allowed_kinds: self.policy.allowed_kinds().to_vec(),
            scripts: self.policy.scripts(),
        };
        if let Err(e) = self.send(&mut ws, &hello).await {
            return End::Lost(e);
        }

        let opened = Instant::now();
        let mut heard = opened;
        let mut welcomed = false;
        let mut pings = 0u64;
        let mut keepalive = interval(self.timing.ping);
        keepalive.set_missed_tick_behavior(MissedTickBehavior::Delay);
        keepalive.tick().await;
        loop {
            tokio::select! {
                () = stopped(shutdown) => {
                    self.finish(&mut ws, pings + 1).await;
                    return End::Shutdown;
                }
                () = tokio::time::sleep_until(opened + self.timing.handshake), if !welcomed => {
                    return End::Lost("the server did not complete the handshake".into());
                }
                _ = keepalive.tick() => {
                    if heard.elapsed() >= self.timing.dead {
                        return End::Lost("the server stopped responding".into());
                    }
                    pings += 1;
                    let ping = Message::Ping(pings.to_be_bytes().to_vec().into());
                    if let Err(e) = self.write(&mut ws, ping).await {
                        return End::Lost(e);
                    }
                }
                () = self.outbox.changed(), if welcomed => {
                    if let Err(e) = self.flush(&mut ws, pings + 1, BATCH).await {
                        return End::Lost(e);
                    }
                }
                msg = ws.next() => {
                    heard = Instant::now();
                    let text = match msg {
                        Some(Ok(Message::Text(t))) => t,
                        Some(Ok(Message::Pong(p))) => {
                            if let Ok(n) = <[u8; 8]>::try_from(p.as_ref()) {
                                self.outbox.confirm(u64::from_be_bytes(n));
                            }
                            continue;
                        }
                        Some(Ok(Message::Close(f))) => {
                            let why = f.map(|f| f.reason.to_string()).filter(|r| !r.is_empty());
                            return End::Lost(why.unwrap_or_else(|| "the server closed the connection".into()));
                        }
                        Some(Ok(Message::Binary(_))) => {
                            warn!("Ignored an unexpected binary message");
                            continue;
                        }
                        Some(Ok(_)) => continue,
                        Some(Err(e)) => return End::Lost(e.to_string()),
                        None => return End::Lost("the server closed the connection".into()),
                    };
                    match serde_json::from_str::<ServerMessage>(&text) {
                        Ok(ServerMessage::Welcome { name, server_version, .. }) => {
                            info!(agent = %name, %server_version, "Connected to {}", self.url.origin().ascii_serialization());
                            {
                                let mut s = self.state();
                                (s.connected, s.since, s.agent_name) = (true, now_ms(), Some(name));
                            }
                            self.save_state();
                            welcomed = true;
                            self.outbox.wake();
                        }
                        Ok(ServerMessage::Goodbye { reason, retry: true }) => return End::Lost(reason),
                        Ok(ServerMessage::Goodbye { reason, retry: false }) => return End::Rejected(reason),
                        Ok(ServerMessage::Ping { nonce }) => {
                            if let Err(e) = self.send(&mut ws, &AgentMessage::Pong { nonce }).await {
                                return End::Lost(e);
                            }
                        }
                        Ok(ServerMessage::Run { .. }) if !welcomed => {
                            warn!("Ignored a task sent before the handshake was complete");
                        }
                        Ok(ServerMessage::Run { task_id, monitor_id, timeout_ms, spec }) => {
                            self.accept(seen, task_id, monitor_id, timeout_ms, spec);
                        }
                        Err(_) => self.not_understood(seen, &text, welcomed),
                    }
                }
            }
        }
    }

    /// A newer server may use messages or check kinds this version does not know. Tasks get an
    /// answer, so that the monitor shows the reason instead of a silent gap.
    fn not_understood(&self, seen: &mut Seen, text: &str, welcomed: bool) {
        let v: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
        if let (true, Some("run"), Some(task), Some(monitor)) =
            (welcomed, v["type"].as_str(), v["task_id"].as_str(), v["monitor_id"].as_str())
            && valid_ids(task, monitor)
        {
            if seen.insert(task) {
                warn!("Refused a task this version does not understand");
                self.refuse(
                    task.to_owned(),
                    monitor.to_owned(),
                    CheckOutcome::down(
                        FailureKind::Internal,
                        "The agent does not understand this check; update the agent",
                    ),
                );
            }
            return;
        }
        // The content may hold credentials, so only its size is logged.
        warn!(bytes = text.len(), "Ignored a message this version does not understand");
    }

    fn accept(
        self: &Arc<Self>,
        seen: &mut Seen,
        task_id: String,
        monitor_id: String,
        timeout_ms: u64,
        spec: CheckSpec,
    ) {
        if !valid_ids(&task_id, &monitor_id) {
            warn!("Ignored a task with an invalid identifier");
            return;
        }
        if !seen.insert(&task_id) {
            debug!(%task_id, "Ignored a repeated task");
            return;
        }
        let limit = match self.policy.admit(&spec, timeout_ms) {
            Ok(t) => t,
            Err(outcome) => {
                warn!(%monitor_id, kind = spec.kind(), "Refused a check: {}", outcome.message);
                return self.refuse(task_id, monitor_id, *outcome);
            }
        };
        let Ok(slot) = self.slots.clone().try_acquire_owned() else {
            let m = format!("The agent is already running {} checks, its limit", self.max_concurrent);
            warn!(%monitor_id, "{m}");
            return self.refuse(task_id, monitor_id, CheckOutcome::down(FailureKind::Internal, m));
        };
        let me = self.clone();
        tokio::spawn(async move {
            let started_at = now_ms();
            let work = AssertUnwindSafe(me.exec.run(&spec, limit)).catch_unwind();
            let outcome = match timeout(limit + me.timing.grace, work).await {
                Ok(Ok(o)) => bound(redactor(&spec).outcome(o)),
                Ok(Err(_)) => CheckOutcome::down(FailureKind::Internal, "The check crashed inside the agent"),
                Err(_) => CheckOutcome::down(FailureKind::Timeout, "The check did not finish in time"),
            };
            debug!(%monitor_id, kind = spec.kind(), status = ?outcome.status, "Check finished");
            me.state().completed += 1;
            me.outbox.push(AgentMessage::Result { task_id, monitor_id, started_at, outcome });
            // Released last: a free slot means that the result is in the outbox.
            drop(slot);
        });
    }

    fn refuse(&self, task_id: String, monitor_id: String, outcome: CheckOutcome) {
        self.state().refused += 1;
        self.outbox.push(AgentMessage::Result { task_id, monitor_id, started_at: now_ms(), outcome });
    }

    /// Lets running checks finish, delivers what is waiting and closes the connection.
    async fn finish(&self, ws: &mut Socket, proof: u64) {
        let all = u32::try_from(self.max_concurrent).unwrap_or(u32::MAX);
        if timeout(self.timing.drain, self.slots.acquire_many(all)).await.is_err() {
            warn!("Some checks were still running and are abandoned");
        }
        let flushed = timeout(self.timing.drain, async {
            self.flush(ws, proof, usize::MAX).await?;
            ws.close(None).await.map_err(|e| e.to_string())
        });
        if !matches!(flushed.await, Ok(Ok(()))) {
            warn!("Some results could not be delivered before stopping");
        }
    }

    async fn flush(&self, ws: &mut Socket, proof: u64, max: usize) -> Result<(), String> {
        for _ in 0..max {
            let Some(m) = self.outbox.next(proof) else { return Ok(()) };
            self.send(ws, &m).await?;
        }
        self.outbox.wake();
        Ok(())
    }

    async fn send(&self, ws: &mut Socket, m: &AgentMessage) -> Result<(), String> {
        let text = serde_json::to_string(m).map_err(|e| e.to_string())?;
        self.write(ws, Message::Text(Utf8Bytes::from(text))).await
    }

    async fn write(&self, ws: &mut Socket, m: Message) -> Result<(), String> {
        match timeout(self.timing.dead, ws.send(m)).await {
            Ok(r) => r.map_err(|e| e.to_string()),
            Err(_) => Err("the server stopped accepting data".into()),
        }
    }
}

fn valid_ids(task: &str, monitor: &str) -> bool {
    [task, monitor]
        .iter()
        .all(|s| !s.is_empty() && s.len() <= MAX_ID && s.bytes().all(|b| b.is_ascii_graphic()))
}

/// Resolves on shutdown, including when the sender is gone.
async fn stopped(rx: &mut watch::Receiver<bool>) {
    let _ = rx.wait_for(|s| *s).await;
}

fn backoff(base: Duration, max: Duration, failures: u32) -> Duration {
    base.saturating_mul(1u32.checked_shl(failures).unwrap_or(u32::MAX).max(1)).min(max)
}

/// Between half and all of `d`, so that agents do not return in lockstep after a server restart.
fn jitter(d: Duration) -> Duration {
    let r = f64::from(u32::from_ne_bytes(monitorly_security::random_bytes())) / f64::from(u32::MAX);
    d.mul_f64(0.5 + r / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_to_its_limit_with_jitter() {
        let (b, m) = (Duration::from_secs(1), Duration::from_secs(60));
        assert_eq!([0, 1, 5, 6, 31, 32, 99].map(|n| backoff(b, m, n).as_secs()), [1, 2, 32, 60, 60, 60, 60]);
        for _ in 0..100 {
            let j = jitter(m);
            assert!(j >= m / 2 && j <= m);
        }
    }

    #[test]
    fn repeated_tasks_are_recognised_within_a_bounded_window() {
        let mut s = Seen::default();
        assert!(s.insert("a") && !s.insert("a"));
        (0..REMEMBERED_TASKS).for_each(|n| assert!(s.insert(&n.to_string())));
        assert_eq!(s.set.len(), REMEMBERED_TASKS);
        assert!(s.insert("a"));
    }

    #[test]
    fn identifiers_are_checked() {
        assert!(valid_ids("tsk_1", "mon_1"));
        assert!(!valid_ids("", "mon_1") && !valid_ids("a\nb", "m") && !valid_ids(&"x".repeat(200), "m"));
    }
}
