//! Starting layouts for a new status page.

use crate::{schema::*, validate::MAX_CHART_MONITORS};

pub const NAMES: [&str; 3] = ["classic", "minimal", "detailed"];

/// Builds a template. An unknown name gives `classic`.
pub fn by_name(name: &str, page_name: &str, monitors: &[MonitorRef]) -> Layout {
    match name {
        "minimal" => minimal(page_name, monitors),
        "detailed" => detailed(page_name, monitors),
        _ => classic(page_name, monitors),
    }
}

/// Hands out readable, unique IDs.
#[derive(Default)]
struct Ids(u32);

impl Ids {
    fn next(&mut self, prefix: &str) -> String {
        self.0 += 1;
        format!("{prefix}{}", self.0)
    }

    fn block(&mut self, kind: BlockKind, style: BoxStyle) -> Block {
        Block { id: self.next("b"), style, kind }
    }

    /// A section whose columns are given as `(span, blocks)`.
    fn section(&mut self, name: &str, style: BoxStyle, columns: Vec<(u8, Vec<Block>)>) -> Section {
        Section {
            id: self.next("s"),
            name: name.into(),
            style,
            columns: columns
                .into_iter()
                .map(|(span, blocks)| Column { id: self.next("c"), span, blocks })
                .collect(),
        }
    }
}

fn gap(margin_bottom: u16) -> BoxStyle {
    BoxStyle { margin_bottom, ..BoxStyle::default() }
}

fn card(margin_bottom: u16) -> BoxStyle {
    BoxStyle { frame: "surface".into(), padding_y: 24, padding_x: 26, ..gap(margin_bottom) }
}

fn header(title: &str, show_subscribe: bool) -> BlockKind {
    BlockKind::Header {
        logo: String::new(),
        logo_dark: String::new(),
        logo_height: 36,
        title: title.into(),
        links: vec![],
        show_subscribe,
    }
}

fn overall(variant: &str) -> BlockKind {
    BlockKind::OverallStatus {
        variant: variant.into(),
        text_up: String::new(),
        text_degraded: String::new(),
        text_down: String::new(),
        text_maintenance: String::new(),
        show_updated: true,
    }
}

fn subscribe() -> BlockKind {
    BlockKind::SubscribeForm {
        title: "Get updates by email".into(),
        description: "We write when an incident is opened, updated or resolved.".into(),
        button: String::new(),
    }
}

fn history(days: u16, show_empty_days: bool) -> BlockKind {
    BlockKind::IncidentHistory { title: "Past incidents".into(), days, show_empty_days }
}

fn maintenance() -> BlockKind {
    BlockKind::Maintenance { title: "Scheduled maintenance".into(), show_empty: false, show_completed: false }
}

fn incidents() -> BlockKind {
    BlockKind::ActiveIncidents { title: String::new(), show_empty: false }
}

fn settings(page_name: &str) -> PageSettings {
    PageSettings {
        title: page_name.into(),
        description: format!("Live status, incidents and planned maintenance for {page_name}."),
        language: "en".into(),
        timezone: "UTC".into(),
        ..PageSettings::default()
    }
}

/// Banner, services with daily uptime and incident history in one column.
fn classic(page_name: &str, monitors: &[MonitorRef]) -> Layout {
    let mut id = Ids::default();
    let sections = vec![
        {
            let b = vec![id.block(header(page_name, true), gap(0))];
            id.section("Header", gap(28), vec![(12, b)])
        },
        {
            let b = vec![
                id.block(overall("banner"), gap(16)),
                id.block(incidents(), gap(16)),
                id.block(
                    BlockKind::MonitorList {
                        title: "Services".into(),
                        monitors: monitors.to_vec(),
                        show_bars: true,
                        days: 90,
                        show_uptime: true,
                        show_latency: false,
                        density: "comfortable".into(),
                    },
                    card(16),
                ),
                id.block(maintenance(), card(16)),
            ];
            id.section("Status", gap(24), vec![(12, b)])
        },
        {
            let b = vec![id.block(history(14, false), gap(0))];
            id.section("History", gap(48), vec![(12, b)])
        },
        {
            let b = vec![id.block(subscribe(), gap(0))];
            id.section("Subscribe", gap(24), vec![(12, b)])
        },
    ];
    Layout { version: SCHEMA_VERSION, theme: Theme::default(), settings: settings(page_name), sections }
}

