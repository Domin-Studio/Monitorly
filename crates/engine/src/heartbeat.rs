//! Dead man's switch: decides when a silent job counts as missed.

use monitorly_core::{Millis, check::HeartbeatSpec};

use crate::time;

/// What is known about the job so far.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Activity {
    /// Monitoring began or resumed; the first heartbeat is expected after this.
    pub since: Millis,
    /// Latest success or failure report.
    pub last_finish: Option<Millis>,
    /// Latest start that has no finish yet.
    pub running_since: Option<Millis>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Expectation {
    /// When the next heartbeat should arrive.
    pub expected_at: Millis,
    /// When its absence becomes an outage.
    pub deadline: Millis,
    /// The deadline belongs to a job that started and has not finished.
    pub overrun: bool,
}

pub fn expectation(spec: &HeartbeatSpec, a: &Activity) -> Expectation {
    let grace = Millis::from(spec.grace_secs) * 1000;
    let last = a.last_finish.map_or(a.since, |f| f.max(a.since));
    let tz = spec.timezone.as_deref().unwrap_or("UTC");
    let expected_at = spec
        .cron
        .as_deref()
        .and_then(|c| {
            let next = time::next_cron(c, tz, last).ok()?;
            // A job that reports slightly before its slot, because of a fast clock, has done its run
            // and must not be expected again seconds later. Much earlier, it is the previous run
            // that finished late.
            let Ok(after) = time::next_cron(c, tz, next) else { return Some(next) };
            let early = grace.min((after - next) / 10);
            let reported = a.last_finish.is_some_and(|f| f >= a.since);
            Some(if reported && next - last <= early { after } else { next })
        })
        .unwrap_or(last + Millis::from(spec.interval_secs) * 1000);
    if let (Some(started), Some(max)) = (a.running_since, spec.max_runtime_secs) {
        let limit = started + Millis::from(max) * 1000;
        return Expectation { expected_at: limit, deadline: limit, overrun: true };
    }
    Expectation { expected_at, deadline: expected_at + grace, overrun: false }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> HeartbeatSpec {
        HeartbeatSpec {
            interval_secs: 1800,
            grace_secs: 300,
            cron: None,
            timezone: None,
            max_runtime_secs: None,
            require_signature: false,
        }
    }

    #[test]
    fn interval_plus_grace() {
        let e =
            expectation(&spec(), &Activity { since: 0, last_finish: Some(1_000_000), running_since: None });
        assert_eq!((e.expected_at, e.deadline), (2_800_000, 3_100_000));
        let first =
            expectation(&spec(), &Activity { since: 5_000_000, last_finish: Some(1), running_since: None });
        assert_eq!(first.expected_at, 6_800_000, "resuming restarts the clock");
    }

    #[test]
    fn cron_schedule() {
        let s = HeartbeatSpec { cron: Some("0 * * * *".into()), ..spec() };
        let e = expectation(
            &s,
            &Activity { since: 0, last_finish: Some(3_600_000 + 90_000), running_since: None },
        );
        assert_eq!((e.expected_at, e.deadline), (7_200_000, 7_500_000));
        let at = |last_finish, since| {
            expectation(&s, &Activity { since, last_finish: Some(last_finish), running_since: None })
                .expected_at
        };
        assert_eq!(at(7_200_000 - 20_000, 0), 10_800_000, "slightly early counts for the coming slot");
        assert_eq!(at(7_200_000 - 400_000, 0), 7_200_000, "a late run does not count for the next slot");
        assert_eq!(at(1, 7_200_000 - 20_000), 7_200_000, "resuming is not a report");
    }

    #[test]
    fn long_running_jobs() {
        let a = Activity { since: 0, last_finish: Some(0), running_since: Some(1_000_000) };
        let limited = HeartbeatSpec { max_runtime_secs: Some(60), ..spec() };
        assert_eq!(
            expectation(&limited, &a),
            Expectation { expected_at: 1_060_000, deadline: 1_060_000, overrun: true }
        );
        assert!(!expectation(&spec(), &a).overrun, "without a limit the normal schedule applies");
    }
}
