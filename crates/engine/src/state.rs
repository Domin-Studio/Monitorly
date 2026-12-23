//! Turns individual check results into one monitor status.
//!
//! Each location runs its own failure/recovery counters. A location's verdict then counts as one
//! vote, and the quorum decides the monitor status. Transitions are reported exactly once, which is
//! what keeps incidents and alerts from duplicating.

use std::collections::BTreeMap;

use monitorly_core::{
    Millis,
    check::{CheckOutcome, CheckStatus, FailureKind},
    model::{MonitorSettings, MonitorStatus, Quorum},
};

#[derive(Debug, Clone, PartialEq)]
pub struct Location {
    pub status: MonitorStatus,
    pub failures: u32,
    pub successes: u32,
    pub last_check_at: Option<Millis>,
    pub last_latency_ms: Option<f64>,
    pub last_message: String,
    pub last_failure: Option<FailureKind>,
}

impl Default for Location {
    fn default() -> Self {
        Self {
            status: MonitorStatus::Pending,
            failures: 0,
            successes: 0,
            last_check_at: None,
            last_latency_ms: None,
            last_message: String::new(),
            last_failure: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct MonitorState {
    pub status: Option<MonitorStatus>,
    pub locations: BTreeMap<String, Location>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Transition {
    /// `Pending` for the first verdict.
    pub from: MonitorStatus,
    pub to: MonitorStatus,
    pub reason: String,
    pub failure: Option<FailureKind>,
}

/// Applies soft limits that the executor does not know about.
pub fn grade(mut outcome: CheckOutcome, settings: &MonitorSettings) -> CheckOutcome {
    if let (CheckStatus::Up, Some(limit), Some(ms)) =
        (outcome.status, settings.latency_warn_ms, outcome.latency_ms)
        && ms > limit
    {
        outcome.status = CheckStatus::Degraded;
        outcome.failure = Some(FailureKind::Threshold);
        outcome.message = format!("Responded in {ms:.0} ms, above the {limit:.0} ms limit");
    }
    outcome
}

impl MonitorState {
    pub fn status(&self) -> MonitorStatus {
        self.status.unwrap_or(MonitorStatus::Pending)
    }

    /// Records one finished check run. `active` lists the locations that can currently report; votes
    /// of offline agents are ignored.
    pub fn apply(
        &mut self,
        settings: &MonitorSettings,
        location: &str,
        active: &[String],
        outcome: &CheckOutcome,
        at: Millis,
    ) -> Option<Transition> {
        let l = self.locations.entry(location.to_owned()).or_default();
        l.last_check_at = Some(at);
        l.last_latency_ms = outcome.latency_ms;
        l.last_message.clone_from(&outcome.message);
        l.last_failure = outcome.failure;
        if outcome.status == CheckStatus::Down {
            l.failures = l.failures.saturating_add(1);
            l.successes = 0;
            if l.failures >= settings.failure_threshold.max(1) {
                l.status = MonitorStatus::Down;
            }
        } else {
            l.successes = l.successes.saturating_add(1);
            l.failures = 0;
            let ok =
                if outcome.status == CheckStatus::Up { MonitorStatus::Up } else { MonitorStatus::Degraded };
            // Only recovery from an outage waits for the threshold.
            if l.status != MonitorStatus::Down || l.successes >= settings.recovery_threshold.max(1) {
                l.status = ok;
            }
        }
        self.evaluate(settings, active)
    }

    /// Recomputes the status, also after the set of available locations changed.
    pub fn evaluate(&mut self, settings: &MonitorSettings, active: &[String]) -> Option<Transition> {
        let votes: Vec<&Location> = active
            .iter()
            .filter_map(|a| self.locations.get(a))
            .filter(|l| l.status != MonitorStatus::Pending)
            .collect();
        let next = if votes.is_empty() {
            // Nothing can observe the target: that is unknown, not an outage.
            if active.is_empty() { MonitorStatus::Pending } else { return None }
        } else {
            let down = votes.iter().filter(|l| l.status == MonitorStatus::Down).count();
            let needed = match settings.quorum {
                Quorum::Any => 1,
                // Counted over all available locations, so an early failure from one of three
                // locations cannot decide alone before the others have reported.
                Quorum::Majority => active.len() / 2 + 1,
                Quorum::All => active.len(),
            };
            if down >= needed {
                MonitorStatus::Down
            } else if votes.len() < active.len() && down > 0 && self.status.is_none() {
                return None;
            } else if down > 0 || votes.iter().any(|l| l.status == MonitorStatus::Degraded) {
                // Some locations fail, but not enough of them for an outage.
                MonitorStatus::Degraded
            } else {
                MonitorStatus::Up
            }
        };
        let from = self.status();
        if from == next {
            return None;
        }
        let source = votes
            .iter()
            .filter(|l| {
                l.status
                    == if next == MonitorStatus::Down
                        || votes.iter().any(|v| v.status == MonitorStatus::Down)
                            && next == MonitorStatus::Degraded
                    {
                        MonitorStatus::Down
                    } else {
                        next
                    }
            })
            .max_by_key(|l| l.last_check_at);
        let transition = Transition {
            from,
            to: next,
            reason: source
                .map(|l| l.last_message.clone())
                .unwrap_or_else(|| "No monitoring location is available".into()),
            failure: source.and_then(|l| l.last_failure),
        };
        self.status = Some(next);
        Some(transition)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use MonitorStatus::*;

    fn active(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| (*s).to_owned()).collect()
    }
    fn up() -> CheckOutcome {
        CheckOutcome::up(10.0, "OK")
    }
    fn down() -> CheckOutcome {
        CheckOutcome::down(FailureKind::Timeout, "Timed out")
    }

    #[test]
    fn thresholds_delay_down_and_recovery() {
        let s = MonitorSettings { failure_threshold: 3, recovery_threshold: 2, ..Default::default() };
        let a = active(&["server"]);
        let mut m = MonitorState::default();
        let mut run = |o: CheckOutcome| m.apply(&s, "server", &a, &o, 1).map(|t| (t.from, t.to));
        assert_eq!(run(up()), Some((Pending, Up)));
        assert_eq!(run(down()), None);
        assert_eq!(run(down()), None);
        assert_eq!(run(down()), Some((Up, Down)));
        assert_eq!(run(down()), None, "a continuing outage is not a new transition");
        assert_eq!(run(up()), None);
        assert_eq!(run(down()), None);
        assert_eq!(run(up()), None);
        assert_eq!(run(up()), Some((Down, Up)));
    }

    #[test]
    fn a_blip_resets_the_failure_count() {
        let s = MonitorSettings { failure_threshold: 2, ..Default::default() };
        let a = active(&["server"]);
        let mut m = MonitorState::default();
        for o in [up(), down(), up(), down(), up()] {
            m.apply(&s, "server", &a, &o, 1);
            assert_eq!(m.status(), Up);
        }
    }

    #[test]
    fn majority_needs_more_than_half() {
        let s = MonitorSettings::default();
        let a = active(&["a", "b", "c"]);
        let mut m = MonitorState::default();
        assert_eq!(m.apply(&s, "a", &a, &down(), 1), None, "one early failure proves nothing");
        for l in ["a", "b", "c"] {
            m.apply(&s, l, &a, &up(), 1);
        }
        assert_eq!(m.status(), Up);
        assert_eq!(m.apply(&s, "a", &a, &down(), 2).unwrap().to, Degraded);
        let t = m.apply(&s, "b", &a, &down(), 3).unwrap();
        assert_eq!((t.to, t.reason.as_str(), t.failure), (Down, "Timed out", Some(FailureKind::Timeout)));
        assert_eq!(m.apply(&s, "a", &a, &up(), 4).unwrap().to, Degraded);
    }

    #[test]
    fn any_and_all() {
        let a = active(&["a", "b"]);
        for (quorum, first, second) in [(Quorum::Any, Down, Down), (Quorum::All, Degraded, Down)] {
            let s = MonitorSettings { quorum, ..Default::default() };
            let mut m = MonitorState::default();
            m.apply(&s, "a", &a, &up(), 1);
            m.apply(&s, "b", &a, &up(), 1);
            m.apply(&s, "a", &a, &down(), 2);
            assert_eq!(m.status(), first);
            m.apply(&s, "b", &a, &down(), 2);
            assert_eq!(m.status(), second);
        }
    }

    #[test]
    fn offline_agents_lose_their_vote() {
        let s = MonitorSettings::default();
        let mut m = MonitorState::default();
        let both = active(&["a", "b"]);
        m.apply(&s, "a", &both, &down(), 1);
        m.apply(&s, "b", &both, &up(), 1);
        assert_eq!(m.status(), Degraded);
        assert_eq!(m.evaluate(&s, &active(&["b"])).unwrap().to, Up);
        let t = m.evaluate(&s, &[]).unwrap();
        assert_eq!((t.to, t.reason.as_str()), (Pending, "No monitoring location is available"));
    }

    #[test]
    fn slow_responses_degrade() {
        let s = MonitorSettings { latency_warn_ms: Some(100.0), ..Default::default() };
        assert_eq!(grade(up(), &s).status, CheckStatus::Up);
        let slow = grade(CheckOutcome::up(250.0, "OK"), &s);
        assert_eq!((slow.status, slow.failure), (CheckStatus::Degraded, Some(FailureKind::Threshold)));
        assert_eq!(grade(down(), &s).status, CheckStatus::Down);
    }
}