/// One statement, a compact list and little else.
fn minimal(page_name: &str, monitors: &[MonitorRef]) -> Layout {
    let mut id = Ids::default();
    let theme = Theme {
        colors: Palette {
            background: "#ffffff".into(),
            text: "#17181a".into(),
            muted: "#64686e".into(),
            border: "#e6e7e9".into(),
            accent: "#17181a".into(),
            ..Palette::light()
        },
        colors_dark: Palette {
            background: "#121314".into(),
            surface: "#1b1d1f".into(),
            text: "#eeeff0".into(),
            muted: "#9a9fa6".into(),
            border: "#2b2e31".into(),
            accent: "#eeeff0".into(),
            ..Palette::dark()
        },
        font_heading: "serif".into(),
        font_size: 17,
        radius: 4,
        width: 700,
        surface_style: "flat".into(),
        ..Theme::default()
    };
    let sections = vec![
        {
            let b = vec![id.block(header(page_name, true), gap(0))];
            id.section("Header", BoxStyle { padding_y: 8, ..gap(56) }, vec![(12, b)])
        },
        {
            let b = vec![id.block(overall("text"), gap(40)), id.block(incidents(), gap(40))];
            id.section("Status", gap(0), vec![(12, b)])
        },
        {
            let b = vec![
                id.block(
                    BlockKind::MonitorList {
                        title: String::new(),
                        monitors: monitors.to_vec(),
                        show_bars: false,
                        days: 90,
                        show_uptime: true,
                        show_latency: false,
                        density: "comfortable".into(),
                    },
                    gap(48),
                ),
                id.block(maintenance(), gap(48)),
            ];
            id.section("Services", gap(0), vec![(12, b)])
        },
        {
            let b = vec![id.block(history(30, false), gap(0))];
            id.section("History", gap(48), vec![(12, b)])
        },
    ];
    Layout { version: SCHEMA_VERSION, theme, settings: settings(page_name), sections }
}

/// A wide page with response times and a side column.
fn detailed(page_name: &str, monitors: &[MonitorRef]) -> Layout {
    let mut id = Ids::default();
    let chart: Vec<String> = monitors.iter().take(MAX_CHART_MONITORS.min(3)).map(|m| m.id.clone()).collect();
    let theme = Theme { width: 1140, radius: 10, font_size: 15, ..Theme::default() };
    let sections = vec![
        {
            let b = vec![id.block(header(page_name, true), gap(0))];
            id.section("Header", gap(24), vec![(12, b)])
        },
        {
            let b = vec![id.block(overall("card"), gap(20)), id.block(incidents(), gap(20))];
            id.section("Status", gap(0), vec![(12, b)])
        },
        {
            let main = vec![id.block(
                BlockKind::MonitorList {
                    title: "Services".into(),
                    monitors: monitors.to_vec(),
                    show_bars: true,
                    days: 90,
                    show_uptime: true,
                    show_latency: true,
                    density: "comfortable".into(),
                },
                card(24),
            )];
            let side = vec![
                id.block(
                    BlockKind::UptimeStats {
                        title: "Uptime".into(),
                        monitors: vec![],
                        periods: vec![1, 7, 30, 90],
                    },
                    gap(36),
                ),
                id.block(
                    BlockKind::Maintenance {
                        title: "Scheduled maintenance".into(),
                        show_empty: true,
                        show_completed: false,
                    },
                    gap(36),
                ),
                id.block(subscribe(), gap(24)),
            ];
            id.section("Services", gap(16), vec![(8, main), (4, side)])
        },
        {
            let b = vec![
                id.block(
                    BlockKind::ResponseChart {
                        title: "Response time".into(),
                        monitors: chart,
                        hours: 24,
                        height: 220,
                    },
                    card(40),
                ),
                id.block(history(30, false), gap(0)),
            ];
            id.section("Response times and history", gap(40), vec![(12, b)])
        },
    ];
    Layout { version: SCHEMA_VERSION, theme, settings: settings(page_name), sections }
}
