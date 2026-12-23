//! Connected agents. The hub routes checks to agents and matches their answers to waiting runs.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use monitorly_core::{
    Millis, Result,
    agent::{HostMetrics, ServerMessage},
    check::{CheckOutcome, CheckSpec},
    event::{Event, EventKind, LiveMessage},
    new_id, now_ms,
};
use monitorly_db::{json, params};
use tokio::sync::{mpsc, oneshot};

use super::{engine, writer::Write};
use crate::state::App;

pub enum Dispatch {
    Done(CheckOutcome),
    /// The agent is offline, overloaded or did not answer.
    Unavailable,
}

type Waiting = Mutex<HashMap<String, (String, oneshot::Sender<CheckOutcome>)>>;

struct Connection {
    /// Distinguishes a reconnected agent from its previous connection.
    serial: u64,
    tx: mpsc::Sender<ServerMessage>,
    waiting: Arc<Waiting>,
}

#[derive(Default)]
pub struct AgentHub {
    connections: RwLock<HashMap<String, Connection>>,
    names: RwLock<HashMap<String, String>>,
    serial: AtomicU64,
}

impl AgentHub {
    pub fn is_online(&self, id: &str) -> bool {
        self.connections.read().unwrap_or_else(|e| e.into_inner()).contains_key(id)
    }

    pub fn online(&self) -> usize {
        self.connections.read().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// Display name of a location.
    pub fn name(&self, location: &str) -> String {
        if location == engine::SERVER {
            return "Main server".into();
        }
        self.names
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(location)
            .cloned()
            .unwrap_or_else(|| "Removed agent".into())
    }

    pub fn set_name(&self, id: &str, name: Option<&str>) {
        let mut names = self.names.write().unwrap_or_else(|e| e.into_inner());
        match name {
            Some(n) => names.insert(id.to_owned(), n.to_owned()),
            None => names.remove(id),
        };
    }

    /// Registers a connection and returns its outgoing queue. An older connection is told to stop.
    pub fn attach(&self, id: &str) -> (u64, mpsc::Receiver<ServerMessage>) {
        let (tx, rx) = mpsc::channel(1024);
        let serial = self.serial.fetch_add(1, Ordering::Relaxed);
        let old = self
            .connections
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.to_owned(), Connection { serial, tx, waiting: Arc::default() });
        if let Some(old) = old {
            let _ = old.tx.try_send(ServerMessage::Goodbye {
                reason: "replaced by a newer connection".into(),
                retry: true,
            });
        }
        (serial, rx)
    }

    /// Returns false when a newer connection has already taken over.
    pub fn detach(&self, id: &str, serial: u64) -> bool {
        let mut c = self.connections.write().unwrap_or_else(|e| e.into_inner());
        let current = c.get(id).is_some_and(|x| x.serial == serial);
        if current {
            c.remove(id);
        }
        current
    }

    /// Ends the connection of a deleted, disabled or re-keyed agent.
    pub fn disconnect(&self, id: &str, reason: &str) {
        let old = self.connections.write().unwrap_or_else(|e| e.into_inner()).remove(id);
        if let Some(c) = old {
            let _ = c.tx.try_send(ServerMessage::Goodbye { reason: reason.into(), retry: false });
        }
    }

    pub async fn run(&self, id: &str, monitor_id: &str, spec: &CheckSpec, timeout: Duration) -> Dispatch {
        let (tx, waiting) = {
            let c = self.connections.read().unwrap_or_else(|e| e.into_inner());
            let Some(c) = c.get(id) else { return Dispatch::Unavailable };
            (c.tx.clone(), c.waiting.clone())
        };
        let task_id = new_id("tsk");
        let (done, answer) = oneshot::channel();
        waiting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(task_id.clone(), (monitor_id.to_owned(), done));
        let message = ServerMessage::Run {
            task_id: task_id.clone(),
            monitor_id: monitor_id.to_owned(),
            timeout_ms: timeout.as_millis() as u64,
            spec: spec.clone(),
        };
        // Queueing at the agent and the network need some slack on top of the check's own timeout.
        let result = if tx.try_send(message).is_ok() {
            tokio::time::timeout(timeout + Duration::from_secs(15), answer).await.ok().and_then(Result::ok)
        } else {
            None
        };
        waiting.lock().unwrap_or_else(|e| e.into_inner()).remove(&task_id);
        result.map_or(Dispatch::Unavailable, Dispatch::Done)
    }

    /// Hands a result to the run waiting for it. The monitor must match, so an agent cannot answer
    /// for a check it was not given.
    fn complete(
        &self,
        id: &str,
        task_id: &str,
        monitor_id: &str,
        outcome: CheckOutcome,
    ) -> Option<CheckOutcome> {
        let waiting = {
            let c = self.connections.read().unwrap_or_else(|e| e.into_inner());
            c.get(id).map(|c| c.waiting.clone())
        };
        let Some(waiting) = waiting else { return Some(outcome) };
        let mut w = waiting.lock().unwrap_or_else(|e| e.into_inner());
        if w.get(task_id).is_none_or(|(m, _)| m != monitor_id) {
            return Some(outcome);
        }
        match w.remove(task_id) {
            Some((_, tx)) => tx.send(outcome).err(),
            None => Some(outcome),
        }
    }
}

