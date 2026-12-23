//! Scheduler and monitor state.
//!
//! One priority queue holds the next due time of every monitor. Due monitors fan out to their
//! locations; results come back through [`process`], the only place where a monitor changes status.
//! A per-monitor lock makes that serial, so a transition is observed exactly once.

use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicI64, AtomicUsize, Ordering},
    },
    time::Duration,
};

use monitorly_core::{
    Error, Millis, Result,
    check::{CheckOutcome, CheckSpec, FailureKind},
    event::{Event, EventKind, EventMonitor, LiveMessage},
    model::{Monitor, MonitorStatus},
    now_ms,
};
use monitorly_db::params;
use monitorly_engine::{
    heartbeat::{self, Activity},
    state::{Location, MonitorState, grade},
    time,
};
use monitorly_monitoring::{CheckContext, LocalAccess};
use tokio::sync::{Mutex as AsyncMutex, Notify, Semaphore};

use super::{
    agents::Dispatch,
    secrets,
    writer::{LocationWrite, Write},
};
use crate::{repo, state::App};

pub const SERVER: &str = "server";

pub struct Entry {
    pub monitor: Monitor,
    state: MonitorState,
    /// Status shown to users: maintenance hides the measured one.
    effective: MonitorStatus,
    since: Millis,
    maintenance: bool,
    /// The problem users were alerted about, until its recovery is announced.
    alerted: Option<EventKind>,
    /// The outage is attributed to a dependency, so no alert was sent.
    suppressed: bool,
    period_open: bool,
    running: HashSet<String>,
    /// Queue items of an older generation are stale.
    generation: u64,
    heartbeat: Activity,
}

type Shared = Arc<AsyncMutex<Entry>>;

/// What readers see. Kept apart from [`Entry`], whose lock can be held while a dependency is checked,
/// and ahead of the database, which receives results in batches.
#[derive(Clone)]
struct Live {
    status: MonitorStatus,
    since: Millis,
    last: Option<(Millis, CheckOutcome)>,
}

pub struct Engine {
    entries: RwLock<HashMap<String, Shared>>,
    live: RwLock<HashMap<String, Live>>,
    queue: Mutex<BinaryHeap<Reverse<(Millis, u64, String)>>>,
    wake: Notify,
    permits: Arc<Semaphore>,
    pub running: AtomicUsize,
    pub waiting: AtomicUsize,
    /// Checks skipped because this machine ran out of ports or files.
    pub starved: AtomicUsize,
    /// How late the most recent check started.
    pub lag_ms: AtomicI64,
}

fn read<T>(l: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    l.read().unwrap_or_else(|e| e.into_inner())
}

impl Engine {
    pub fn new(concurrency: usize) -> Self {
        Self {
            entries: RwLock::default(),
            live: RwLock::default(),
            queue: Mutex::default(),
            wake: Notify::new(),
            permits: Arc::new(Semaphore::new(concurrency)),
            running: 0.into(),
            waiting: 0.into(),
            starved: 0.into(),
            lag_ms: 0.into(),
        }
    }

    fn get(&self, id: &str) -> Option<Shared> {
        read(&self.entries).get(id).cloned()
    }

