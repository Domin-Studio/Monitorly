//! Monitor rows, uptime bars, service groups and uptime figures.

use std::{collections::HashMap, fmt::Write};

use chrono::NaiveDate;
use monitorly_core::model::MonitorStatus;

use super::{Cx, icons::reference, tone, worst};
use crate::{data::*, html::esc, i18n::fill, schema::*, validate::PERIODS};

/// More bars than this blur together, so longer ranges group several days into one bar.
const MAX_BARS: usize = 90;

pub struct ListOptions {
    pub bars: bool,
    pub days: u16,
    pub uptime: bool,
    pub latency: bool,
    pub compact: bool,
    /// Heading level of each monitor name.
    pub level: u8,
}

/// Dates repeat for every monitor, so their text is formatted once per list.
type Dates = HashMap<String, String>;

pub fn list(cx: &Cx, title: &str, monitors: &[MonitorRef], o: &ListOptions) -> Option<String> {
    let rows = rows(cx, monitors, o)?;
    let label = if title.trim().is_empty() {
        format!("<h2 class=\"vh\">{}</h2>", cx.l.services)
    } else {
        cx.title(title)
    };
    Some(format!("{label}{rows}"))
}

fn rows(cx: &Cx, monitors: &[MonitorRef], o: &ListOptions) -> Option<String> {
    let days = usize::from(o.days.clamp(1, 365));
    let mut dates = Dates::new();
    let mut out = String::with_capacity(monitors.len() * if o.bars { 5000 } else { 400 });
    _ = write!(
        out,
        "<ul class=\"monitors{}{}\">",
        if o.compact { " compact" } else { "" },
        if o.bars { "" } else { " plain" }
    );
    let mut any = false;
    for r in monitors {
        let Some(m) = cx.data.monitors.get(&r.id) else {
            // Deleted or not public; only the editor needs to know.
            if cx.opts.editor {
                let name = if r.label.is_empty() { "Unavailable monitor" } else { &r.label };
                _ = write!(out, "<li class=\"mon unknown\">{} (no longer available)</li>", esc(name));
                any = true;
            }
            continue;
        };
        any = true;
        row(cx, &mut out, r, m, o, days, &mut dates);
    }
    out.push_str("</ul>");
    if o.bars {
        scale(cx, &mut out, days);
    }
    any.then_some(out)
}

fn row(
    cx: &Cx,
    out: &mut String,
    r: &MonitorRef,
    m: &PublicMonitor,
    o: &ListOptions,
    days: usize,
    dates: &mut Dates,
) {
    let name = if r.label.trim().is_empty() { &m.name } else { &r.label };
    _ = write!(
        out,
        "<li class=\"mon\"><div class=\"mon-top\"><h{0} class=\"mon-name\">{1}</h{0}><div class=\"mon-side\">",
        o.level,
        esc(name)
    );
    if let Some(ms) = m.latency_ms.filter(|_| o.latency) {
        _ = write!(
            out,
            "<span class=\"num lat\"><span class=\"vh\">{} </span>{}</span>",
            cx.l.response_time,
            cx.f.latency(ms)
        );
    }
    if o.uptime
        && let Some(pct) = uptime(m, days)
    {
        _ = write!(
            out,
            "<span class=\"num pct\"><span class=\"vh\">{} </span>{}</span>",
            cx.l.uptime,
            cx.f.percent(pct)
        );
    }
    _ = write!(out, "{}</div></div>", cx.status(m.status));
    if !r.description.trim().is_empty() {
        _ = write!(out, "<p class=\"mon-desc\">{}</p>", esc(&r.description));
    }
    if o.bars {
        bars(cx, out, m, days, dates);
    }
    out.push_str("</li>");
}

/// Stored figure for standard periods, otherwise the mean of the days shown.
fn uptime(m: &PublicMonitor, days: usize) -> Option<f64> {
    m.uptime.get(&(days as u16)).copied().flatten().or_else(|| {
        let recent = &m.days[m.days.len().saturating_sub(days)..];
        mean(recent.iter().filter_map(|d| d.uptime_pct))
    })
}

fn mean(values: impl Iterator<Item = f64>) -> Option<f64> {
    let (sum, n) = values.filter(|v| v.is_finite()).fold((0.0, 0u32), |(s, n), v| (s + v, n + 1));
    (n > 0).then(|| sum / f64::from(n))
}

