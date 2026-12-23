//! Batched persistence of check results.
//!
//! Hundreds of results per second would otherwise mean hundreds of transactions. One task collects
//! them and commits every half second: raw rows, rollup increments, status periods and the monitor's
//! latest values in a single transaction. While the database is unreachable the batch is kept and
//! retried; when the queue is full, raw results are dropped first and status changes last.

use std::{
    collections::{BTreeMap, HashMap},
    sync::atomic::{AtomicU64, AtomicUsize, Ordering},
    time::Duration,
};

use monitorly_core::{
    Error, Millis, Result,
    check::{CheckOutcome, CheckStatus, FailureKind},
    model::MonitorStatus,
    new_id,
};
use monitorly_db::{Param, clip, json, params};
use tokio::sync::{mpsc, oneshot};

use crate::state::App;

const QUEUE: usize = 50_000;
const BATCH: usize = 2_000;

pub enum Write {
    Result {
        monitor_id: String,
        location: String,
        at: Millis,
        outcome: CheckOutcome,
        /// `None` for late results from an agent that was disconnected: history only.
        state: Option<LocationWrite>,
    },
    Transition {
        monitor_id: String,
        to: MonitorStatus,
        at: Millis,
        reason: String,
        failure: Option<FailureKind>,
    },
    Flush(oneshot::Sender<()>),
}

pub struct LocationWrite {
    pub status: MonitorStatus,
    pub failures: u32,
    pub successes: u32,
}

pub struct Writer {
    tx: mpsc::Sender<Write>,
    pub queued: AtomicUsize,
    pub dropped: AtomicU64,
    pub written: AtomicU64,
}

impl Writer {
    pub fn new() -> (Self, mpsc::Receiver<Write>) {
        let (tx, rx) = mpsc::channel(QUEUE);
        (Self { tx, queued: 0.into(), dropped: 0.into(), written: 0.into() }, rx)
    }