    pub fn len(&self) -> usize {
        read(&self.entries).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn all(&self) -> Vec<Shared> {
        read(&self.entries).values().cloned().collect()
    }

    fn enqueue(&self, due: Millis, generation: u64, id: &str) {
        self.queue.lock().unwrap_or_else(|e| e.into_inner()).push(Reverse((due, generation, id.to_owned())));
        self.wake.notify_one();
    }

    /// Current status without waiting for the database writer.
    pub fn status(&self, id: &str) -> Option<(MonitorStatus, Millis)> {
        read(&self.live).get(id).map(|l| (l.status, l.since))
    }

    /// Brings a monitor read from the database up to date.
    pub fn refresh(&self, m: &mut Monitor) {
        let live = read(&self.live);
        let Some(l) = live.get(&m.id) else { return };
        (m.status, m.status_since) = (l.status, l.since);
        if let Some((at, o)) = &l.last
            && m.last_check_at.is_none_or(|t| t <= *at)
        {
            m.last_check_at = Some(*at);
            m.last_latency_ms = o.latency_ms;
            m.last_message = o.message.clone();
            m.last_details = serde_json::to_value(&o.details).unwrap_or_default();
        }
    }

    fn show(&self, e: &Entry, last: Option<(Millis, CheckOutcome)>) {
        let mut live = self.live.write().unwrap_or_else(|p| p.into_inner());
        let l = live.entry(e.monitor.id.clone()).or_insert(Live {
            status: e.effective,
            since: e.since,
            last: None,
        });
        (l.status, l.since) = (e.effective, e.since);
        l.last = last.or_else(|| l.last.take());
    }
}

/// Loads every monitor at startup. `last_alive` is when the previous process was last running.
pub async fn load(app: &App, last_alive: Option<Millis>) -> Result<()> {
    let now = now_ms();
    let monitors = app.db.all("SELECT * FROM monitors", vec![], repo::monitor_row).await?;
    let states = app
        .db
        .all("SELECT * FROM location_states", vec![], |r| {
            Ok((
                r.text("monitor_id")?,
                r.text("location")?,
                Location {
                    status: MonitorStatus::parse(&r.text("status")?).unwrap_or(MonitorStatus::Pending),
                    failures: r.int("failures")? as u32,
                    successes: r.int("successes")? as u32,
                    last_check_at: r.opt_int("last_check_at")?,
                    last_latency_ms: r.opt_float("last_latency_ms")?,
                    last_message: r.text("last_message")?,
                    last_failure: None,
                },
            ))
        })
        .await?;
    let mut by_monitor: HashMap<String, Vec<(String, Location)>> = HashMap::new();
    for (m, l, s) in states {
        by_monitor.entry(m).or_default().push((l, s));
    }
    // Time while Monitorly itself was stopped is unknown, neither up nor down.
    let gap = last_alive.is_some_and(|t| now - t > 120_000);
    if let (true, Some(t)) = (gap, last_alive) {
        app.db
            .exec(
                "UPDATE status_periods SET ended_at = CASE WHEN started_at > ? THEN started_at ELSE ? END \
                 WHERE ended_at IS NULL",
                params![t, t],
            )
            .await?;
        tracing::info!(
            seconds = (now - t) / 1000,
            "monitoring was interrupted; the gap is recorded as unknown"
        );
    }
    let open: HashSet<String> = app
        .db
        .all("SELECT monitor_id FROM status_periods WHERE ended_at IS NULL", vec![], |r| r.text("monitor_id"))
        .await?
        .into_iter()
        .collect();
    let count = monitors.len();
    for m in monitors {
        let mut e = entry(m);
        e.state.locations = by_monitor.remove(&e.monitor.id).unwrap_or_default().into_iter().collect();
        e.state.locations.retain(|l, _| e.monitor.settings.locations.contains(l));
        e.period_open = open.contains(&e.monitor.id);
        if e.monitor.status == MonitorStatus::Down {
            e.alerted = Some(EventKind::MonitorDown);
        } else if e.monitor.status == MonitorStatus::Degraded {
            e.alerted = Some(EventKind::MonitorDegraded);
        }
        if matches!(e.monitor.spec, CheckSpec::Heartbeat(_)) {
            e.heartbeat = activity(app, &e.monitor).await?;
            if gap {
                // Heartbeats sent while the server was down were lost through no fault of the job.
                e.heartbeat.since = now;
            }
        }
        insert(app, e, false);
    }
    tracing::info!(monitors = count, "scheduler ready");
    Ok(())
}

fn entry(monitor: Monitor) -> Entry {
    let measured = match monitor.status {
        MonitorStatus::Up | MonitorStatus::Down | MonitorStatus::Degraded => Some(monitor.status),
        _ => None,
    };
    Entry {
        effective: monitor.status,
        since: monitor.status_since,
        state: MonitorState { status: measured, ..Default::default() },
        maintenance: monitor.status == MonitorStatus::Maintenance,
        alerted: None,
        suppressed: false,
        period_open: false,
        running: HashSet::new(),
        generation: 0,
        heartbeat: Activity { since: monitor.updated_at, ..Default::default() },
        monitor,
    }
}

async fn activity(app: &App, m: &Monitor) -> Result<Activity> {
    let last = app
        .db
        .all(
            "SELECT phase, at FROM heartbeats WHERE monitor_id = ? ORDER BY at DESC, id DESC LIMIT 20",
            params![&m.id],
            |r| Ok((r.text("phase")?, r.int("at")?)),
        )
        .await?;
    Ok(Activity {
        since: m.created_at,
        last_finish: last.iter().find(|(p, _)| p != "start").map(|(_, at)| *at),
        running_since: last.first().filter(|(p, _)| p == "start").map(|(_, at)| *at),
    })
}

fn insert(app: &App, e: Entry, immediately: bool) {
    let id = e.monitor.id.clone();
    let due = first_due(&e, immediately);
    let generation = e.generation;
    app.engine.show(&e, None);
    app.engine
        .entries
        .write()
        .unwrap_or_else(|p| p.into_inner())
        .insert(id.clone(), Arc::new(AsyncMutex::new(e)));
    if let Some(due) = due {
        app.engine.enqueue(due, generation, &id);
    }
}

fn first_due(e: &Entry, immediately: bool) -> Option<Millis> {
    if !e.monitor.enabled {
        return None;
    }
    if let CheckSpec::Heartbeat(spec) = &e.monitor.spec {
        return heartbeat_due(spec, &e.heartbeat);
    }
    let now = now_ms();
    if immediately {
        return Some(now);
    }
    // Spreads checks evenly over the interval instead of starting all of them at once.
    let mut h = DefaultHasher::new();
    e.monitor.id.hash(&mut h);
    let interval = Millis::from(e.monitor.settings.interval_secs) * 1000;
    Some(now + (h.finish() % interval.clamp(1, 60_000) as u64) as Millis)
}

/// A job that has never reported stays pending: it may not have been set up yet.
fn heartbeat_due(spec: &monitorly_core::check::HeartbeatSpec, a: &Activity) -> Option<Millis> {
    (a.last_finish.is_some() || a.running_since.is_some()).then(|| heartbeat::expectation(spec, a).deadline)
}

/// Registers a new or changed monitor and checks it right away.
pub async fn upsert(app: &App, monitor: Monitor) {
    let existing = app.engine.get(&monitor.id);
    let Some(shared) = existing else {
        insert(app, entry(monitor), true);
        return;
    };
    let mut e = shared.lock().await;
    let kind_changed = e.monitor.spec != monitor.spec;
    let was_enabled = e.monitor.enabled;
    e.monitor = monitor;
    e.generation += 1;
    let locations = e.monitor.settings.locations.clone();
    e.state.locations.retain(|l, _| locations.contains(l));
    if kind_changed {
        // Counters from the previous target say nothing about the new one.
        for l in e.state.locations.values_mut() {
            l.failures = 0;
            l.successes = 0;
        }
    }
    if !was_enabled && e.monitor.enabled {
        e.heartbeat.since = now_ms();
        e.state = MonitorState::default();
    }
    settle(app, &mut e, now_ms(), "", None).await;
    if let Some(due) = first_due(&e, true) {
        app.engine.enqueue(due, e.generation, &e.monitor.id);
    }
}

pub fn remove(app: &App, id: &str) {
    app.engine.entries.write().unwrap_or_else(|p| p.into_inner()).remove(id);
    app.engine.live.write().unwrap_or_else(|p| p.into_inner()).remove(id);
}

/// Applies the set of monitors that are under maintenance right now.
pub async fn set_maintenance(app: &App, active: &HashSet<String>) {
    for shared in app.engine.all() {
        let mut e = shared.lock().await;
        let on = active.contains(&e.monitor.id);
        if e.maintenance != on {
            e.maintenance = on;
            settle(app, &mut e, now_ms(), if on { "Scheduled maintenance" } else { "" }, None).await;
        }
    }
}

/// Re-evaluates monitors that use a location which came online or went offline.
pub async fn location_changed(app: &App, location: &str) {
    for shared in app.engine.all() {
        let mut e = shared.lock().await;
        if !e.monitor.settings.locations.iter().any(|l| l == location) || !e.monitor.enabled {
            continue;
        }
        let active = active_locations(app, &e.monitor);
        let settings = e.monitor.settings.clone();
        let t = e.state.evaluate(&settings, &active);
        let (reason, failure) = t.map_or((String::new(), None), |t| (t.reason, t.failure));
        settle(app, &mut e, now_ms(), &reason, failure).await;
        if active.iter().any(|l| l == location) {
            app.engine.enqueue(now_ms(), e.generation, &e.monitor.id);
        }
    }
}

fn active_locations(app: &App, m: &Monitor) -> Vec<String> {
    m.settings
        .locations
        .iter()
        .filter(|l| if *l == SERVER { !m.spec.agent_only() } else { app.agents.is_online(l) })
        .cloned()
        .collect()
}

pub async fn run_scheduler(app: App) {
    loop {
        let now = now_ms();
        let next = {
            let mut q = app.engine.queue.lock().unwrap_or_else(|e| e.into_inner());
            match q.peek() {
                Some(Reverse((due, _, _))) if *due <= now => q.pop().map(|Reverse(item)| Ok(item)),
                Some(Reverse((due, _, _))) => Some(Err(*due - now)),
                None => None,
            }
        };
        match next {
            Some(Ok((due, generation, id))) => {
                app.engine.lag_ms.store(now - due, Ordering::Relaxed);
                fire(&app, due, generation, &id).await;
            }
            wait => {
                let wait = wait.and_then(Result::err).unwrap_or(60_000).clamp(1, 60_000);
                tokio::select! {
                    () = tokio::time::sleep(Duration::from_millis(wait as u64)) => {}
                    () = app.engine.wake.notified() => {}
                    () = app.shutdown.cancelled() => return,
                }
            }
        }
        if app.shutdown.is_cancelled() {
            return;
        }
    }
}

async fn fire(app: &App, due: Millis, generation: u64, id: &str) {
    let Some(shared) = app.engine.get(id) else { return };
    // A busy entry must not stall the whole scheduler.
    let Ok(e) = shared.try_lock() else {
        app.engine.enqueue(now_ms() + 100, generation, id);
        return;
    };
    if e.generation != generation || !e.monitor.enabled {
        return;
    }
    let now = now_ms();
    let interval = Millis::from(e.monitor.settings.interval_secs.max(5)) * 1000;
    if let CheckSpec::Heartbeat(spec) = &e.monitor.spec {
        let Some(deadline) = heartbeat_due(spec, &e.heartbeat) else { return };
        if deadline > now {
            app.engine.enqueue(deadline, generation, id);
            return;
        }
        let x = heartbeat::expectation(spec, &e.heartbeat);
        let message = if x.overrun {
            "The job started but did not finish in time".to_owned()
        } else {
            format!(
                "No heartbeat for {}",
                human_duration(now - e.heartbeat.last_finish.unwrap_or(e.heartbeat.since))
            )
        };
        app.engine.enqueue(now + interval.max(60_000), generation, id);
        let (app, id) = (app.clone(), id.to_owned());
        drop(e);
        app.clone().spawn(async move {
            process(&app, &id, SERVER, CheckOutcome::down(FailureKind::Missed, message), now).await;
        });
        return;
    }
    // Fixed rate; after an overload the missed runs are skipped rather than replayed in a burst.
    let next = if due + interval > now { due + interval } else { now + interval };
    app.engine.enqueue(next, generation, id);
    let s = &e.monitor.settings;
    if !s.schedule.is_empty() && !time::in_windows(&s.schedule, &s.schedule_timezone, now) {
        return;
    }
    let locations = active_locations(app, &e.monitor);
    drop(e);
    for location in locations {
        let (app, id) = (app.clone(), id.to_owned());
        app.clone().spawn(async move { execute(&app, &id, &location).await });
    }
}

/// Runs one check at one location, including immediate retries, and processes the outcome.
async fn execute(app: &App, id: &str, location: &str) {
    let Some(shared) = app.engine.get(id) else { return };
    let monitor = {
        let mut e = shared.lock().await;
        // The previous run is still going: a slow target must not pile up connections.
        if !e.running.insert(location.to_owned()) {
            return;
        }
        e.monitor.clone()
    };
    let started = now_ms();
    let outcome = run_with_retries(app, &monitor, location).await;
    shared.lock().await.running.remove(location);
    if let Some(o) = outcome {
        process(app, id, location, o, started).await;
    }
}

async fn run_with_retries(app: &App, m: &Monitor, location: &str) -> Option<CheckOutcome> {
    let mut attempt = 0;
    loop {
        let o = run_once(app, m, location).await?;
        let retryable = o.status == monitorly_core::check::CheckStatus::Down
            && !matches!(o.failure, Some(FailureKind::Blocked | FailureKind::Expiry));
        if !retryable || attempt >= m.settings.retries || app.shutdown.is_cancelled() {
            return Some(if attempt > 0 { o.with("attempts", attempt + 1) } else { o });
        }
        attempt += 1;
        tokio::select! {
            () = tokio::time::sleep(Duration::from_secs(m.settings.retry_interval_secs.into())) => {}
            () = app.shutdown.cancelled() => return None,
        }
    }
}

/// `None` when the location could not give an answer, which is not evidence about the target.
async fn run_once(app: &App, m: &Monitor, location: &str) -> Option<CheckOutcome> {
    let timeout = Duration::from_millis(m.settings.timeout_ms);
    let (spec, redactor) = match secrets::resolve_spec(app, &m.org_id, &m.spec).await {
        Ok(v) => v,
        Err(Error::Validation { message, .. }) => {
            return Some(CheckOutcome::down(FailureKind::Internal, message));
        }
        Err(e) => {
            tracing::warn!(monitor = %m.id, error = %e, "check skipped: credentials unavailable");
            return None;
        }
    };
    let outcome = if location == SERVER {
        app.engine.waiting.fetch_add(1, Ordering::Relaxed);
        let permit = app.engine.permits.clone().acquire_owned().await;
        app.engine.waiting.fetch_sub(1, Ordering::Relaxed);
        let _permit = permit.ok()?;
        app.engine.running.fetch_add(1, Ordering::Relaxed);
        let o = run_local(app, &spec, timeout, m.settings.allow_private).await;
        app.engine.running.fetch_sub(1, Ordering::Relaxed);
        o
    } else {
        match app.agents.run(location, &m.id, &spec, timeout).await {
            Dispatch::Done(o) => o,
            Dispatch::Unavailable => return None,
        }
    };
    if outcome.details.contains_key(monitorly_monitoring::LOCAL_LIMIT) {
        // Reporting this as an outage would blame healthy targets for an overloaded checker.
        static LOGGED: AtomicI64 = AtomicI64::new(0);
        app.engine.starved.fetch_add(1, Ordering::Relaxed);
        let now = now_ms();
        let last = LOGGED.load(Ordering::Relaxed);
        if now - last > 60_000
            && LOGGED.compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed).is_ok()
        {
            tracing::error!(%location, message = %outcome.message, "checks are skipped: this machine is out of network ports or files; use longer intervals or agents");
        }
        return None;
    }
    Some(redactor.outcome(outcome))
}

