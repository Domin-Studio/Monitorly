//! Incidents, maintenance windows and provider announcements.

use std::fmt::Write;

use chrono::{Days, NaiveDate};
use monitorly_core::Millis;

use super::{Cx, icons::reference, in_progress, is_active};
use crate::{
    data::*,
    html::{esc, safe_id},
    i18n::fill,
    markdown,
    schema::BlockKind,
};

const DAY_MS: Millis = 86_400_000;

/// Translated name for a known state, otherwise the state itself made readable.
fn state(cx: &Cx, s: &str) -> String {
    let l = &cx.l;
    let known = match s {
        "investigating" => l.investigating,
        "identified" => l.identified,
        "monitoring" => l.monitoring,
        "resolved" => l.resolved,
        "minor" => l.minor,
        "major" => l.major,
        "critical" => l.critical,
        "scheduled" => l.scheduled,
        "in_progress" => l.in_progress,
        "completed" => l.completed,
        "cancelled" => l.cancelled,
        "active" => l.active,
        "incident" => l.incident,
        "maintenance" => l.maintenance,
        other => {
            let text = other.replace('_', " ");
            let mut chars = text.chars();
            let first: String = chars.next().into_iter().flat_map(char::to_uppercase).collect();
            return esc(&format!("{first}{}", chars.as_str()));
        }
    };
    known.to_owned()
}

/// `(tone class, icon)` for a severity.
fn severity(s: &str) -> (&'static str, &'static str) {
    if s == "minor" { ("t-degraded", "degraded") } else { ("t-down", "down") }
}

fn meta(parts: &[Option<String>]) -> String {
    let mut out = String::from("<p class=\"meta\">");
    for part in parts.iter().flatten() {
        _ = write!(out, "<span>{part}</span>");
    }
    out.push_str("</p>");
    out
}

fn updates(cx: &Cx, updates: &[PublicUpdate]) -> String {
    let mut out = String::from("<ol class=\"upd\">");
    for u in updates {
        _ = write!(
            out,
            "<li><p class=\"state\"><b>{}</b> <span class=\"when\">{}</span></p><div class=\"md\">{}</div></li>",
            state(cx, &u.status),
            cx.time(u.at),
            markdown::render(&u.message, 4, !cx.opts.editor)
        );
    }
    out.push_str("</ol>");
    out
}

/// The latest update in full, earlier ones behind a disclosure.
fn timeline(cx: &Cx, all: &[PublicUpdate]) -> String {
    let Some((latest, earlier)) = all.split_first() else { return String::new() };
    let mut out = updates(cx, std::slice::from_ref(latest));
    if !earlier.is_empty() {
        _ = write!(
            out,
            "<details class=\"more\"><summary>{}{}</summary>{}</details>",
            reference("chevron", "chev"),
            fill(cx.l.earlier_updates, earlier.len()),
            updates(cx, earlier)
        );
    }
    out
}

fn affects(cx: &Cx, monitors: &[String]) -> Option<String> {
    cx.affected(monitors).map(|names| esc(&fill(cx.l.affects, names)))
}

pub fn active(cx: &Cx, title: &str, show_empty: bool) -> Option<String> {
    let open: Vec<_> = cx.data.incidents.iter().filter(|i| is_active(i)).collect();
    if open.is_empty() && !show_empty {
        return None;
    }
    let mut out = if title.trim().is_empty() {
        format!("<h2 class=\"vh\">{}</h2>", cx.l.active_incidents)
    } else {
        cx.title(title)
    };
    if open.is_empty() {
        _ = write!(out, "<p class=\"none\">{}</p>", cx.l.no_active);
    }
    for i in open {
        let (tone, icon) = severity(&i.severity);
        _ = write!(
            out,
            "<article class=\"inc {tone}\" id=\"incident-{}\"><h3>{}<span>{}</span></h3>{}{}</article>",
            safe_id(&i.id),
            reference(icon, "icon"),
            esc(&i.title),
            meta(&[
                Some(state(cx, &i.severity)),
                affects(cx, &i.monitors),
                Some(format!("<span class=\"nowrap\">{}</span>", fill(cx.l.started, cx.time(i.started_at))))
            ]),
            timeline(cx, &i.updates)
        );
    }
    Some(out)
}

pub fn history(cx: &Cx, title: &str, days: u16, show_empty_days: bool) -> String {
    let days = days.clamp(1, 365);
    let now = cx.now();
    let today = cx.f.day(now);
    let first = today.checked_sub_days(Days::new(u64::from(days) - 1)).unwrap_or(NaiveDate::MIN);
    // An open incident already has a prominent place when the page includes that block.
    let elsewhere =
        super::layout_blocks(cx.layout).any(|b| matches!(b.kind, BlockKind::ActiveIncidents { .. }));
    let mut past: Vec<_> = cx
        .data
        .incidents
        .iter()
        .filter(|i| !(elsewhere && is_active(i)))
        .map(|i| (cx.f.day(i.started_at), i))
        .filter(|(day, _)| (first..=today).contains(day))
        .collect();
    past.sort_by_key(|(_, i)| std::cmp::Reverse(i.started_at));

    let mut out = if title.trim().is_empty() {
        format!("<h2 class=\"vh\">{}</h2>", cx.l.history)
    } else {
        cx.title(title)
    };
    if past.is_empty() && !show_empty_days {
        _ = write!(out, "<p class=\"none\">{}</p>", fill(cx.l.no_incidents_days, days));
        return out;
    }
    let dates: Vec<NaiveDate> = if show_empty_days {
        (0..u64::from(days)).filter_map(|n| today.checked_sub_days(Days::new(n))).collect()
    } else {
        let mut dates: Vec<_> = past.iter().map(|(d, _)| *d).collect();
        dates.dedup();
        dates
    };
    let mut rest = past.as_slice();
    out.push_str("<ol class=\"log\">");
    for date in dates {
        let count = rest.iter().take_while(|(d, _)| *d == date).count();
        let (here, after) = rest.split_at(count);
        rest = after;
        _ = write!(
            out,
            "<li><h3 class=\"day\"><time datetime=\"{date}\">{}</time></h3><div>",
            cx.f.date_long(date)
        );
        if here.is_empty() {
            _ = write!(out, "<p class=\"none\">{}</p>", cx.l.no_incidents);
        }
        for (_, i) in here {
            entry(cx, &mut out, i);
        }
        out.push_str("</div></li>");
    }
    out.push_str("</ol>");
    out
}

