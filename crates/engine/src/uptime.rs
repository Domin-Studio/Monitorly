//! Exact uptime from status periods.
//!
//! Uptime is measured in time, not in counted checks: retries, several locations or a changed interval
//! would otherwise skew it. Paused, pending and maintenance time is excluded.

use monitorly_core::{Millis, model::MonitorStatus};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Period {
    pub status: MonitorStatus,
    pub start: Millis,
    pub end: Option<Millis>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Uptime {
    pub observed_ms: Millis,
    pub downtime_ms: Millis,
    pub outages: i64,
}

impl Uptime {
    pub fn percent(&self) -> Option<f64> {
        (self.observed_ms > 0)
            .then(|| 100.0 * (self.observed_ms - self.downtime_ms) as f64 / self.observed_ms as f64)
    }

    pub fn add(&mut self, o: &Uptime) {
        self.observed_ms += o.observed_ms;
        self.downtime_ms += o.downtime_ms;
        self.outages += o.outages;
    }
}

/// Uptime within `[from, to)`. Open periods last until `now`.
pub fn measure(periods: &[Period], from: Millis, to: Millis, now: Millis) -> Uptime {
    let mut u = Uptime::default();
    for p in periods {
        let ms = p.end.unwrap_or(now).min(to) - p.start.max(from);
        if ms <= 0 {
            continue;
        }
        match p.status {
            MonitorStatus::Up | MonitorStatus::Degraded => u.observed_ms += ms,
            MonitorStatus::Down => {
                u.observed_ms += ms;
                u.downtime_ms += ms;
                u.outages += 1;
            }
            _ => {}
        }
    }
    u
}

#[cfg(test)]
mod tests {
    use super::*;
    use MonitorStatus::*;

    #[test]
    fn clips_to_the_window_and_ignores_unobserved_time() {
        let p = |status, start, end| Period { status, start, end };
        let ps =
            [p(Up, 0, Some(100)), p(Maintenance, 100, Some(200)), p(Down, 200, Some(250)), p(Up, 250, None)];
        let u = measure(&ps, 50, 1000, 300);
        assert_eq!(u, Uptime { observed_ms: 150, downtime_ms: 50, outages: 1 });
        assert!((u.percent().unwrap() - 66.666).abs() < 0.01);
        assert_eq!(measure(&ps, 400, 500, 300).percent(), None);
        assert_eq!(measure(&ps, 110, 190, 300).percent(), None);
    }
}