/// Executes a resolved spec on the main server.
pub async fn run_local(app: &App, spec: &CheckSpec, timeout: Duration, allow_private: bool) -> CheckOutcome {
    if let CheckSpec::Plugin(p) = spec {
        return app.plugins.check(p, timeout).await;
    }
    let ctx =
        CheckContext { policy: app.settings().policy(allow_private), timeout, local: LocalAccess::default() };
    app.checker.run(spec, &ctx).await
}

/// Runs a monitor now, outside its schedule. Does nothing for passive monitors.
pub async fn check_now(app: &App, id: &str) {
    let Some(shared) = app.engine.get(id) else { return };
    let locations = {
        let e = shared.lock().await;
        if !e.monitor.enabled || matches!(e.monitor.spec, CheckSpec::Heartbeat(_)) {
            return;
        }
        active_locations(app, &e.monitor)
    };
    futures_util::future::join_all(locations.iter().map(|l| execute(app, id, l))).await;
}

/// Applies an outcome to the monitor. The only writer of monitor status.
pub async fn process(app: &App, id: &str, location: &str, outcome: CheckOutcome, at: Millis) {
    let Some(shared) = app.engine.get(id) else { return };
    let mut e = shared.lock().await;
    if !e.monitor.enabled || !e.monitor.settings.locations.iter().any(|l| l == location) {
        return;
    }
    let settings = e.monitor.settings.clone();
    let outcome = grade(outcome, &settings);
    let mut active = active_locations(app, &e.monitor);
    if !active.iter().any(|l| l == location) {
        active.push(location.to_owned());
    }
    let transition = e.state.apply(&settings, location, &active, &outcome, at);
    let l = &e.state.locations[location];
    app.writer.result(Write::Result {
        monitor_id: id.to_owned(),
        location: location.to_owned(),
        at,
        outcome: outcome.clone(),
        state: Some(LocationWrite { status: l.status, failures: l.failures, successes: l.successes }),
    });
    e.monitor.last_details = serde_json::to_value(&outcome.details).unwrap_or_default();
    app.engine.show(&e, Some((at, outcome.clone())));
    let (reason, failure) =
        transition.map_or((outcome.message.clone(), outcome.failure), |t| (t.reason, t.failure));
    settle(app, &mut e, at, &reason, failure).await;
    app.push(
        &e.monitor.org_id,
        LiveMessage::MonitorResult {
            monitor_id: id.to_owned(),
            location: location.to_owned(),
            at,
            status: e.effective.as_str().into(),
            check: outcome.status,
            latency_ms: outcome.latency_ms,
            message: outcome.message,
        },
    );
}

