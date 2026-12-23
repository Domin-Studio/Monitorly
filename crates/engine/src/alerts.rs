//! Decides which channels hear about an event, and when.

use monitorly_core::{
    Millis,
    event::{Event, EventKind, Severity},
    model::{RuleConfig, RuleScope},
};

use crate::time;

/// One planned alert. The server stores it in the outbox under `key`, which is unique.
#[derive(Debug, Clone, PartialEq)]
pub struct Planned {
    pub key: String,
    pub channel_id: String,
    pub not_before: Millis,
    pub repeat_secs: u32,
}

pub fn matches(rule: &RuleConfig, event: &Event) -> bool {
    if event.kind != EventKind::Test && !rule.events.contains(&event.kind) {
        return false;
    }
    if event.severity < rule.min_severity && !event.kind.is_recovery() {
        return false;
    }
    match (&rule.scope, &event.monitor) {
        (RuleScope::Everything, _) => true,
        (RuleScope::Monitors(ids), Some(m)) => ids.contains(&m.id),
        (RuleScope::Groups(ids), Some(m)) => m.group_id.as_ref().is_some_and(|g| ids.contains(g)),
        (RuleScope::Tags(tags), Some(m)) => m.tags.iter().any(|t| tags.contains(t)),
        // Provider and agent events have no monitor, so a narrowed rule does not cover them.
        (_, None) => false,
    }
}

/// Plans the alerts of one rule. Recovery events are handled by [`recovery_key`] instead, because they
/// go only to channels that were actually told about the problem.
pub fn plan(rule_id: &str, rule: &RuleConfig, event: &Event, occurrence: &str) -> Vec<Planned> {
    let mut out: Vec<Planned> = Vec::new();
    for (i, step) in rule.steps.iter().enumerate() {
        let mut due = event.at + Millis::from(step.delay_secs) * 1000;
        if let Some(q) = &rule.quiet_hours
            && !(q.allow_critical && event.severity == Severity::Critical)
        {
            due = time::windows_end(&q.windows, &q.timezone, due);
        }
        let last = i + 1 == rule.steps.len();
        for channel in &step.channel_ids {
            out.push(Planned {
                key: format!("{occurrence}:{rule_id}:{i}:{channel}"),
                channel_id: channel.clone(),
                not_before: due,
                repeat_secs: if last { rule.repeat_secs } else { 0 },
            });
        }
    }
    out
}

pub fn recovery_key(problem_key: &str) -> String {
    format!("{problem_key}:over")
}

/// Problem kinds that a recovery event closes.
pub fn closes(kind: EventKind) -> &'static [EventKind] {
    use EventKind::*;
    match kind {
        MonitorUp => &[MonitorDown, MonitorDegraded, HeartbeatMissed, HeartbeatFailed],
        AgentOnline => &[AgentOffline],
        IncidentResolved => &[IncidentCreated, IncidentUpdated],
        MaintenanceCompleted => &[MaintenanceScheduled, MaintenanceStarted],
        ProviderResolved => &[ProviderIncident, ProviderMaintenance],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use monitorly_core::{
        event::EventMonitor,
        model::{QuietHours, RuleStep, ScheduleWindow},
    };

    fn event(kind: EventKind) -> Event {
        let mut e = Event::new(kind, "org", "monitor:1", "x");
        e.at = 1_767_571_200_000; // 2026-01-05 00:00 UTC, a Monday
        e.monitor = Some(EventMonitor {
            id: "1".into(),
            name: "API".into(),
            kind: "http".into(),
            target: "x".into(),
            group_id: Some("g".into()),
            tags: vec!["prod".into()],
        });
        e
    }
    fn rule() -> RuleConfig {
        RuleConfig {
            steps: vec![
                RuleStep { delay_secs: 0, channel_ids: vec!["a".into(), "b".into()] },
                RuleStep { delay_secs: 600, channel_ids: vec!["c".into()] },
            ],
            repeat_secs: 3600,
            ..Default::default()
        }
    }

    #[test]
    fn scope_and_severity() {
        let e = event(EventKind::MonitorDown);
        let with = |scope| RuleConfig { scope, ..rule() };
        assert!(matches(&rule(), &e));
        assert!(matches(&with(RuleScope::Groups(vec!["g".into()])), &e));
        assert!(matches(&with(RuleScope::Tags(vec!["prod".into()])), &e));
        assert!(!matches(&with(RuleScope::Monitors(vec!["2".into()])), &e));
        assert!(!matches(&rule(), &event(EventKind::MonitorDegraded)), "not subscribed");
        let mut agent = event(EventKind::AgentOffline);
        agent.monitor = None;
        assert!(matches(&rule(), &agent));
        assert!(!matches(&with(RuleScope::Tags(vec!["prod".into()])), &agent));
        let critical = RuleConfig { min_severity: Severity::Critical, ..rule() };
        assert!(!matches(&critical, &event(EventKind::CertificateExpiring)));
        assert!(matches(&critical, &event(EventKind::MonitorUp)), "recoveries always pass");
    }

    #[test]
    fn escalation_steps_have_stable_keys() {
        let e = event(EventKind::MonitorDown);
        let p = plan("r", &rule(), &e, "occ");
        assert_eq!(p, plan("r", &rule(), &e, "occ"), "replaying an event plans the same keys");
        assert_eq!(p.len(), 3);
        assert_eq!((p[2].not_before - e.at, p[2].repeat_secs, p[0].repeat_secs), (600_000, 3600, 0));
        assert_eq!(p[0].key, "occ:r:0:a");
    }

    #[test]
    fn quiet_hours_defer_but_critical_may_pass() {
        let mut r = rule();
        r.quiet_hours = Some(QuietHours {
            windows: vec![ScheduleWindow {
                days: (1..=7).collect(),
                start: "22:00".into(),
                end: "07:00".into(),
            }],
            timezone: "UTC".into(),
            allow_critical: true,
        });
        let critical = event(EventKind::MonitorDown);
        assert_eq!(plan("r", &r, &critical, "o")[0].not_before, critical.at);
        let cert = event(EventKind::CertificateExpiring);
        assert_eq!(plan("r", &r, &cert, "o")[0].not_before - cert.at, 7 * 3_600_000);
    }
}
