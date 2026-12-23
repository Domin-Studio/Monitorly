//! Response time chart as inline SVG. Labels are HTML beside the plot so they keep their size while
//! the plot stretches to the width of its column.

use std::fmt::Write;

use monitorly_core::Millis;

use super::Cx;
use crate::{
    data::{LatencyPoint, PublicMonitor},
    html::esc,
    i18n::fill,
    validate::{CHART_HOURS, MAX_CHART_MONITORS},
};

const W: f64 = 1000.0;
const H: f64 = 100.0;
const ROWS: u32 = 4;
/// Hover columns; each holds the values of one stretch of time.
const COLUMNS: usize = 48;
/// More points than this turn the line into noise at typical widths.
const MAX_POINTS: usize = 180;

struct Series<'a> {
    name: &'a str,
    /// Position from 0 to 1 and value; `None` breaks the line.
    points: Vec<(f64, Option<f64>)>,
}

impl Series<'_> {
    fn values(&self) -> impl Iterator<Item = f64> {
        self.points.iter().filter_map(|(_, v)| *v)
    }

    fn average(&self) -> f64 {
        let n = self.values().count().max(1);
        self.values().sum::<f64>() / n as f64
    }

    fn peak(&self) -> f64 {
        self.values().fold(0.0, f64::max)
    }
}

/// Points inside the window, thinned to [`MAX_POINTS`], with a break wherever samples are missing.
fn series<'a>(name: &'a str, m: &PublicMonitor, from: Millis, to: Millis) -> Series<'a> {
    let window: Vec<&LatencyPoint> = m.latency.iter().filter(|p| (from..=to).contains(&p.at)).collect();
    let mut steps: Vec<Millis> = window.windows(2).map(|w| w[1].at - w[0].at).filter(|d| *d > 0).collect();
    steps.sort_unstable();
    let gap = steps.get(steps.len() / 2).map_or(Millis::MAX, |median| median * 5 / 2);
    let size = window.len().div_ceil(MAX_POINTS).max(1);
    let x = |at: Millis| (at - from) as f64 / (to - from) as f64;
    let mut points = Vec::with_capacity(window.len() / size + 8);
    let mut last: Option<Millis> = None;
    for bucket in window.chunks(size) {
        if last.is_some_and(|l| bucket[0].at - l > gap) {
            points.push((x(bucket[0].at), None));
        }
        last = bucket.last().map(|p| p.at);
        let values: Vec<f64> =
            bucket.iter().filter_map(|p| p.avg_ms).filter(|v| v.is_finite() && *v >= 0.0).collect();
        let mean = (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64);
        points.push((x(bucket[bucket.len() / 2].at), mean));
    }
    Series { name, points }
}

/// Smallest round step for which [`ROWS`] steps cover `max`.
fn step(max: f64) -> f64 {
    let raw = (max / f64::from(ROWS)).max(0.25);
    let magnitude = 10f64.powf(raw.log10().floor());
    [1.0, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 7.5, 10.0]
        .map(|n| n * magnitude)
        .into_iter()
        .find(|s| *s >= raw)
        .unwrap_or(raw)
}

fn paths(points: &[(f64, Option<f64>)], top: f64) -> (String, String) {
    let (mut line, mut area) = (String::new(), String::new());
    for run in points.split(|(_, v)| v.is_none()).filter(|r| !r.is_empty()) {
        let at = |(x, v): &(f64, Option<f64>)| (x * W, H - v.unwrap_or(0.0) / top * H);
        for (i, p) in run.iter().enumerate() {
            let (x, y) = at(p);
            _ = write!(line, "{}{x:.1} {y:.1}", if i == 0 { 'M' } else { 'L' });
        }
        if run.len() == 1 {
            // A lone sample still shows, as a dot drawn by the round line cap.
            line.push_str("h.1");
        } else {
            let (first, last) = (at(&run[0]).0, at(&run[run.len() - 1]).0);
            _ = write!(area, "M{first:.1} {H}");
            for p in run {
                let (x, y) = at(p);
                _ = write!(area, "L{x:.1} {y:.1}");
            }
            _ = write!(area, "L{last:.1} {H}Z");
        }
    }
    (line, area)
}