    pub fn result(&self, w: Write) {
        if self.tx.try_send(w).is_ok() {
            self.queued.fetch_add(1, Ordering::Relaxed);
        } else {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub async fn transition(&self, w: Write) {
        if self.tx.send(w).await.is_ok() {
            self.queued.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Waits until everything queued so far is stored.
    pub async fn flush(&self) {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(Write::Flush(tx)).await.is_ok() {
            self.queued.fetch_add(1, Ordering::Relaxed);
            let _ = tokio::time::timeout(Duration::from_secs(10), rx).await;
        }
    }
}

pub async fn run(app: App, mut rx: mpsc::Receiver<Write>) {
    let mut batch: Vec<Write> = Vec::with_capacity(BATCH);
    loop {
        let stopping = app.shutdown.is_cancelled();
        if batch.is_empty() {
            let first = tokio::select! {
                w = rx.recv() => w,
                () = app.shutdown.cancelled(), if !stopping => None,
                // Other services may still finish their last results after the signal.
                () = tokio::time::sleep(Duration::from_millis(1500)), if stopping => return,
            };
            let Some(w) = first else {
                if stopping {
                    return;
                }
                continue;
            };
            batch.push(w);
        }
        let deadline = tokio::time::sleep(Duration::from_millis(if stopping { 50 } else { 500 }));
        tokio::pin!(deadline);
        while batch.len() < BATCH && !matches!(batch.last(), Some(Write::Flush(_))) {
            tokio::select! {
                w = rx.recv() => match w { Some(w) => batch.push(w), None => break },
                () = &mut deadline => break,
            }
        }
        let mut delay = Duration::from_millis(250);
        let started = std::time::Instant::now();
        let mut attempts = 0;
        while let Err(e) = store(&app, &batch).await {
            attempts += 1;
            tracing::warn!(error = %e, rows = batch.len(), "could not store results; retrying");
            // The database answers but keeps refusing this batch, so something in it is at fault.
            // It must not hold up everything behind it for ever.
            if attempts >= 5 && !matches!(e, Error::Unavailable(_)) && app.db.ping().await.is_ok() {
                salvage(&app, &batch).await;
                break;
            }
            if app.shutdown.is_cancelled() && started.elapsed() > Duration::from_secs(10) {
                tracing::error!(rows = batch.len(), "results lost at shutdown");
                break;
            }
            tokio::time::sleep(delay).await;
            delay = (delay * 2).min(Duration::from_secs(15));
        }
        app.writer
            .queued
            .fetch_sub(batch.len().min(app.writer.queued.load(Ordering::Relaxed)), Ordering::Relaxed);
        app.writer.written.fetch_add(batch.len() as u64, Ordering::Relaxed);
        for w in batch.drain(..) {
            if let Write::Flush(done) = w {
                let _ = done.send(());
            }
        }
    }
}

/// Stores a refused batch piece by piece and leaves out only the entries that are refused alone.
async fn salvage(app: &App, batch: &[Write]) {
    let mut parts = vec![batch];
    while let Some(part) = parts.pop() {
        let Err(e) = store(app, part).await else { continue };
        if part.len() > 1 {
            let (a, b) = part.split_at(part.len() / 2);
            // The first half is taken next, which keeps the order.
            parts.extend([b, a]);
        } else {
            tracing::error!(error = %e, "discarded a result the database refuses");
            app.writer.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }
}

#[derive(Default)]
struct Rollup {
    checks: i64,
    failures: i64,
    measured: i64,
    sum: f64,
    min: Option<f64>,
    max: Option<f64>,
}

async fn store(app: &App, batch: &[Write]) -> Result<()> {
    let d = app.db.dialect();
    let mut rollups: BTreeMap<(&str, i64, Millis, &str), Rollup> = BTreeMap::new();
    let mut latest: HashMap<&str, (Millis, &CheckOutcome)> = HashMap::new();
    let mut locations: HashMap<(&str, &str), (Millis, &CheckOutcome, &LocationWrite)> = HashMap::new();
    let mut rows: Vec<Vec<Param>> = Vec::new();
    for w in batch {
        let Write::Result { monitor_id, location, at, outcome, state } = w else { continue };
        let down = outcome.status == CheckStatus::Down;
        for secs in [3600i64, 86_400] {
            let r = rollups.entry((monitor_id, secs, at - at % (secs * 1000), location)).or_default();
            r.checks += 1;
            r.failures += i64::from(down);
            if let Some(ms) = outcome.latency_ms {
                r.measured += 1;
                r.sum += ms;
                r.min = Some(r.min.map_or(ms, |m| m.min(ms)));
                r.max = Some(r.max.map_or(ms, |m| m.max(ms)));
            }
        }
        if let Some(s) = state {
            latest.insert(monitor_id, (*at, outcome));
            locations.insert((monitor_id, location), (*at, outcome, s));
        }
        rows.push(params![
            monitor_id,
            *at,
            location,
            match outcome.status {
                CheckStatus::Up => 0i64,
                CheckStatus::Degraded => 1,
                CheckStatus::Down => 2,
            },
            outcome.latency_ms,
            outcome.failure.map(failure_name),
            clip(&outcome.message, 500),
            // Details repeat on every success; the latest ones are kept on the monitor itself.
            if outcome.status == CheckStatus::Up { "{}".to_owned() } else { json(&outcome.details) },
        ]);
    }
    let mut tx = app.db.begin().await?;
    for chunk in rows.chunks(100) {
        let marks = vec!["(?, ?, ?, ?, ?, ?, ?, ?)"; chunk.len()].join(", ");
        let sql = format!(
            "INSERT INTO check_results (monitor_id, at, location, status, latency_ms, failure, message, details) VALUES {marks}{}",
            d.or_ignore("monitor_id")
        );
        tx.exec(&sql, chunk.concat()).await?;
    }
    let upsert = format!(
        "INSERT INTO rollups (monitor_id, bucket_secs, at, location, checks, failures, measured, sum_ms, min_ms, max_ms) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?){}",
        d.upsert(
            "rollups",
            "monitor_id, bucket_secs, at, location",
            &[
                ("checks", "{old} + {new}"),
                ("failures", "{old} + {new}"),
                ("measured", "{old} + {new}"),
                ("sum_ms", "{old} + {new}"),
                ("min_ms", "CASE WHEN {old} IS NULL OR {new} < {old} THEN {new} ELSE {old} END"),
                ("max_ms", "CASE WHEN {old} IS NULL OR {new} > {old} THEN {new} ELSE {old} END"),
            ]
        )
    );
    for ((monitor, secs, at, location), r) in rollups {
        tx.exec(
            &upsert,
            params![monitor, secs, at, location, r.checks, r.failures, r.measured, r.sum, r.min, r.max],
        )
        .await?;
    }
    for w in batch {
        let Write::Transition { monitor_id, to, at, reason, failure } = w else { continue };
        tx.exec(
            "UPDATE status_periods SET ended_at = ? WHERE monitor_id = ? AND ended_at IS NULL",
            params![*at, monitor_id],
        )
        .await?;
        // The monitor may have been deleted while the change was queued.
        let exists = tx
            .exec(
                "UPDATE monitors SET status = ?, status_since = ? WHERE id = ?",
                params![to.as_str(), *at, monitor_id],
            )
            .await?;
        let known = exists > 0
            || tx
                .opt("SELECT id FROM monitors WHERE id = ?", params![monitor_id], |r| r.text("id"))
                .await?
                .is_some();
        if known {
            tx.exec(
                "INSERT INTO status_periods (id, monitor_id, status, started_at, reason, failure) VALUES (?, ?, ?, ?, ?, ?)",
                params![
                    new_id("per"), monitor_id, to.as_str(), *at, clip(reason, 500), failure.map(failure_name)
                ],
            )
            .await?;
        }
    }
    for (monitor, (at, o)) in latest {
        tx.exec(
            "UPDATE monitors SET last_check_at = ?, last_latency_ms = ?, last_message = ?, last_details = ? WHERE id = ?",
            params![at, o.latency_ms, clip(&o.message, 500), json(&o.details), monitor],
        )
        .await?;
    }
    let upsert = format!(
        "INSERT INTO location_states (monitor_id, location, status, failures, successes, last_check_at, last_latency_ms, last_message) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?){}",
        d.upsert(
            "location_states",
            "monitor_id, location",
            &[
                ("status", "{new}"),
                ("failures", "{new}"),
                ("successes", "{new}"),
                ("last_check_at", "{new}"),
                ("last_latency_ms", "{new}"),
                ("last_message", "{new}"),
            ]
        )
    );
    for ((monitor, location), (at, o, s)) in locations {
        tx.exec(
            &upsert,
            params![
                monitor,
                location,
                s.status.as_str(),
                s.failures,
                s.successes,
                at,
                o.latency_ms,
                clip(&o.message, 500)
            ],
        )
        .await?;
    }
    tx.commit().await
}

pub fn failure_name(f: FailureKind) -> String {
    json(&f).trim_matches('"').to_owned()
}