fn entry(cx: &Cx, out: &mut String, i: &PublicIncident) {
    let (tone, _) = severity(&i.severity);
    let length = i.resolved_at.map(|end| fill(cx.l.lasted, cx.f.duration(end - i.started_at)));
    _ = write!(
        out,
        "<article class=\"entry\" id=\"incident-{}\"><h4>{} <span class=\"pill {tone}\">{}</span></h4>{}{}</article>",
        safe_id(&i.id),
        esc(&i.title),
        state(cx, &i.severity),
        if length.is_some() || cx.affected(&i.monitors).is_some() {
            meta(&[length, affects(cx, &i.monitors)])
        } else {
            String::new()
        },
        timeline(cx, &i.updates)
    );
}

pub fn maintenance(cx: &Cx, title: &str, show_empty: bool, show_completed: bool) -> Option<String> {
    let now = cx.now();
    let done = |m: &PublicMaintenance| matches!(m.status.as_str(), "completed" | "cancelled");
    let (mut past, mut ahead): (Vec<_>, Vec<_>) = cx.data.maintenance.iter().partition(|m| done(m));
    // Work in progress first, then whatever starts soonest.
    ahead.sort_by_key(|m| (!in_progress(m), m.starts_at));
    past.sort_by_key(|m| std::cmp::Reverse(m.starts_at));
    if !show_completed {
        past.clear();
    }
    past.truncate(20);
    let empty = ahead.is_empty() && past.is_empty();
    if empty && !show_empty {
        return None;
    }
    let mut out = if title.trim().is_empty() {
        format!("<h2 class=\"vh\">{}</h2>", cx.l.scheduled_maintenance)
    } else {
        cx.title(title)
    };
    if empty {
        _ = write!(out, "<p class=\"none\">{}</p>", cx.l.no_maintenance);
        return Some(out);
    }
    out.push_str("<ul class=\"log\">");
    for m in ahead.into_iter().chain(past) {
        let tone = if in_progress(m) { "t-maintenance" } else { "t-none" };
        _ = write!(
            out,
            "<li><p class=\"day\">{}</p><div class=\"entry\"><h3>{} <span class=\"pill {tone}\">{}</span></h3>{}",
            cx.stamp(m.starts_at, &cx.f.range(m.starts_at, m.ends_at, now)),
            esc(&m.title),
            state(cx, &m.status),
            affects(cx, &m.monitors).map(|a| meta(&[Some(a)])).unwrap_or_default(),
        );
        if !m.description.trim().is_empty() {
            _ = write!(
                out,
                "<div class=\"md\">{}</div>",
                markdown::render(&m.description, 4, !cx.opts.editor)
            );
        }
        out.push_str("</div></li>");
    }
    out.push_str("</ul>");
    Some(out)
}

pub fn announcements(cx: &Cx, title: &str, providers: &[String], limit: u16) -> Option<String> {
    let now = cx.now();
    let shown: Vec<_> = cx
        .data
        .announcements
        .iter()
        .filter(|a| providers.contains(&a.provider_id))
        .filter(|a| a.ends_at.is_none_or(|end| end > now - 90 * DAY_MS))
        .take(usize::from(limit.clamp(1, 50)))
        .collect();
    if shown.is_empty() {
        return None;
    }
    let mut out = if title.trim().is_empty() {
        format!("<h2 class=\"vh\">{}</h2>", cx.l.announcements)
    } else {
        cx.title(title)
    };
    out.push_str("<ul class=\"log\">");
    for a in shown {
        let tone = match (a.state.as_str(), a.kind.as_str()) {
            ("active", "maintenance") => "t-maintenance",
            ("active", _) => "t-degraded",
            _ => "t-none",
        };
        let title = match a.url.as_deref() {
            Some(url) if crate::html::link_url(url).is_some() => {
                format!("{}{}</a>", cx.a(url, ""), esc(&a.title))
            }
            _ => esc(&a.title),
        };
        _ = write!(
            out,
            "<li><p class=\"day\">{}</p><div class=\"entry\"><h3>{title} <span class=\"pill {tone}\">{}</span></h3>{}</div></li>",
            cx.time(a.starts_at),
            state(cx, &a.state),
            meta(&[Some(esc(&a.provider)), Some(state(cx, &a.kind))]),
        );
    }
    out.push_str("</ul>");
    Some(out)
}
