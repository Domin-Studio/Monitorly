//! Declarative output of widgets and status-page components.
//!
//! Plugins never produce HTML. They return a [`View`], a short list of these nodes, and the dashboard
//! and the status-page renderer draw it in their own style.

use serde::{Deserialize, Serialize};

use crate::manifest::is_web_url;

const MAX_DEPTH: usize = 4;
const MAX_NODES: usize = 100;
const MAX_TEXT: usize = 2000;
const MAX_LABEL: usize = 200;
const MAX_ROWS: usize = 100;
const MAX_COLUMNS: usize = 10;
const MAX_POINTS: usize = 400;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub nodes: Vec<Node>,
}

/// Meaning, not colour. Each surface maps it to its own status palette.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    #[default]
    Neutral,
    Up,
    Degraded,
    Down,
    Maintenance,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    #[default]
    Column,
    Row,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Node {
    /// One prominent figure. `value` is preformatted text.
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
    /// Plain text; never interpreted as markup. `url` turns all of it into a link.
    Text {
        text: String,
        #[serde(default)]
        tone: Tone,
        #[serde(default)]
        url: Option<String>,
    },
    /// Every row has as many cells as there are columns.
    Table {
        columns: Vec<String>,
        rows: Vec<Vec<Cell>>,
    },
    List {
        items: Vec<ListItem>,
    },
    /// `value` is a percentage from 0 to 100.
    Progress {
        label: String,
        value: f64,
        #[serde(default)]
        tone: Tone,
        #[serde(default)]
        detail: Option<String>,
    },
    /// Points from oldest to newest; `null` is a gap.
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
        children: Vec<Node>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cell {
    pub text: String,
    #[serde(default)]
    pub tone: Tone,
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListItem {
    pub text: String,
    #[serde(default)]
    pub detail: Option<String>,
    #[serde(default)]
    pub tone: Tone,
    #[serde(default)]
    pub url: Option<String>,
}

impl View {
    /// Enforces size limits and http(s)-only links. [`crate::Runtime::call`] already does this for
    /// `widget.render` and `status.render`.
    pub fn validate(&self) -> Result<(), String> {
        let mut count = 0;
        self.nodes.iter().try_for_each(|n| check(n, 1, &mut count))
    }
}

fn check(node: &Node, depth: usize, count: &mut usize) -> Result<(), String> {
    *count += 1;
    if *count > MAX_NODES {
        return Err(format!("a view can hold at most {MAX_NODES} nodes"));
    }
    if depth > MAX_DEPTH {
        return Err(format!("groups can be nested at most {MAX_DEPTH} deep"));
    }
    let short = |what: &str, s: &str, max: usize| {
        if s.chars().count() > max { Err(format!("{what} is longer than {max} characters")) } else { Ok(()) }
    };
    let link = |u: &Option<String>| match u {
        Some(u) if !is_web_url(u) => Err("links must be http or https URLs".to_owned()),
        _ => Ok(()),
    };
    let opt = |what: &str, s: &Option<String>| short(what, s.as_deref().unwrap_or_default(), MAX_LABEL);
    match node {
        Node::Stat { label, value, unit, detail, .. } => {
            short("label", label, MAX_LABEL)?;
            short("value", value, MAX_LABEL)?;
            opt("unit", unit)?;
            opt("detail", detail)
        }
        Node::Text { text, url, .. } => short("text", text, MAX_TEXT).and(link(url)),
        Node::Table { columns, rows } => {
            if columns.is_empty() || columns.len() > MAX_COLUMNS || rows.len() > MAX_ROWS {
                return Err(format!("a table needs 1 to {MAX_COLUMNS} columns and at most {MAX_ROWS} rows"));
            }
            columns.iter().try_for_each(|c| short("column", c, MAX_LABEL))?;
            rows.iter().try_for_each(|r| {
                if r.len() != columns.len() {
                    return Err("every table row needs one cell per column".to_owned());
                }
                r.iter().try_for_each(|c| short("cell", &c.text, MAX_LABEL).and(link(&c.url)))
            })
        }
        Node::List { items } => {
            if items.len() > MAX_ROWS {
                return Err(format!("a list can hold at most {MAX_ROWS} items"));
            }
            items.iter().try_for_each(|i| {
                short("item", &i.text, MAX_LABEL)?;
                opt("detail", &i.detail)?;
                link(&i.url)
            })
        }
        Node::Progress { label, value, detail, .. } => {
            if !(0.0..=100.0).contains(value) {
                return Err("progress must be between 0 and 100".into());
            }
            short("label", label, MAX_LABEL)?;
            opt("detail", detail)
        }
        Node::Sparkline { label, points, unit, .. } => {
            if points.len() > MAX_POINTS {
                return Err(format!("a sparkline can hold at most {MAX_POINTS} points"));
            }
            short("label", label, MAX_LABEL)?;
            opt("unit", unit)
        }
        Node::Badge { text, .. } => short("badge", text, MAX_LABEL),
        Node::Group { title, children, .. } => {
            opt("title", title)?;
            children.iter().try_for_each(|c| check(c, depth + 1, count))
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn view(nodes: Value) -> Result<(), String> {
        serde_json::from_value::<View>(json!({ "nodes": nodes })).map_err(|e| e.to_string())?.validate()
    }

    #[test]
    fn every_node_type() {
        view(json!([
            {"type": "stat", "label": "Budget", "value": "82", "unit": "%", "tone": "up"},
            {"type": "text", "text": "<b>plain</b>", "url": "https://example.com"},
            {"type": "table", "columns": ["A", "B"], "rows": [[{"text": "1"}, {"text": "2", "tone": "down"}]]},
            {"type": "list", "items": [{"text": "one", "detail": "d"}]},
            {"type": "progress", "label": "Used", "value": 12.5},
            {"type": "sparkline", "label": "ms", "points": [1, null, 3]},
            {"type": "badge", "text": "Stable"},
            {"type": "group", "direction": "row", "children": [{"type": "badge", "text": "x"}]}
        ]))
        .unwrap();
    }

    #[test]
    fn rejects_unsafe_and_oversized_views() {
        let mut deep = json!({"type": "badge", "text": "x"});
        for _ in 0..4 {
            deep = json!({"type": "group", "children": [deep]});
        }
        for bad in [
            json!([{"type": "html", "html": "<script>"}]),
            json!([{"type": "text", "text": "x", "url": "javascript:alert(1)"}]),
            json!([{"type": "text", "text": "x", "url": "data:text/html,x"}]),
            json!([{"type": "text", "text": "x", "url": "https://user:pass@example.com"}]),
            json!([{"type": "list", "items": [{"text": "x", "url": "file:///etc"}]}]),
            json!([{"type": "table", "columns": ["A"], "rows": [[]]}]),
            json!([{"type": "table", "columns": [], "rows": []}]),
            json!([{"type": "progress", "label": "x", "value": 101}]),
            json!([{"type": "text", "text": "x".repeat(2001)}]),
            json!([{"type": "sparkline", "label": "x", "points": vec![1; 401]}]),
            json!([deep]),
            json!(vec![json!({"type": "badge", "text": "x"}); 101]),
        ] {
            assert!(view(bad.clone()).is_err(), "{bad}");
        }
    }
}
