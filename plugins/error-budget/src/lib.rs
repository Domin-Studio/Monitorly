//! Tracks downtime from events and shows how much of the error budget is left.
//!
//! Storage, per organisation: `{org}/since` (when tracking began), `{org}/monitors` (known IDs) and
//! `{org}/m/{monitor}` (outages). Each monitor has its own key because events can arrive in parallel.

use monitorly_plugin_sdk::{
    prelude::*,
    time::format_date,
    ui::{Cell, Node, Tone, View, badge, progress, row, stat, text},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

struct ErrorBudget;

const DAY: i64 = 86_400_000;
const MAX_WINDOW_DAYS: i64 = 90;
const MAX_OUTAGES: usize = 1000;

#[derive(Deserialize)]
#[serde(default)]
struct Settings {
    target: f64,
    window_days: i64,
}

impl Default for Settings {
    fn default() -> Self {
        Self { target: 99.9, window_days: 30 }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Record {
    name: String,
    /// Start of the outage in progress.
    open: Option<i64>,
    /// Finished outages, oldest first.
    outages: Vec<(i64, i64)>,
}

struct Budget {
    uptime: f64,
    /// Percent of the budget left, 0 to 100.
    left: f64,
    down_ms: i64,
    allowed_ms: i64,
}

impl Record {
    fn budget(&self, s: &Settings, since: i64, now: i64) -> Budget {
        let window = s.window_days.clamp(1, MAX_WINDOW_DAYS) * DAY;
        let from = now - window;
        let open = self.open.map(|start| (start, now));
        let down_ms: i64 =
            self.outages.iter().chain(&open).map(|&(a, b)| (b.min(now) - a.max(from)).max(0)).sum();
        let allowed_ms = (window as f64 * (100.0 - s.target.clamp(0.0, 100.0)) / 100.0).round() as i64;
        let observed = (now - since.max(from)).max(1);
        let left = match (down_ms, allowed_ms) {
            (0, _) => 100.0,
            (_, 0) => 0.0,
            (d, a) => (100.0 - d as f64 * 100.0 / a as f64).max(0.0),
        };
        Budget {
            uptime: (100.0 - down_ms as f64 * 100.0 / observed as f64).max(0.0),
            left,
            down_ms,
            allowed_ms,
        }
    }
}

fn tone(left: f64) -> Tone {
    match left {
        l if l <= 0.0 => Tone::Down,
        l if l < 25.0 => Tone::Degraded,
        _ => Tone::Up,
    }
}

fn duration(ms: i64) -> String {
    let minutes = ms / 60_000;
    match (minutes / 1440, minutes / 60 % 24, minutes % 60) {
        (0, 0, 0) if ms > 0 => format!("{} s", ms / 1000),
        (0, 0, m) => format!("{m} min"),
        (0, h, m) => format!("{h} h {m} min"),
        (d, h, _) => format!("{d} d {h} h"),
    }
}

/// Percentages near 100 need more digits to mean anything, and must not round up to it.
fn percent(p: f64) -> String {
    if p >= 100.0 { "100%".into() } else { format!("{:.3}%", (p * 1000.0).floor() / 1000.0) }
}

fn storage<T>(r: Result<T, String>) -> Result<T> {
    r.map_err(Error::retryable)
}

/// When tracking began for this organisation; starts it if necessary.
fn since(org: &str, now: i64) -> Result<i64> {
    let key = format!("{org}/since");
    match storage(host::kv_get_json(&key))? {
        Some(t) => Ok(t),
        None => storage(host::kv_set_json(&key, &now)).map(|()| now),
    }
}

fn record_key(org: &str, monitor: &str) -> String {
    format!("{org}/m/{monitor}")
}

fn known(org: &str) -> Result<Vec<String>> {
    Ok(storage(host::kv_get_json(&format!("{org}/monitors")))?.unwrap_or_default())
}

impl Plugin for ErrorBudget {
    fn on_event(_: &Context, event: Event) -> Result<()> {
        let goes_down = match event.kind.as_str() {
            "monitor.down" | "heartbeat.missed" | "heartbeat.failed" => true,
            // Degraded means reachable, which ends an outage.
            "monitor.up" | "monitor.degraded" => false,
            _ => return Ok(()),
        };
        let Some(monitor) = event.monitor else { return Ok(()) };
        let org = &event.org_id;
        since(org, event.at)?;
        let mut ids = known(org)?;
        if !ids.contains(&monitor.id) {
            ids.push(monitor.id.clone());
            storage(host::kv_set_json(&format!("{org}/monitors"), &ids))?;
        }

        let key = record_key(org, &monitor.id);
        let mut r: Record = storage(host::kv_get_json(&key))?.unwrap_or_default();
        r.name = monitor.name;
        match (r.open, goes_down) {
            (None, true) => r.open = Some(event.at),
            (Some(start), false) => {
                r.open = None;
                r.outages.push((start, event.at.max(start)));
            }
            _ => {}
        }
        r.outages.retain(|(_, end)| *end > event.at - MAX_WINDOW_DAYS * DAY);
        let excess = r.outages.len().saturating_sub(MAX_OUTAGES);
        r.outages.drain(..excess);
        storage(host::kv_set_json(&key, &r))
    }

    fn render_widget(ctx: &Context, request: WidgetRequest) -> Result<View> {
        let (s, now): (Settings, _) = (ctx.settings()?, host::now_ms());
        let since = since(&request.org_id, now)?;
        let mut rows = Vec::new();
        for id in known(&request.org_id)? {
            if let Some(r) = storage(host::kv_get_json::<Record>(&record_key(&request.org_id, &id)))? {
                let b = r.budget(&s, since, now);
                if b.down_ms > 0 {
                    rows.push((r.name, b));
                }
            }
        }
        rows.sort_by(|a, b| a.1.left.total_cmp(&b.1.left).then(b.1.down_ms.cmp(&a.1.down_ms)));
        let spent = rows.iter().filter(|(_, b)| b.left <= 0.0).count();
        let mut nodes = vec![row(vec![
            stat("Target", format!("{}%", s.target), Tone::Neutral),
            stat("Budgets used up", spent.to_string(), if spent > 0 { Tone::Down } else { Tone::Up }),
        ])];
        if rows.is_empty() {
            nodes.push(text(format!("No downtime recorded since {}.", format_date(since))));
        } else {
            nodes.push(Node::Table {
                columns: vec!["Monitor".into(), "Uptime".into(), "Down for".into(), "Budget left".into()],
                rows: rows
                    .into_iter()
                    .take(10)
                    .map(|(name, b)| {
                        vec![
                            Cell::new(name.chars().take(200).collect::<String>()),
                            Cell::new(percent(b.uptime)),
                            Cell::new(duration(b.down_ms)),
                            Cell::new(format!("{:.0}%", b.left.floor())).tone(tone(b.left)),
                        ]
                    })
                    .collect(),
            });
        }
        if now - since < s.window_days * DAY {
            nodes.push(text(format!(
                "Tracking since {}; the window is {} days.",
                format_date(since),
                s.window_days
            )));
        }
        Ok(View::new(nodes))
    }

    fn render_status(ctx: &Context, request: StatusRequest) -> Result<View> {
        #[derive(Deserialize)]
        struct Config {
            monitor_id: String,
            #[serde(default)]
            label: String,
            #[serde(default)]
            target: Option<f64>,
        }
        let c: Config = request.config()?;
        let mut s: Settings = ctx.settings()?;
        s.target = c.target.unwrap_or(s.target);
        let now = host::now_ms();
        let since = since(&request.org_id, now)?;
        let record: Record =
            storage(host::kv_get_json(&record_key(&request.org_id, &c.monitor_id)))?.unwrap_or_default();
        let b = record.budget(&s, since, now);
        let label = match (c.label.is_empty(), record.name.is_empty()) {
            (false, _) => c.label,
            (true, false) => record.name,
            _ => "Error budget".into(),
        };
        let headline = if b.left <= 0.0 { "Budget used up" } else { "Within budget" };
        Ok(View::new([
            row(vec![
                stat(format!("{label}: uptime"), percent(b.uptime), tone(b.left)),
                stat("Objective", format!("{}%", s.target), Tone::Neutral),
                badge(headline, tone(b.left)),
            ]),
            progress(
                "Error budget left",
                b.left,
                tone(b.left),
                Some(format!("{} of {} used", duration(b.down_ms), duration(b.allowed_ms))),
            ),
            text(format!("Measured since {}.", format_date(since.max(now - s.window_days * DAY)))),
        ]))
    }

    fn run_action(_: &Context, request: ActionRequest) -> Result<Value> {
        #[derive(Deserialize)]
        struct Reset {
            monitor_id: String,
        }
        let r: Reset = request.input()?;
        storage(host::kv_delete(&record_key(&request.org_id, &r.monitor_id)))?;
        let ids: Vec<_> = known(&request.org_id)?.into_iter().filter(|id| *id != r.monitor_id).collect();
        storage(host::kv_set_json(&format!("{}/monitors", request.org_id), &ids))?;
        Ok(json!({ "result": "reset" }))
    }
}

export_plugin!(ErrorBudget);

#[cfg(test)]
mod tests {
    use super::*;

    const T0: i64 = 1_767_225_600_000;
    const MIN: i64 = 60_000;

    fn event(kind: &str, at: i64, id: &str) {
        let e = Event {
            kind: kind.into(),
            at,
            org_id: "org".into(),
            monitor: Some(EventMonitor { id: id.into(), name: format!("Name {id}"), ..Default::default() }),
            ..Default::default()
        };
        ErrorBudget::on_event(&Context::default(), e).unwrap();
    }

    fn widget(org: &str) -> String {
        let r = WidgetRequest { widget: "budgets".into(), org_id: org.into() };
        serde_json::to_string(&ErrorBudget::render_widget(&Context::default(), r).unwrap()).unwrap()
    }

    #[test]
    fn budget_arithmetic() {
        let s = Settings { target: 99.0, window_days: 10 }; // 144 minutes
        let r = Record {
            open: Some(T0 - 36 * MIN),
            outages: vec![(T0 - 20 * DAY, T0 - 10 * DAY + 36 * MIN)],
            ..Default::default()
        };
        let b = r.budget(&s, T0 - 90 * DAY, T0);
        assert_eq!(
            (b.down_ms, b.allowed_ms, b.left),
            (72 * MIN, 144 * MIN, 50.0),
            "only the part inside the window"
        );
        assert!((b.uptime - 99.5).abs() < 1e-9);
        let perfect = Settings { target: 100.0, window_days: 10 };
        assert_eq!(r.budget(&perfect, T0 - DAY, T0).left, 0.0);
        assert_eq!(Record::default().budget(&perfect, T0 - DAY, T0).left, 100.0);
    }

    #[test]
    fn follows_events_and_separates_organisations() {
        let m = testing::MockHost::new().now(T0 + DAY).install();
        event("monitor.up", T0, "a");
        event("monitor.down", T0 + MIN, "a");
        event("monitor.down", T0 + 2 * MIN, "a");
        event("monitor.degraded", T0 + 11 * MIN, "a");
        event("monitor.down", T0 + DAY - 60 * MIN, "b");
        event("incident.created", T0, "c");
        assert_eq!(
            m.stored("org/m/a").unwrap(),
            json!({"name": "Name a", "open": null, "outages": [[T0 + MIN, T0 + 11 * MIN]]}).to_string()
        );
        let w = widget("org");
        assert!(
            w.contains("10 min") && w.contains("1 h 0 min") && w.contains("Tracking since 2026-01-01"),
            "{w}"
        );
        assert!(w.find("Name b") < w.find("Name a"), "worst first");
        assert!(widget("other").contains("No downtime recorded"));
    }

    #[test]
    fn status_component_and_reset() {
        let _m = testing::MockHost::new().now(T0 + 10 * DAY).install();
        event("monitor.down", T0, "a");
        event("monitor.up", T0 + 60 * MIN, "a");
        let render = || {
            let c = json!({"monitor_id": "a", "label": "Checkout"});
            let v = ErrorBudget::render_status(&Context::default(), StatusRequest::new("budget", "org", c))
                .unwrap();
            serde_json::to_string(&v).unwrap()
        };
        let s = render();
        assert!(
            s.contains("Budget used up")
                && s.contains("1 h 0 min of 43 min used")
                && s.contains("Checkout: uptime"),
            "{s}"
        );
        let mut reset = ActionRequest::new("reset", json!({"monitor_id": "a"}));
        reset.org_id = "org".into();
        ErrorBudget::run_action(&Context::default(), reset).unwrap();
        assert!(render().contains("Within budget"));
        assert!(widget("org").contains("No downtime recorded"));
    }

    #[test]
    fn formatting() {
        assert_eq!((percent(99.99999), percent(100.0)), ("99.999%".into(), "100%".into()));
        assert_eq!(
            (duration(5000), duration(0), duration(26 * 60 * MIN)),
            ("5 s".into(), "0 min".into(), "1 d 2 h".into())
        );
    }
}