/// Brings the visible status in line with the measured one and announces the change.
async fn settle(app: &App, e: &mut Entry, at: Millis, reason: &str, failure: Option<FailureKind>) {
    let next = if !e.monitor.enabled {
        MonitorStatus::Paused
    } else if e.maintenance {
        MonitorStatus::Maintenance
    } else {
        e.state.status()
    };
    let previous = e.effective;
    let changed = next != previous;
    if changed || !e.period_open {
        // Never before the current period began, even when a slow check started earlier.
        let start = if changed { at.max(e.since) } else { now_ms().max(e.since) };
        app.writer
            .transition(Write::Transition {
                monitor_id: e.monitor.id.clone(),
                to: next,
                at: start,
                reason: reason.to_owned(),
                failure,
            })
            .await;
        e.period_open = true;
        if changed {
            let lasted = start - e.since;
            e.effective = next;
            e.since = start;
            app.engine.show(e, None);
            tracing::info!(monitor = %e.monitor.id, from = previous.as_str(), to = next.as_str(), reason, "status changed");
            announce(app, e, next, reason, failure, lasted).await;
        }
    } else if next == MonitorStatus::Down && e.suppressed && down_dependency(app, e).await.is_none() {
        // The dependency recovered but this monitor did not: the problem is its own after all.
        e.suppressed = false;
        announce_problem(app, e, EventKind::MonitorDown, reason, failure).await;
    }
}

