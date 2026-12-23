//! Declarative plugin output, drawn in the page's own style. The types mirror `View` in
//! `monitorly-plugins`, which enforces the same limits when a plugin returns; they are applied again
//! here because this output is public. Nodes of an unknown type or shape are skipped.

use std::fmt::Write;

use serde::Deserialize;
use serde_json::Value;

use super::Cx;
use crate::html::{esc, link_url};

const MAX_DEPTH: usize = 4;
const MAX_NODES: usize = 100;
const MAX_ROWS: usize = 100;
const MAX_COLUMNS: usize = 10;
const MAX_POINTS: usize = 400;

#[derive(Default, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Tone {
    #[default]
    Neutral,
    Up,
    Degraded,
    Down,
    Maintenance,
}

impl Tone {
    fn class(self) -> &'static str {
        match self {
            Self::Neutral => "t-none",
            Self::Up => "t-up",
            Self::Degraded => "t-degraded",
            Self::Down => "t-down",
            Self::Maintenance => "t-maintenance",
        }
    }

    /// Classes for text, which keeps the ordinary text colour when neutral.
    fn text(self) -> String {
        match self {
            Self::Neutral => String::new(),
            _ => format!(" toned {}", self.class()),
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Direction {
    #[default]
    Column,
    Row,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Node {
    Stat {
        label: String,
        value: String,
        #[serde(default)]
        unit: Option<String>,
        #[serde(default)]
        tone: Tone,
        #[serde(default)]
        detail: Option<String>,
    },
    Text {
        text: String,
        #[serde(default)]
        tone: Tone,
        #[serde(default)]
        url: Option<String>,
    },
    Table {
        columns: Vec<String>,
        rows: Vec<Vec<Cell>>,
    },
    List {
        items: Vec<ListItem>,
    },
    /// `value` is a percentage.
    Progress {
        label: String,
        value: f64,
        #[serde(default)]
        tone: Tone,
        #[serde(default)]
        detail: Option<String>,
    },
    /// Oldest first; `null` is a gap.
    Sparkline {
        label: String,
        points: Vec<Option<f64>>,
        #[serde(default)]
        unit: Option<String>,
        #[serde(default)]
        tone: Tone,
    },
    Badge {
        text: String,
        #[serde(default)]
        tone: Tone,
    },
    Group {
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        direction: Direction,
        /// Read one by one so an unknown child does not discard the group.
        children: Vec<Value>,
    },
}

#[derive(Deserialize)]
struct Cell {
    text: String,
    #[serde(default)]
    tone: Tone,
    #[serde(default)]
    url: Option<String>,
}

#[derive(Deserialize)]
struct ListItem {
    text: String,
    #[serde(default)]
    detail: Option<String>,
    #[serde(default)]
    tone: Tone,
    #[serde(default)]
    url: Option<String>,
}

/// Renders `{"nodes": [...]}`; `None` when it contains nothing to show.
pub fn render(cx: &Cx, view: &Value) -> Option<String> {
    let mut body = String::new();
    let mut budget = MAX_NODES;
    nodes(cx, &mut body, view.get("nodes")?.as_array()?, 1, &mut budget);
    (!body.is_empty()).then(|| format!("<div class=\"ui\">{body}</div>"))
}

fn nodes(cx: &Cx, out: &mut String, list: &[Value], depth: usize, budget: &mut usize) {
    if depth > MAX_DEPTH {
        return;
    }
    for value in list {
        if *budget == 0 {
            return;
        }
        *budget -= 1;
        if let Ok(node) = Node::deserialize(value) {
            draw(cx, out, node, depth, budget);
        }
    }
}

/// Escaped text, linked when a web address is given.
fn linked(cx: &Cx, text: &str, url: Option<&str>) -> String {
    let web =
        url.filter(|u| link_url(u).is_some_and(|u| u.starts_with("https://") || u.starts_with("http://")));
    match web {
        Some(url) => format!("{}{}</a>", cx.a(url, ""), esc(text)),
        None => esc(text),
    }
}

/// `<tag class="class">text</tag>`, or nothing when the text is missing.
fn optional(tag: &str, class: &str, text: Option<&str>) -> String {
    match text.map(str::trim) {
        Some(t) if !t.is_empty() => format!("<{tag} class=\"{class}\">{}</{tag}>", esc(t)),
        _ => String::new(),
    }
}

fn draw(cx: &Cx, out: &mut String, node: Node, depth: usize, budget: &mut usize) {
    match node {
        Node::Stat { label, value, unit, tone, detail } => {
            _ = write!(
                out,
                "<div class=\"ui-stat\"><p class=\"k\">{}</p><p class=\"v{}\">{}{}</p>{}</div>",
                esc(&label),
                tone.text(),
                esc(&value),
                optional("span", "unit", unit.as_deref()),
                optional("p", "k", detail.as_deref())
            );
        }
        Node::Text { text, tone, url } => {
            _ = write!(out, "<p class=\"md{}\">{}</p>", tone.text(), linked(cx, &text, url.as_deref()));
        }
        Node::Badge { text, tone } => {
            _ = write!(out, "<p><span class=\"pill {}\">{}</span></p>", tone.class(), esc(&text));
        }
        Node::List { items } => {
            if items.is_empty() {
                return;
            }
            out.push_str("<ul class=\"ui-list\">");
            for item in items.iter().take(MAX_ROWS) {
                _ = write!(
                    out,
                    "<li><span class=\"{}\">{}</span>{}</li>",
                    item.tone.text().trim_start(),
                    linked(cx, &item.text, item.url.as_deref()),
                    optional("span", "num", item.detail.as_deref())
                );
            }
            out.push_str("</ul>");
        }
        Node::Table { columns, rows } => {
            let columns = &columns[..columns.len().min(MAX_COLUMNS)];
            if columns.is_empty() {
                return;
            }
            out.push_str("<div class=\"scroll\" tabindex=\"0\"><table><thead><tr>");
            for column in columns {
                _ = write!(out, "<th scope=\"col\">{}</th>", esc(column));
            }
            out.push_str("</tr></thead><tbody>");
            for row in rows.iter().take(MAX_ROWS) {
                out.push_str("<tr>");
                for i in 0..columns.len() {
                    match row.get(i) {
                        Some(cell) => {
                            _ = write!(
                                out,
                                "<td class=\"{}\">{}</td>",
                                cell.tone.text().trim_start(),
                                linked(cx, &cell.text, cell.url.as_deref())
                            );
                        }
                        None => out.push_str("<td></td>"),
                    }
                }
                out.push_str("</tr>");
            }
            out.push_str("</tbody></table></div>");
        }
        Node::Progress { label, value, tone, detail } => {
            let pct = value.clamp(0.0, 100.0);
            let shown = detail.filter(|d| !d.trim().is_empty()).unwrap_or_else(|| cx.f.percent(pct));
            _ = write!(
                out,
                "<div class=\"{}\"><p class=\"ui-bar\"><span>{}</span><span class=\"num\">{}</span></p><svg role=\"img\" aria-label=\"{pct:.0}%\"><rect class=\"track\" width=\"100%\" height=\"100%\"/><rect class=\"fill\" width=\"{pct:.2}%\" height=\"100%\" rx=\"4\"/></svg></div>",
                mark(tone),
                esc(&label),
                esc(&shown)
            );
        }
        Node::Sparkline { label, points, unit, tone } => {
            sparkline(cx, out, &label, &points, unit.as_deref(), tone);
        }
        Node::Group { title, direction, children } => {
            let mut inner = String::new();
            nodes(cx, &mut inner, &children, depth + 1, budget);
            if inner.is_empty() {
                return;
            }
            let class = match direction {
                Direction::Column => "ui-column",
                Direction::Row => "ui-row",
            };
            _ = write!(
                out,
                "<div class=\"ui-group\">{}<div class=\"{class}\">{inner}</div></div>",
                optional("h3", "ui-title", title.as_deref())
            );
        }
    }
}

/// Neutral graphics use the accent colour rather than grey.
fn mark(tone: Tone) -> &'static str {
    if matches!(tone, Tone::Neutral) { "t-accent" } else { tone.class() }
}

fn sparkline(cx: &Cx, out: &mut String, label: &str, points: &[Option<f64>], unit: Option<&str>, tone: Tone) {
    let points = &points[..points.len().min(MAX_POINTS)];
    let finite = |p: &Option<f64>| p.filter(|v| v.is_finite());
    let Some(last) = points.iter().rev().find_map(finite) else { return };
    let (low, high) = points
        .iter()
        .filter_map(finite)
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| (l.min(v), h.max(v)));
    // A flat line sits in the middle; huge ranges must not overflow to infinity.
    let place = |v: f64| if high > low { (v / 2.0 - low / 2.0) / (high / 2.0 - low / 2.0) } else { 0.5 };
    let width = points.len().saturating_sub(1).max(1) as f64;
    let mut d = String::new();
    for (i, p) in points.iter().enumerate() {
        let Some(v) = finite(p) else { continue };
        let (x, y) = (i as f64 / width * 100.0, 38.0 - place(v) * 36.0);
        let connected = i > 0 && finite(&points[i - 1]).is_some();
        _ = write!(d, "{}{x:.2} {y:.2}", if connected { 'L' } else { 'M' });
        if !connected && points.get(i + 1).and_then(finite).is_none() {
            // An isolated point shows as a dot.
            d.push_str("h.1");
        }
    }
    let unit = unit.map(str::trim).filter(|u| !u.is_empty()).map(|u| format!(" {u}")).unwrap_or_default();
    let last = esc(&format!("{}{unit}", cx.f.number(last)));
    let label = esc(label);
    _ = write!(
        out,
        "<div class=\"{}\"><p class=\"ui-bar\"><span>{label}</span><span class=\"num\">{last}</span></p><svg class=\"ui-spark\" viewBox=\"0 0 100 40\" preserveAspectRatio=\"none\" role=\"img\" aria-label=\"{label}: {last}\"><path d=\"{d}\"/></svg></div>",
        mark(tone)
    );
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::{Cx, RenderOptions};
    use crate::{data::PageData, templates};

    fn draw(view: Value) -> Option<String> {
        let layout = templates::by_name("classic", "x", &[]);
        let opts = RenderOptions {
            base_path: "",
            editor: false,
            nonce: "",
            notice: None,
            subscriptions_enabled: false,
            canonical_url: None,
            indexable: false,
        };
        super::render(&Cx::new(&layout, &PageData::default(), &opts), &view)
    }

    fn one(node: Value) -> String {
        draw(json!({ "nodes": [node] })).unwrap_or_default()
    }

    #[track_caller]
    fn has(html: &str, parts: &[&str]) {
        for part in parts {
            assert!(html.contains(part), "{part} missing in {html}");
        }
    }

    #[test]
    fn stat() {
        let html = one(
            json!({"type": "stat", "label": "Budget", "value": "82", "unit": "%", "tone": "up", "detail": "of 100"}),
        );
        has(&html, &["Budget", "class=\"v toned t-up\">82<span class=\"unit\">%</span>", "of 100"]);
        let plain = one(json!({"type": "stat", "label": "Budget", "value": "82"}));
        assert!(!plain.contains("unit") && !plain.contains("toned"));
    }

    #[test]
    fn text() {
        has(&one(json!({"type": "text", "text": "<b>plain</b>"})), &["&lt;b&gt;plain&lt;/b&gt;"]);
        let html = one(json!({"type": "text", "text": "more", "tone": "down", "url": "https://example.com"}));
        has(&html, &["toned t-down", "<a href=\"https://example.com\" rel=\"noopener\">more</a>"]);
        for url in ["javascript:alert(1)", "mailto:a@b.example", "/local", "data:text/html,x"] {
            assert!(!one(json!({"type": "text", "text": "x", "url": url})).contains("<a"), "{url}");
        }
    }

    #[test]
    fn table() {
        let html = one(json!({"type": "table", "columns": ["A", "B"], "rows": [
            [{"text": "1", "url": "https://example.com"}, {"text": "2", "tone": "degraded"}], [{"text": "3"}]]}));
        has(&html, &["<th scope=\"col\">A</th>", ">1</a></td>", "<td class=\"toned t-degraded\">2</td>"]);
        assert_eq!(html.matches("<td").count(), 4, "short rows are padded");
        assert_eq!(one(json!({"type": "table", "columns": [], "rows": []})), "");
    }

    #[test]
    fn list() {
        let html = one(json!({"type": "list", "items": [
            {"text": "one", "detail": "d", "tone": "maintenance", "url": "https://example.com"}, {"text": "two"}]}));
        has(&html, &["toned t-maintenance", ">one</a>", "<span class=\"num\">d</span>", ">two</span></li>"]);
        assert_eq!(one(json!({"type": "list", "items": []})), "");
    }

    #[test]
    fn progress() {
        has(
            &one(json!({"type": "progress", "label": "Used", "value": 12.5})),
            &["Used", "12.50%", "width=\"12.50%\"", "t-accent"],
        );
        let html = one(
            json!({"type": "progress", "label": "Used", "value": 250, "tone": "down", "detail": "5 of 2"}),
        );
        has(&html, &["width=\"100.00%\"", "5 of 2", "t-down"]);
    }

    #[test]
    fn sparkline() {
        let html = one(
            json!({"type": "sparkline", "label": "Jobs", "points": [1, 2, null, 3], "unit": "ms", "tone": "up"}),
        );
        has(&html, &["aria-label=\"Jobs: 3 ms\"", "t-up", "h.1"]);
        assert_eq!(html.matches('M').count(), 2, "a gap starts a new line: {html}");
        assert_eq!(one(json!({"type": "sparkline", "label": "x", "points": [null]})), "");
        let extreme = one(json!({"type": "sparkline", "label": "x", "points": [-1.7e308, 1.7e308, 0]}));
        assert!(!extreme.contains("NaN") && !extreme.contains("inf"), "{extreme}");
    }

    #[test]
    fn badge() {
        has(
            &one(json!({"type": "badge", "text": "Stable", "tone": "up"})),
            &["<span class=\"pill t-up\">Stable</span>"],
        );
        has(&one(json!({"type": "badge", "text": "Stable"})), &["pill t-none"]);
    }

    #[test]
    fn group() {
        let html = one(json!({"type": "group", "title": "Queue", "direction": "row", "children": [
            {"type": "badge", "text": "x"}, {"type": "hologram"}]}));
        has(&html, &["<h3 class=\"ui-title\">Queue</h3>", "class=\"ui-row\"", ">x</span>"]);
        has(&one(json!({"type": "group", "children": [{"type": "badge", "text": "x"}]})), &["ui-column"]);
        assert_eq!(one(json!({"type": "group", "title": "Empty", "children": []})), "");
    }

    #[test]
    fn unknown_and_oversized_views_are_contained() {
        for view in [
            json!(null),
            json!([]),
            json!({"nodes": 1}),
            json!({"nodes": [{"type": "html", "html": "<b>"}, 3]}),
        ] {
            assert_eq!(draw(view), None);
        }
        let many = draw(json!({"nodes": vec![json!({"type": "badge", "text": "x"}); 500]})).unwrap();
        assert_eq!(many.matches("pill").count(), super::MAX_NODES);
        let mut deep = json!({"type": "badge", "text": "x"});
        for _ in 0..60 {
            deep = json!({"type": "group", "children": [deep]});
        }
        assert_eq!(draw(json!({ "nodes": [deep] })), None);
    }
}