pub fn render(cx: &Cx, title: &str, ids: &[String], hours: u16) -> Option<String> {
    let hours = if CHART_HOURS.contains(&hours) { hours } else { 24 };
    let to = cx.now();
    let from = to - Millis::from(hours) * 3_600_000;
    let all: Vec<Series> = ids
        .iter()
        .take(MAX_CHART_MONITORS)
        .filter_map(|id| cx.data.monitors.get(id))
        .map(|m| series(cx.names.get(m.id.as_str()).copied().unwrap_or(&m.name), m, from, to))
        .filter(|s| s.values().next().is_some())
        .collect();
    if all.is_empty() {
        return None;
    }
    let step = step(all.iter().map(Series::peak).fold(0.0, f64::max));
    let top = step * f64::from(ROWS);
    let period = if hours == 24 { cx.l.last_24h.to_owned() } else { fill(cx.l.last_days, hours / 24) };
    let single = (all.len() == 1).then(|| &all[0]);
    let summary = |s: &Series| {
        format!("{} {} · {} {}", cx.l.average, cx.f.latency(s.average()), cx.l.peak, cx.f.latency(s.peak()))
    };

    let heading = if title.trim().is_empty() {
        format!("<h2 class=\"vh\">{}</h2>", cx.l.response_time)
    } else {
        cx.title(title)
    };
    let mut out = format!("<div class=\"chart-top\">{heading}<p>{period}");
    if let Some(s) = single {
        _ = write!(out, " · {}", summary(s));
    }
    let label: Vec<String> = all.iter().map(|s| format!("{}: {}", s.name, summary(s))).collect();
    out.push_str("</p></div><div class=\"chart\"><div class=\"chart-y\" aria-hidden=\"true\">");
    for i in (0..=ROWS).rev() {
        _ = write!(out, "<span>{}</span>", axis(cx, step * f64::from(i)));
    }
    _ = write!(
        out,
        "</div><div class=\"plot\"><svg viewBox=\"0 0 {W} {H}\" preserveAspectRatio=\"none\" role=\"img\" aria-label=\"{}\">",
        esc(&format!("{}, {period}. {}", cx.l.response_time, label.join(". ")))
    );
    for i in 0..=ROWS {
        let y = f64::from(i) * H / f64::from(ROWS);
        _ = write!(out, "<line x1=\"0\" x2=\"{W}\" y1=\"{y}\" y2=\"{y}\"/>");
    }
    for (i, s) in all.iter().enumerate() {
        let (line, area) = paths(&s.points, top);
        if single.is_some() {
            _ = write!(out, "<path class=\"area c1\" d=\"{area}\"/>");
        }
        _ = write!(out, "<path class=\"c{}\" d=\"{line}\"/>", i + 1);
    }
    out.push_str("</svg>");
    hits(cx, &mut out, &all, from, to, hours);
    out.push_str("</div><div class=\"chart-x\" aria-hidden=\"true\">");
    for i in 0..=4 {
        _ = write!(out, "<span>{}</span>", esc(&cx.f.tick(from + (to - from) / 4 * i, hours)));
    }
    out.push_str("</div></div>");
    if single.is_none() {
        legend(cx, &mut out, &all);
    }
    Some(out)
}

fn axis(cx: &Cx, ms: f64) -> String {
    if ms >= 1000.0 { format!("{} s", cx.f.number(ms / 1000.0)) } else { format!("{} ms", cx.f.number(ms)) }
}