async fn announce(
    app: &App,
    e: &mut Entry,
    next: MonitorStatus,
    reason: &str,
    failure: Option<FailureKind>,
    lasted: Millis,
) {
    match next {
        MonitorStatus::Down => {
            if !e.monitor.settings.depends_on.is_empty() {
                // The dependency may be failing too without having been checked yet.
                refresh_dependencies(app, e).await;
                if let Some(parent) = down_dependency(app, e).await {
                    e.suppressed = true;
                    tracing::info!(monitor = %e.monitor.id, parent, "alert suppressed by dependency");
                    return;
                }
            }
            let kind = match failure {
                Some(FailureKind::Missed) => EventKind::HeartbeatMissed,
                Some(FailureKind::JobFailed) => EventKind::HeartbeatFailed,
                _ => EventKind::MonitorDown,
            };
            announce_problem(app, e, kind, reason, failure).await;
        }
        MonitorStatus::Degraded => {
            if e.alerted.is_some_and(|k| k != EventKind::MonitorDegraded) {
                announce_recovery(app, e, lasted).await;
            }
            let kind = match (failure, &e.monitor.spec) {
                (Some(FailureKind::Expiry), CheckSpec::Domain(_)) => EventKind::DomainExpiring,
                (Some(FailureKind::Expiry), _) => EventKind::CertificateExpiring,
                _ => EventKind::MonitorDegraded,
            };
            announce_problem(app, e, kind, reason, failure).await;
        }
        MonitorStatus::Up => {
            e.suppressed = false;
            if e.alerted.is_some() {
                announce_recovery(app, e, lasted).await;
            }
        }
        MonitorStatus::Paused => {
            // Nobody is watching any more, so an open problem cannot recover by itself.
            e.suppressed = false;
            if e.alerted.is_some() {
                announce_recovery(app, e, lasted).await;
            }
        }
        MonitorStatus::Pending | MonitorStatus::Maintenance => {}
    }
    app.changed(&e.monitor.org_id, "monitors", Some(&e.monitor.id));
}

