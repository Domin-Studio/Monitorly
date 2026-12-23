//! Results and metrics waiting for the server, kept in bounded memory while it is unreachable.

use std::{
    collections::VecDeque,
    sync::{Mutex, MutexGuard, PoisonError},
};

use monitorly_core::{Millis, agent::AgentMessage, now_ms};
use tokio::sync::Notify;

pub const MAX_RESULTS: usize = 2_000;
/// One hour at the normal rate.
pub const MAX_METRICS: usize = 120;
pub const MAX_AGE_MS: i64 = 60 * 60 * 1000;

#[derive(Debug)]
struct Queued {
    at: Millis,
    msg: AgentMessage,
}

#[derive(Debug, Default)]
struct Inner {
    results: VecDeque<Queued>,
    metrics: VecDeque<Queued>,
    /// Written to the socket but not yet known to have arrived, with the ping that will prove it.
    sent: VecDeque<(u64, Queued)>,
    dropped: u64,
}

#[derive(Debug, Default)]
pub struct Outbox {
    inner: Mutex<Inner>,
    notify: Notify,
}

impl Outbox {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn push(&self, msg: AgentMessage) {
        self.push_at(msg, now_ms());
    }

    fn push_at(&self, msg: AgentMessage, at: Millis) {
        let mut i = self.lock();
        let q = Queued { at, msg };
        if matches!(q.msg, AgentMessage::Metrics(_)) {
            i.metrics.push_back(q)
        } else {
            i.results.push_back(q)
        }
        i.trim(at);
        drop(i);
        self.notify.notify_one();
    }

    /// Takes the next message, remembering it until ping number `proof` is answered.
    pub fn next(&self, proof: u64) -> Option<AgentMessage> {
        let mut i = self.lock();
        i.trim(now_ms());
        let q = i.results.pop_front().or_else(|| i.metrics.pop_front())?;
        let msg = q.msg.clone();
        i.sent.push_back((proof, q));
        // The oldest are the most likely to have arrived already.
        if i.sent.len() > MAX_RESULTS {
            i.sent.pop_front();
        }
        Some(msg)
    }

    /// The peer answered ping `n`. TCP preserves order, so everything written before it arrived.
    pub fn confirm(&self, n: u64) {
        self.lock().sent.retain(|(proof, _)| *proof > n);
    }

    /// The connection is gone: whatever was not confirmed is sent again on the next one.
    pub fn requeue(&self) {
        let mut i = self.lock();
        while let Some((_, q)) = i.sent.pop_back() {
            if matches!(q.msg, AgentMessage::Metrics(_)) {
                i.metrics.push_front(q);
            } else {
                i.results.push_front(q);
            }
        }
        i.trim(now_ms());
    }

    pub fn wake(&self) {
        self.notify.notify_one();
    }

    pub async fn changed(&self) {
        self.notify.notified().await;
    }

    pub fn len(&self) -> usize {
        let i = self.lock();
        i.results.len() + i.metrics.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn dropped(&self) -> u64 {
        self.lock().dropped
    }
}

impl Inner {
    fn trim(&mut self, now: Millis) {
        for (q, max) in [(&mut self.results, MAX_RESULTS), (&mut self.metrics, MAX_METRICS)] {
            while q.len() > max || q.front().is_some_and(|m| now - m.at > MAX_AGE_MS) {
                q.pop_front();
                self.dropped += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use monitorly_core::{agent::HostMetrics, check::CheckOutcome};

    fn result(n: usize) -> AgentMessage {
        AgentMessage::Result {
            task_id: n.to_string(),
            monitor_id: "m".into(),
            started_at: 0,
            outcome: CheckOutcome::up(None, ""),
        }
    }
    fn id(m: Option<AgentMessage>) -> String {
        match m {
            Some(AgentMessage::Result { task_id, .. }) => task_id,
            Some(AgentMessage::Metrics(_)) => "metrics".into(),
            _ => "none".into(),
        }
    }

    #[test]
    fn bounded_and_oldest_first_out() {
        let o = Outbox::default();
        for n in 0..MAX_RESULTS + 5 {
            o.push(result(n));
        }
        for _ in 0..MAX_METRICS + 5 {
            o.push(AgentMessage::Metrics(HostMetrics::default()));
        }
        assert_eq!((o.len(), o.dropped()), (MAX_RESULTS + MAX_METRICS, 10));
        assert_eq!(id(o.next(1)), "5");
    }

    #[test]
    fn stale_messages_are_dropped() {
        let o = Outbox::default();
        o.push_at(result(1), now_ms() - MAX_AGE_MS - 1_000);
        o.push(result(2));
        assert_eq!(id(o.next(1)), "2");
        assert_eq!((o.dropped(), id(o.next(1))), (1, "none".into()));
    }

    #[test]
    fn unconfirmed_messages_are_sent_again_in_order() {
        let o = Outbox::default();
        (1..=3).for_each(|n| o.push(result(n)));
        o.push(AgentMessage::Metrics(HostMetrics::default()));
        o.next(1);
        o.next(2);
        o.next(2);
        o.confirm(1);
        o.requeue();
        assert_eq!([id(o.next(1)), id(o.next(1)), id(o.next(1))], ["2", "3", "metrics"]);
        o.confirm(1);
        o.requeue();
        assert!(o.is_empty());
    }
}