fn hits(cx: &Cx, out: &mut String, all: &[Series], from: Millis, to: Millis, hours: u16) {
    out.push_str("<div class=\"hits\" aria-hidden=\"true\">");
    let mut cells = vec![vec![(0.0, 0u32); all.len()]; COLUMNS];
    for (si, s) in all.iter().enumerate() {
        for (x, v) in &s.points {
            if let Some(v) = v {
                let cell = &mut cells[((x * COLUMNS as f64) as usize).min(COLUMNS - 1)][si];
                *cell = (cell.0 + v, cell.1 + 1);
            }
        }
    }
    for (i, cell) in cells.iter().enumerate() {
        let start = from + (to - from) / COLUMNS as Millis * i as Millis;
        let mut text = if hours == 24 {
            cx.f.time(start)
        } else {
            format!("{} {}", cx.f.date_short(cx.f.day(start)), cx.f.time(start))
        };
        text.push_str(": ");
        let values: Vec<String> = cell
            .iter()
            .zip(all)
            .filter(|((_, n), _)| *n > 0)
            .map(|((sum, n), s)| {
                let v = cx.f.latency(sum / f64::from(*n));
                if all.len() == 1 { v } else { format!("{} {v}", s.name) }
            })
            .collect();
        text.push_str(&if values.is_empty() { cx.l.no_data.to_owned() } else { values.join(", ") });
        _ = write!(out, "<i title=\"{}\"></i>", esc(&text));
    }
    out.push_str("</div>");
}

fn legend(cx: &Cx, out: &mut String, all: &[Series]) {
    _ = write!(
        out,
        "<table class=\"fig legend\"><thead><tr><th scope=\"col\">{}</th><th scope=\"col\">{}</th><th scope=\"col\">{}</th></tr></thead><tbody>",
        cx.l.service, cx.l.average, cx.l.peak
    );
    for (i, s) in all.iter().enumerate() {
        _ = write!(
            out,
            "<tr><th scope=\"row\"><span><svg class=\"key\" viewBox=\"0 0 26 8\" aria-hidden=\"true\"><path class=\"c{}\" d=\"M1 4h24\"/></svg>{}</span></th><td>{}</td><td>{}</td></tr>",
            i + 1,
            esc(s.name),
            cx.f.latency(s.average()),
            cx.f.latency(s.peak())
        );
    }
    out.push_str("</tbody></table>");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(latency: Vec<LatencyPoint>) -> PublicMonitor {
        PublicMonitor {
            id: "a".into(),
            name: "a".into(),
            status: monitorly_core::model::MonitorStatus::Up,
            latency_ms: None,
            days: vec![],
            uptime: Default::default(),
            latency,
        }
    }

    #[test]
    fn steps_cover_the_maximum() {
        for max in [0.0, 0.4, 3.0, 99.0, 100.0, 123.0, 4_321.0, 1e9] {
            let s = step(max);
            assert!(s.is_finite() && s * 4.0 >= max && s > 0.0, "{max}: {s}");
        }
        assert_eq!(step(190.0), 50.0);
    }

    #[test]
    fn missing_samples_break_the_line() {
        let at = |at, v| LatencyPoint { at, avg_ms: v };
        let m = monitor(vec![
            at(0, Some(1.0)),
            at(10, Some(2.0)),
            at(20, None),
            at(30, Some(2.0)),
            at(90, Some(1.0)),
            at(100, Some(f64::NAN)),
        ]);
        let s = series("a", &m, 0, 100);
        let (line, area) = paths(&s.points, 4.0);
        assert_eq!(line.matches('M').count(), 3, "{line}");
        assert_eq!(line.matches("h.1").count(), 2, "{line}");
        assert_eq!(area.matches('Z').count(), 1);
        assert!(!line.contains("NaN"));
    }

    #[test]
    fn long_series_are_thinned() {
        let m = monitor((0..5000).map(|at| LatencyPoint { at, avg_ms: Some(1.0) }).collect());
        let s = series("a", &m, 0, 5000);
        assert!(s.points.len() <= MAX_POINTS && s.points.iter().all(|p| p.1.is_some()));
    }
}