/// Handles a result message. Late results are kept as history without touching the current status.
pub async fn result(
    app: &App,
    agent_id: &str,
    org: &str,
    task_id: &str,
    monitor_id: &str,
    started_at: Millis,
    outcome: CheckOutcome,
) -> Result<()> {
    let mut outcome = outcome;
    outcome.message = monitorly_db::clip(&outcome.message, 500);
    outcome.latency_ms = outcome.latency_ms.filter(|m| m.is_finite() && *m >= 0.0);
    let Some(late) = app.agents.complete(agent_id, task_id, monitor_id, outcome) else { return Ok(()) };
    let now = now_ms();
    if started_at > now + 60_000 || started_at < now - 3_600_000 {
        return Ok(());
    }
    let settings = app
        .db
        .opt("SELECT settings FROM monitors WHERE id = ? AND org_id = ?", params![monitor_id, org], |r| {
            r.json::<monitorly_core::model::MonitorSettings>("settings")
        })
        .await?;
    if settings.is_some_and(|s| s.locations.iter().any(|l| l == agent_id)) {
        app.writer.result(Write::Result {
            monitor_id: monitor_id.into(),
            location: agent_id.into(),
            at: started_at,
            outcome: late,
            state: None,
        });
    }
    Ok(())
}

pub async fn metrics(app: &App, agent_id: &str, org: &str, mut m: HostMetrics) -> Result<()> {
    let now = now_ms();
    if m.at > now + 60_000 || m.at < now - 3_600_000 {
        m.at = now;
    }
    m.disks.truncate(64);
    let body = json(&m);
    let sql = format!(
        "INSERT INTO agent_metrics (agent_id, at, metrics) VALUES (?, ?, ?){}",
        app.db.dialect().or_ignore("agent_id")
    );
    app.db.exec(&sql, params![agent_id, m.at, &body]).await?;
    app.db
        .exec(
            "UPDATE agents SET last_metrics = ?, last_seen_at = ? WHERE id = ?",
            params![&body, now, agent_id],
        )
        .await?;
    app.push(org, LiveMessage::AgentMetrics { agent_id: agent_id.into(), metrics: m });
    Ok(())
}

fn subject(id: &str) -> String {
    format!("agent:{id}")
}

pub async fn connected(app: &App, id: &str, org: &str) {
    app.changed(org, "agents", Some(id));
    engine::location_changed(app, id).await;
    // Announce the return only when the absence was announced.
    let alerted = app
        .db
        .opt(
            "SELECT kind FROM events WHERE org_id = ? AND kind IN ('agent.offline', 'agent.online') AND body LIKE ? ORDER BY id DESC LIMIT 1",
            params![org, format!("%\"subject\":\"{}\"%", subject(id))],
            |r| r.text("kind"),
        )
        .await;
    if matches!(alerted, Ok(Some(k)) if k == "agent.offline") {
        let mut e = Event::new(
            EventKind::AgentOnline,
            org,
            &subject(id),
            format!("Agent {} is back online", app.agents.name(id)),
        );
        e.url = Some(app.link(&format!("/agents/{id}")));
        app.emit(e).await;
    }
}

/// Alerts when an agent has stayed away longer than a brief network interruption.
pub async fn disconnected(app: App, id: String, org: String) {
    app.changed(&org, "agents", Some(&id));
    tokio::select! {
        () = tokio::time::sleep(Duration::from_secs(60)) => {}
        () = app.shutdown.cancelled() => return,
    }
    offline(&app, &id, &org).await;
}

async fn offline(app: &App, id: &str, org: &str) {
    if app.agents.is_online(id) {
        return;
    }
    let enabled =
        app.db.opt("SELECT enabled FROM agents WHERE id = ?", params![id], |r| r.bool("enabled")).await;
    if !matches!(enabled, Ok(Some(true))) {
        return;
    }
    engine::location_changed(app, id).await;
    let name = app.agents.name(id);
    let mut e = Event::new(EventKind::AgentOffline, org, &subject(id), format!("Agent {name} is offline"));
    e.message = "Its checks are paused and other locations decide the status of shared monitors.".into();
    e.url = Some(app.link(&format!("/agents/{id}")));
    app.emit(e).await;
}

/// Loads agent names, and reports agents that did not come back after a server restart.
pub async fn start(app: &App) -> Result<()> {
    let agents = app
        .db
        .all("SELECT id, org_id, name, last_seen_at FROM agents WHERE enabled = 1", vec![], |r| {
            Ok((r.text("id")?, r.text("org_id")?, r.text("name")?, r.opt_int("last_seen_at")?))
        })
        .await?;
    let now = now_ms();
    for (id, org, name, seen) in agents {
        app.agents.set_name(&id, Some(&name));
        // Agents seen recently were connected before the restart; older ones were reported already.
        if seen.is_some_and(|s| now - s < 3_600_000) {
            let app2 = app.clone();
            app.spawn(async move { disconnected(app2, id, org).await });
        }
    }
    Ok(())
}
