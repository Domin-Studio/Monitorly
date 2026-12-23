//! Machine-readable views of a page: Atom feed, JSON summary and SVG badge.

use std::fmt::Write;

use monitorly_core::model::MonitorStatus;
use serde_json::{Value, json};

use crate::{
    data::PageData,
    fmt::iso,
    html::{esc, safe_id},
    i18n::{Labels, labels},
    render::overall_status,
    schema::*,
    validate::{blocks, referenced_monitors},
};

const FEED_LIMIT: usize = 50;

fn title(layout: &Layout) -> &str {
    let title = layout.settings.title.trim();
    if title.is_empty() { "Status" } else { title }
}

/// Atom feed of incidents and maintenance, newest change first. `page_url` is the absolute address
/// of the page without a trailing slash.
pub fn atom_feed(layout: &Layout, data: &PageData, page_url: &str) -> String {
    let base = page_url.trim_end_matches('/');
    let mut entries: Vec<(i64, String)> = Vec::new();
    for i in &data.incidents {
        let updated = i.updates.iter().map(|u| u.at).chain(i.resolved_at).max().unwrap_or(i.started_at);
        let mut body = String::new();
        for u in &i.updates {
            _ = writeln!(body, "{} – {}\n{}\n", iso(u.at), u.status.replace('_', " "), u.message);
        }
        entries.push((updated, entry(base, "incident", &i.id, &i.title, i.started_at, updated, body.trim())));
    }
    for m in &data.maintenance {
        let body = format!(
            "{} – {} ({})\n\n{}",
            iso(m.starts_at),
            iso(m.ends_at),
            m.status.replace('_', " "),
            m.description
        );
        // The window's own times may lie in the future, which feed readers reject as an update time.
        let updated = m.starts_at.min(data.generated_at);
        entries.push((updated, entry(base, "maintenance", &m.id, &m.title, updated, updated, body.trim())));
    }
    entries.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    entries.truncate(FEED_LIMIT);
    let updated = entries.first().map_or(data.generated_at, |(at, _)| *at);
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<feed xmlns=\"http://www.w3.org/2005/Atom\"><title>{}</title><id>{base}/</id><link href=\"{base}/\"/><link rel=\"self\" type=\"application/atom+xml\" href=\"{base}/feed.atom\"/><updated>{}</updated><author><name>{}</name></author>",
        esc(title(layout)),
        iso(updated),
        esc(title(layout)),
        base = esc(base),
    );
    for (_, entry) in entries {
        out.push_str(&entry);
    }
    out.push_str("</feed>");
    out
}

fn entry(base: &str, kind: &str, id: &str, title: &str, published: i64, updated: i64, body: &str) -> String {
    let link = format!("{}/#{kind}-{}", esc(base), safe_id(id));
    format!(
        "<entry><title>{}</title><id>{link}</id><link href=\"{link}\"/><published>{}</published><updated>{}</updated><content type=\"text\">{}</content></entry>",
        esc(title),
        iso(published),
        iso(updated),
        esc(body)
    )
}

fn status_text(l: &Labels, s: MonitorStatus) -> &'static str {
    match s {
        MonitorStatus::Up => l.all_up,
        MonitorStatus::Degraded => l.some_degraded,
        MonitorStatus::Down => l.some_down,
        MonitorStatus::Maintenance => l.in_maintenance,
        MonitorStatus::Pending => l.waiting,
        MonitorStatus::Paused => l.all_paused,
    }
}

/// Body of `summary.json`. Only monitors shown on the page appear.
pub fn summary_json(layout: &Layout, data: &PageData, page_url: Option<&str>) -> Value {
    let status = overall_status(layout, data);
    let ids = referenced_monitors(layout);
    let label = |id: &str| {
        let refs = blocks(layout).flat_map(|b| match &b.kind {
            BlockKind::MonitorList { monitors, .. } => monitors.iter().collect::<Vec<_>>(),
            BlockKind::ServiceGroups { groups, .. } => groups.iter().flat_map(|g| &g.monitors).collect(),
            _ => vec![],
        });
        refs.into_iter().find(|r| r.id == id && !r.label.trim().is_empty()).map(|r| r.label.clone())
    };
    let monitors: Vec<Value> = data
        .monitors
        .values()
        .filter(|m| ids.contains(&m.id))
        .map(|m| {
            json!({
                "id": m.id,
                "name": label(&m.id).unwrap_or_else(|| m.name.clone()),
                "status": m.status,
                "uptime": m.uptime,
            })
        })
        .collect();
    json!({
        "page": { "title": title(layout), "url": page_url, "updated_at": data.generated_at },
        "status": { "indicator": status, "description": status_text(&labels(&layout.settings.language), status) },
        "monitors": monitors,
        "incidents": data.incidents,
        "maintenance": data.maintenance,
    })
}

/// Approximate advance width of 11px Verdana, the metric badges conventionally use.
fn text_width(s: &str) -> u32 {
    let tenths: u32 = s
        .chars()
        .map(|c| match c {
            'i' | 'j' | 'l' | 'I' | '.' | ',' | ':' | '\'' | '|' | '!' => 35,
            'f' | 't' | 'r' | ' ' | '-' | '(' | ')' => 45,
            'm' | 'w' | 'M' | 'W' => 100,
            c if c.is_ascii_uppercase() => 78,
            c if c.is_ascii() => 68,
            _ => 85,
        })
        .sum();
    tenths.div_ceil(10)
}

/// Badge such as `status | operational`, in English like the labels it is usually shown beside.
pub fn badge_svg(label: &str, status: MonitorStatus) -> String {
    let label: String = label.chars().take(60).collect();
    let (value, color) = match status {
        MonitorStatus::Up => ("operational", "#1a7f4f"),
        MonitorStatus::Degraded => ("degraded", "#9a6212"),
        MonitorStatus::Down => ("down", "#c0322a"),
        MonitorStatus::Maintenance => ("maintenance", "#566578"),
        MonitorStatus::Pending => ("pending", "#5f6673"),
        MonitorStatus::Paused => ("paused", "#5f6673"),
    };
    let label = esc(if label.trim().is_empty() { "status" } else { &label });
    // Measure what is displayed rather than its escaped form.
    let shown = label
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    let (a, b) = (text_width(&shown), text_width(value));
    let (left, right) = (a + 14, b + 14);
    let width = left + right;
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"20\" role=\"img\" aria-label=\"{label}: {value}\"><title>{label}: {value}</title><clipPath id=\"r\"><rect width=\"{width}\" height=\"20\" rx=\"4\"/></clipPath><g clip-path=\"url(#r)\"><rect width=\"{left}\" height=\"20\" fill=\"#2b3138\"/><rect x=\"{left}\" width=\"{right}\" height=\"20\" fill=\"{color}\"/></g><g fill=\"#fff\" font-family=\"Verdana,DejaVu Sans,Geneva,sans-serif\" font-size=\"11\"><text x=\"7\" y=\"14\" textLength=\"{a}\" lengthAdjust=\"spacingAndGlyphs\">{label}</text><text x=\"{}\" y=\"14\" textLength=\"{b}\" lengthAdjust=\"spacingAndGlyphs\">{value}</text></g></svg>",
        left + 7
    )
}