pub fn event_monitor(m: &Monitor) -> EventMonitor {
    EventMonitor {
        id: m.id.clone(),
        name: m.name.clone(),
        kind: m.spec.kind().into(),
        target: m.spec.target(),
        group_id: m.group_id.clone(),
        tags: m.tags.clone(),
    }
}

pub fn subject(monitor_id: &str) -> String {
    format!("monitor:{monitor_id}")
}

async fn announce_problem(
    app: &App,
    e: &mut Entry,
    kind: EventKind,
    reason: &str,
    failure: Option<FailureKind>,
) {
    let name = &e.monitor.name;
    let title = match kind {
        EventKind::HeartbeatMissed => format!("{name} missed its heartbeat"),
        EventKind::HeartbeatFailed => format!("{name} reported a failure"),
        EventKind::CertificateExpiring => format!("The certificate of {name} expires soon"),
        EventKind::DomainExpiring => format!("The domain {} expires soon", e.monitor.spec.target()),
        EventKind::MonitorDegraded => format!("{name} is degraded"),
        _ => format!("{name} is down"),
    };
    e.alerted = Some(kind);
    let mut ev = Event::new(kind, &e.monitor.org_id, &subject(&e.monitor.id), title);
    ev.at = e.since;
    ev.message = reason.to_owned();
    ev.monitor = Some(event_monitor(&e.monitor));
    ev.url = Some(app.link(&format!("/monitors/{}", e.monitor.id)));
    let locations: Vec<_> = e
        .state
        .locations
        .iter()
        .map(|(l, s)| serde_json::json!({ "location": app.agents.name(l), "status": s.status, "message": s.last_message }))
        .collect();
    ev.data =
        serde_json::json!({ "failure": failure, "details": e.monitor.last_details, "locations": locations });
    app.emit(ev).await;
}