/// One bar per day. Severity shows as height and colour, so it survives colour blindness and print.
fn bars(cx: &Cx, out: &mut String, m: &PublicMonitor, days: usize, dates: &mut Dates) {
    let recent = &m.days[m.days.len().saturating_sub(days)..];
    let group = days.div_ceil(MAX_BARS);
    let slots = days.div_ceil(group);
    // Group from today backwards so the last bar always ends today.
    let mut groups: Vec<&[DayUptime]> = recent.rchunks(group).collect();
    groups.reverse();

    let mut cells = String::with_capacity(slots * 48);
    for _ in groups.len()..slots {
        cells.push_str("<i class=\"n\"></i>");
    }
    let mut worst_days: Vec<(i64, String)> = Vec::new();
    for days in groups {
        let when = span(cx, days, dates);
        let down: i64 = days.iter().map(|d| d.downtime_ms.max(0)).sum();
        let (class, text) = match mean(days.iter().filter_map(|d| d.uptime_pct)) {
            None => (" class=\"n\"", cx.l.no_data.to_owned()),
            Some(pct) if pct >= 99.999 && down < 1000 => ("", cx.l.no_downtime.to_owned()),
            Some(pct) => {
                let mut text = cx.f.percent(pct);
                if down >= 1000 {
                    _ = write!(text, ", {}", fill(cx.l.down_for, cx.f.duration(down)));
                    worst_days.push((down, format!("{when}: {text}")));
                }
                // Around 45 minutes of a day separates a hiccup from an outage.
                (if pct >= 97.0 { " class=\"g\"" } else { " class=\"x\"" }, text)
            }
        };
        _ = write!(cells, "<i{class} title=\"{when}: {text}\"></i>");
    }

    worst_days.sort_by_key(|(down, _)| std::cmp::Reverse(*down));
    let period = fill(cx.l.last_days, days);
    let mut label = match uptime(m, days) {
        Some(pct) => format!("{} – {period}: {}", cx.l.uptime, cx.f.percent(pct)),
        None => format!("{} – {period}: {}", cx.l.uptime, cx.l.no_data),
    };
    for (_, day) in worst_days.iter().take(5) {
        _ = write!(label, "; {day}");
    }
    _ = write!(
        out,
        "<div class=\"bars{}\" role=\"img\" aria-label=\"{}\">{cells}</div>",
        many(slots),
        esc(&label)
    );
}

/// Only full-length strips are thinned out in narrow columns.
fn many(slots: usize) -> &'static str {
    if slots > 60 { " many" } else { "" }
}

/// Escaped date, or date range for grouped days.
fn span(cx: &Cx, days: &[DayUptime], dates: &mut Dates) -> String {
    let mut date = |d: &DayUptime| {
        if let Some(text) = dates.get(&d.date) {
            return text.clone();
        }
        let text = match NaiveDate::parse_from_str(&d.date, "%Y-%m-%d") {
            Ok(day) => cx.f.date_short(day),
            Err(_) => esc(&d.date),
        };
        dates.insert(d.date.clone(), text.clone());
        text
    };
    match days {
        [] => String::new(),
        [one] => date(one),
        [first, .., last] => format!("{} – {}", date(first), date(last)),
    }
}

/// `90 days ago ——— Today`, with alternatives for strips shortened by the stylesheet.
fn scale(cx: &Cx, out: &mut String, days: usize) {
    let group = days.div_ceil(MAX_BARS);
    let slots = days.div_ceil(group);
    let ago = |n: usize| fill(cx.l.days_ago, n);
    _ = write!(
        out,
        "<div class=\"scale{}\" aria-hidden=\"true\"><span><span class=\"d90\">{}</span>",
        many(slots),
        ago(days)
    );
    if slots > 60 {
        _ = write!(
            out,
            "<span class=\"d60\">{}</span><span class=\"d30\">{}</span>",
            ago(60 * group),
            ago(30 * group)
        );
    }
    _ = write!(out, "</span><span>{}</span></div>", cx.l.today);
}

pub fn groups(cx: &Cx, groups: &[ServiceGroup], bars: bool, days: u16) -> Option<String> {
    let mut out = format!("<h2 class=\"vh\">{}</h2>", cx.l.services);
    let start = out.len();
    for group in groups {
        let known = group.monitors.iter().filter_map(|m| cx.data.monitors.get(&m.id));
        let count = known.clone().count();
        if count == 0 && !cx.opts.editor {
            continue;
        }
        let status = worst(known.map(|m| m.status)).unwrap_or(MonitorStatus::Pending);
        // A collapsed group still opens when it hides a problem.
        let open = !group.collapsed || matches!(status, MonitorStatus::Down | MonitorStatus::Degraded);
        let options = ListOptions { bars, days, uptime: bars, latency: false, compact: false, level: 4 };
        _ = write!(
            out,
            "<details class=\"group\"{}><summary>{}<h3>{}</h3><span class=\"count\">{count}</span>{}</summary><div class=\"group-body\">{}</div></details>",
            if open { " open" } else { "" },
            reference("chevron", "chev"),
            esc(&group.name),
            cx.status(status),
            rows(cx, &group.monitors, &options).unwrap_or_default(),
        );
    }
    (out.len() > start).then_some(out)
}

