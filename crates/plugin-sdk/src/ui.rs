//! Building blocks for widgets and status-page components. Monitorly draws them in its own style;
//! text is never interpreted as markup and links must be http(s).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub nodes: Vec<Node>,
}

impl View {
    pub fn new(nodes: impl IntoIterator<Item = Node>) -> Self {
        Self { nodes: nodes.into_iter().collect() }
    }
}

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
    Stat { label: String, value: String, unit: Option<String>, tone: Tone, detail: Option<String> },
    Text { text: String, tone: Tone, url: Option<String> },
    Table { columns: Vec<String>, rows: Vec<Vec<Cell>> },
    List { items: Vec<ListItem> },
    Progress { label: String, value: f64, tone: Tone, detail: Option<String> },
    Sparkline { label: String, points: Vec<Option<f64>>, unit: Option<String>, tone: Tone },
    Badge { text: String, tone: Tone },
    Group { title: Option<String>, direction: Direction, children: Vec<Node> },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Cell {
    pub text: String,
    pub tone: Tone,
    pub url: Option<String>,
}

impl Cell {
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into(), ..Self::default() }
    }

    pub fn tone(self, tone: Tone) -> Self {
        Self { tone, ..self }
    }

    pub fn url(self, url: impl Into<String>) -> Self {
        Self { url: Some(url.into()), ..self }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ListItem {
    pub text: String,
    pub detail: Option<String>,
    pub tone: Tone,
    pub url: Option<String>,
}

pub fn text(text: impl Into<String>) -> Node {
    Node::Text { text: text.into(), tone: Tone::Neutral, url: None }
}

pub fn link(label: impl Into<String>, url: impl Into<String>) -> Node {
    Node::Text { text: label.into(), tone: Tone::Neutral, url: Some(url.into()) }
}

pub fn stat(label: impl Into<String>, value: impl Into<String>, tone: Tone) -> Node {
    Node::Stat { label: label.into(), value: value.into(), unit: None, tone, detail: None }
}

/// `percent` is clamped to 0–100.
pub fn progress(label: impl Into<String>, percent: f64, tone: Tone, detail: Option<String>) -> Node {
    let value = if percent.is_finite() { percent.clamp(0.0, 100.0) } else { 0.0 };
    Node::Progress { label: label.into(), value, tone, detail }
}

pub fn badge(text: impl Into<String>, tone: Tone) -> Node {
    Node::Badge { text: text.into(), tone }
}

pub fn group(title: impl Into<String>, children: Vec<Node>) -> Node {
    Node::Group { title: Some(title.into()), direction: Direction::Column, children }
}

pub fn row(children: Vec<Node>) -> Node {
    Node::Group { title: None, direction: Direction::Row, children }
}