async fn announce_recovery(app: &App, e: &mut Entry, lasted: Millis) {
    let problem = e.alerted.take();
    let mut ev = Event::new(
        EventKind::MonitorUp,
        &e.monitor.org_id,
        &subject(&e.monitor.id),
        if e.monitor.enabled {
            format!("{} has recovered", e.monitor.name)
        } else {
            format!("{} was paused", e.monitor.name)
        },
    );
    ev.at = e.since;
    ev.message = format!("The problem lasted {}.", human_duration(lasted));
    ev.monitor = Some(event_monitor(&e.monitor));
    ev.url = Some(app.link(&format!("/monitors/{}", e.monitor.id)));
    ev.data = serde_json::json!({ "downtime_ms": lasted, "problem": problem });
    app.emit(ev).await;
}

async fn down_dependency(app: &App, e: &Entry) -> Option<String> {
    for id in &e.monitor.settings.depends_on {
        // Skipping a locked entry avoids deadlocks between monitors that depend on each other.
        if let Some(shared) = app.engine.get(id)
            && let Ok(parent) = shared.try_lock()
            && parent.effective == MonitorStatus::Down
        {
            return Some(id.clone());
        }
    }
    None
}

async fn refresh_dependencies(app: &App, e: &Entry) {
    let checks =
        e.monitor.settings.depends_on.iter().filter(|id| **id != e.monitor.id).map(|id| async move {
            let _ = tokio::time::timeout(Duration::from_secs(20), check_dependency(app, id)).await;
        });
    futures_util::future::join_all(checks).await;
}