pub fn stats(cx: &Cx, title: &str, ids: &[String], periods: &[u16]) -> Option<String> {
    let mut periods: Vec<u16> = periods.iter().copied().filter(|p| PERIODS.contains(p)).collect();
    periods.dedup();
    let all: Vec<&PublicMonitor> = if ids.is_empty() {
        cx.data
            .monitors
            .values()
            .filter(|m| cx.referenced.is_empty() || cx.referenced.contains(&m.id))
            .collect()
    } else {
        ids.iter().filter_map(|id| cx.data.monitors.get(id)).collect()
    };
    if all.is_empty() || periods.is_empty() {
        return None;
    }
    let label = |p: u16| if p == 1 { cx.l.last_24h.to_owned() } else { fill(cx.l.last_days, p) };
    let figure = |v: Option<f64>| v.map_or_else(|| "–".to_owned(), |v| cx.f.percent(v));
    let value = |m: &PublicMonitor, p: u16| m.uptime.get(&p).copied().flatten();
    let mut out = if title.trim().is_empty() {
        format!("<h2 class=\"vh\">{}</h2>", cx.l.uptime)
    } else {
        cx.title(title)
    };
    if ids.len() < 2 {
        // Two rows of two read better than a lone last figure.
        _ = write!(out, "<dl class=\"stats{}\">", if periods.len() == 4 { " even" } else { "" });
        for p in periods {
            let v = mean(all.iter().filter_map(|m| value(m, p)));
            _ = write!(out, "<div><dt>{}</dt><dd>{}</dd></div>", label(p), figure(v));
        }
        out.push_str("</dl>");
    } else {
        // Several named monitors are compared side by side.
        _ = write!(
            out,
            "<div class=\"scroll\" tabindex=\"0\" role=\"region\" aria-label=\"{0}\"><table class=\"fig\"><thead><tr><th scope=\"col\">{1}</th>",
            cx.l.uptime, cx.l.service
        );
        for p in &periods {
            _ = write!(out, "<th scope=\"col\">{}</th>", label(*p));
        }
        out.push_str("</tr></thead><tbody>");
        for m in all {
            let name = cx.names.get(m.id.as_str()).copied().unwrap_or(&m.name);
            _ = write!(out, "<tr><th scope=\"row\">{}</th>", esc(name));
            for p in &periods {
                _ = write!(out, "<td>{}</td>", figure(value(m, *p)));
            }
            out.push_str("</tr>");
        }
        out.push_str("</tbody></table></div>");
    }
    Some(out)
}

pub struct OverallText<'a> {
    pub up: &'a str,
    pub degraded: &'a str,
    pub down: &'a str,
    pub maintenance: &'a str,
}

pub fn overall(cx: &Cx, variant: &str, text: &OverallText, updated: bool) -> String {
    let status = cx.overall;
    let shown =
        cx.data.monitors.values().filter(|m| cx.referenced.is_empty() || cx.referenced.contains(&m.id));
    let all_down = shown.clone().all(|m| m.status == MonitorStatus::Down);
    let (custom, default) = match status {
        MonitorStatus::Up => (text.up, cx.l.all_up),
        MonitorStatus::Degraded => (text.degraded, cx.l.some_degraded),
        MonitorStatus::Down => (text.down, if all_down { cx.l.all_down } else { cx.l.some_down }),
        MonitorStatus::Maintenance => (text.maintenance, cx.l.in_maintenance),
        MonitorStatus::Pending => ("", cx.l.waiting),
        MonitorStatus::Paused => ("", cx.l.all_paused),
    };
    let headline = if custom.trim().is_empty() { default } else { custom };
    let mut out = format!(
        "<div class=\"overall v-{} {}\">{}<h2>{}</h2>",
        match variant {
            v @ ("card" | "text") => v,
            _ => "banner",
        },
        tone(status),
        reference(status.as_str(), "icon"),
        esc(headline),
    );
    if updated {
        let now = cx.now();
        let time = cx.stamp(now, &format!("{} {}", cx.f.time(now), cx.f.zone(now)));
        _ = write!(out, "<p class=\"overall-when\">{}</p>", fill(cx.l.updated, time));
    }
    let affected: Vec<String> = match status {
        MonitorStatus::Down | MonitorStatus::Degraded if !all_down => shown
            .filter(|m| matches!(m.status, MonitorStatus::Down | MonitorStatus::Degraded))
            .map(|m| m.id.clone())
            .collect(),
        MonitorStatus::Maintenance => {
            shown.filter(|m| m.status == MonitorStatus::Maintenance).map(|m| m.id.clone()).collect()
        }
        _ => vec![],
    };
    if let Some(names) = cx.affected(&affected) {
        _ = write!(out, "<p class=\"overall-sub\">{}</p>", esc(&fill(cx.l.affects, names)));
    }
    out.push_str("</div>");
    out
}