/// Like [`check_now`], but never waits for a parent that is itself being settled.
///
/// Boxed as `Send` because checking a parent leads back here, and the compiler cannot infer
/// `Send` for a future that contains itself.
fn check_dependency<'a>(app: &'a App, id: &'a str) -> futures_util::future::BoxFuture<'a, ()> {
    Box::pin(async move {
        let Some(shared) = app.engine.get(id) else { return };
        {
            let Ok(guard) = shared.try_lock() else { return };
            if !guard.monitor.enabled
                || guard.effective == MonitorStatus::Down
                || !guard.monitor.settings.depends_on.is_empty()
            {
                return;
            }
        }
        let (app, id) = (app.clone(), id.to_owned());
        let _ = tokio::spawn(async move { check_now(&app, &id).await }).await;
    })
}

pub struct Beat {
    pub status: MonitorStatus,
    pub next_expected_at: Option<Millis>,
}

/// Applies an incoming heartbeat that the API has already authenticated and stored.
/// Run time of a job that is finishing now: as reported, or measured since its start report.
pub async fn run_time(app: &App, id: &str, at: Millis) -> Option<i64> {
    let started = app.engine.get(id)?.lock().await.heartbeat.running_since?;
    Some(at - started).filter(|d| *d >= 0)
}

pub async fn heartbeat(
    app: &App,
    id: &str,
    phase: monitorly_core::model::HeartbeatPhase,
    at: Millis,
    duration_ms: Option<i64>,
    message: &str,
) -> Result<Beat> {
    use monitorly_core::model::HeartbeatPhase as P;
    let shared = app.engine.get(id).ok_or(Error::NotFound("monitor"))?;
    let outcome = {
        let mut e = shared.lock().await;
        let started = e.heartbeat.running_since;
        match phase {
            P::Start => e.heartbeat.running_since = Some(at),
            P::Success | P::Fail => {
                e.heartbeat.running_since = None;
                e.heartbeat.last_finish = Some(at);
            }
        }
        let duration = duration_ms.or_else(|| started.map(|s| at - s)).filter(|d| *d >= 0).map(|d| d as f64);
        match phase {
            P::Start => None,
            P::Success => Some(CheckOutcome::up(
                duration,
                if message.is_empty() { "Heartbeat received" } else { message },
            )),
            P::Fail => {
                let text = if message.is_empty() { "The job reported a failure" } else { message };
                let mut o = CheckOutcome::down(FailureKind::JobFailed, text);
                o.latency_ms = duration;
                Some(o)
            }
        }
    };
    if let Some(o) = outcome {
        process(app, id, SERVER, o, at).await;
    }
    let mut e = shared.lock().await;
    e.generation += 1;
    let mut next = None;
    if let CheckSpec::Heartbeat(spec) = &e.monitor.spec {
        next = heartbeat_due(spec, &e.heartbeat).map(|_| heartbeat::expectation(spec, &e.heartbeat));
    }
    if let (Some(x), true) = (next, e.monitor.enabled) {
        app.engine.enqueue(x.deadline, e.generation, id);
    }
    Ok(Beat { status: e.effective, next_expected_at: next.map(|x| x.expected_at) })
}

pub fn human_duration(ms: Millis) -> String {
    let s = (ms / 1000).max(0);
    match s {
        0..60 => format!("{s} s"),
        60..3600 => format!("{} min {} s", s / 60, s % 60),
        3600..86_400 => format!("{} h {} min", s / 3600, s % 3600 / 60),
        _ => format!("{} d {} h", s / 86_400, s % 86_400 / 3600),
    }
}
