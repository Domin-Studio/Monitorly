//! Versioned layout document edited by the visual editor and rendered by [`crate::render`].
//!
//! Structure: page → sections → columns → blocks. `SCHEMA_VERSION` increases only when an older
//! document needs a migration; unknown fields are ignored so old servers can read newer drafts.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub version: u32,
    #[serde(default)]
    pub theme: Theme,
    #[serde(default)]
    pub settings: PageSettings,
    pub sections: Vec<Section>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PageSettings {
    pub title: String,
    pub description: String,
    /// Asset URL (`/assets/ast_...`) or empty.
    pub favicon: String,
    pub social_image: String,
    /// Sanitised and scoped before publishing; see `render`.
    pub custom_css: String,
    /// BCP 47 language for dates and built-in labels.
    pub language: String,
    pub timezone: String,
    pub hide_powered_by: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Theme {
    /// `light`, `dark` or `auto`.
    pub mode: String,
    pub colors: Palette,
    /// Used in dark mode and when `mode` is `auto` and the visitor prefers dark.
    pub colors_dark: Palette,
    /// `system`, `serif`, `mono`, `rounded`, `humanist` or `geometric`: font stacks that need no download.
    pub font_body: String,
    pub font_heading: String,
    /// Base size in px, 14 to 20.
    pub font_size: u8,
    /// Corner radius in px, 0 to 24.
    pub radius: u8,
    /// Content width in px, 640 to 1280.
    pub width: u16,
    /// `flat`, `outlined` or `raised`.
    pub surface_style: String,
    pub background: Background,
}

/// Colours are `#rrggbb` or `#rrggbbaa`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Palette {
    pub background: String,
    pub surface: String,
    pub text: String,
    pub muted: String,
    pub border: String,
    pub accent: String,
    pub up: String,
    pub degraded: String,
    pub down: String,
    pub maintenance: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Background {
    /// The palette's background colour.
    None,
    Solid {
        color: String,
    },
    Gradient {
        from: String,
        to: String,
        angle: u16,
    },
    /// `fit`: `cover`, `contain` or `tile`. `overlay` is a colour laid over the image.
    Image {
        url: String,
        fit: String,
        overlay: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub id: String,
    /// Shown in the editor's layer list only.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub style: BoxStyle,
    pub columns: Vec<Column>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Column {
    pub id: String,
    /// Width out of 12. Columns stack on narrow screens.
    pub span: u8,
    pub blocks: Vec<Block>,
}

/// Appearance shared by sections and blocks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoxStyle {
    pub background: Background,
    /// Text colour override, empty inherits.
    pub color: String,
    /// `left`, `center` or `right`.
    pub align: String,
    pub padding_y: u16,
    pub padding_x: u16,
    pub margin_bottom: u16,
    /// `content`, `wide` or `full`; sections only.
    pub width: String,
    /// `none`, `surface` (card using the theme's surface style) or `outline`.
    pub frame: String,
    /// Any of `desktop`, `tablet`, `mobile`.
    pub hide_on: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Block {
    pub id: String,
    #[serde(default)]
    pub style: BoxStyle,
    #[serde(flatten)]
    pub kind: BlockKind,
}

/// Serialised as `"type": "...", "props": {...}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "props", rename_all = "snake_case")]
pub enum BlockKind {
    /// Page header with logo, title and navigation links.
    Header {
        #[serde(default)]
        logo: String,
        #[serde(default)]
        logo_dark: String,
        #[serde(default = "d_logo_height")]
        logo_height: u16,
        #[serde(default)]
        title: String,
        #[serde(default)]
        links: Vec<Link>,
        #[serde(default)]
        show_subscribe: bool,
    },
    /// "All systems operational" banner computed from live state.
    OverallStatus {
        /// `banner`, `card` or `text`.
        #[serde(default = "d_banner")]
        variant: String,
        /// Overrides for the built-in wording; empty keeps the default.
        #[serde(default)]
        text_up: String,
        #[serde(default)]
        text_degraded: String,
        #[serde(default)]
        text_down: String,
        #[serde(default)]
        text_maintenance: String,
        #[serde(default = "d_true")]
        show_updated: bool,
    },
    /// Monitors with status, uptime bars and optional latency.
    MonitorList {
        #[serde(default)]
        title: String,
        #[serde(default)]
        monitors: Vec<MonitorRef>,
        #[serde(default = "d_true")]
        show_bars: bool,
        #[serde(default = "d_days")]
        days: u16,
        #[serde(default = "d_true")]
        show_uptime: bool,
        #[serde(default)]
        show_latency: bool,
        /// `comfortable` or `compact`.
        #[serde(default = "d_comfortable")]
        density: String,
    },
    /// Collapsible service groups; a group shows its worst member status.
    ServiceGroups {
        groups: Vec<ServiceGroup>,
        #[serde(default = "d_true")]
        show_bars: bool,
        #[serde(default = "d_days")]
        days: u16,
    },
    UptimeStats {
        #[serde(default)]
        title: String,
        /// Empty covers every monitor on the page.
        #[serde(default)]
        monitors: Vec<String>,
        /// Any of 1, 7, 30, 90, 365.
        #[serde(default = "d_periods")]
        periods: Vec<u16>,
    },
    ResponseChart {
        #[serde(default)]
        title: String,
        monitors: Vec<String>,
        /// 24, 168 or 720.
        #[serde(default = "d_hours")]
        hours: u16,
        #[serde(default = "d_chart_height")]
        height: u16,
    },
    /// Unresolved incidents; renders nothing when there are none unless `show_empty`.
    ActiveIncidents {
        #[serde(default)]
        title: String,
        #[serde(default)]
        show_empty: bool,
    },
    IncidentHistory {
        #[serde(default)]
        title: String,
        #[serde(default = "d_history_days")]
        days: u16,
        #[serde(default)]
        show_empty_days: bool,
    },
    Maintenance {
        #[serde(default)]
        title: String,
        #[serde(default)]
        show_empty: bool,
        #[serde(default)]
        show_completed: bool,
    },
    ProviderAnnouncements {
        #[serde(default)]
        title: String,
        providers: Vec<String>,
        #[serde(default = "d_limit")]
        limit: u16,
    },
    /// Markdown subset: headings, emphasis, lists, links, code. Raw HTML is escaped.
    Text { markdown: String },
    Heading {
        text: String,
        /// 1 to 4.
        #[serde(default = "d_level")]
        level: u8,
    },
    Image {
        url: String,
        #[serde(default)]
        alt: String,
        #[serde(default)]
        link: String,
        /// Percent of the column, 10 to 100.
        #[serde(default = "d_width")]
        width: u8,
    },
    Button {
        label: String,
        url: String,
        /// `solid`, `outline` or `link`.
        #[serde(default = "d_solid")]
        variant: String,
    },
    Separator {
        /// `line`, `dashed` or `space`.
        #[serde(default = "d_line")]
        variant: String,
        #[serde(default = "d_spacing")]
        spacing: u16,
    },
    Contact {
        #[serde(default)]
        title: String,
        #[serde(default)]
        email: String,
        #[serde(default)]
        phone: String,
        #[serde(default)]
        url: String,
        #[serde(default)]
        note: String,
    },
    SocialLinks {
        /// `network` is github, x, mastodon, bluesky, linkedin, discord, telegram, youtube or website.
        links: Vec<SocialLink>,
    },
    SubscribeForm {
        #[serde(default)]
        title: String,
        #[serde(default)]
        description: String,
        #[serde(default)]
        button: String,
    },
    Footer {
        #[serde(default)]
        text: String,
        #[serde(default)]
        links: Vec<Link>,
    },
    /// Rendered from the declarative output of a plugin; never raw HTML.
    Plugin {
        plugin_id: String,
        component: String,
        #[serde(default)]
        config: Value,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub label: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SocialLink {
    pub network: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MonitorRef {
    pub id: String,
    /// Public display name; empty uses the monitor's name.
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServiceGroup {
    pub name: String,
    pub monitors: Vec<MonitorRef>,
    #[serde(default)]
    pub collapsed: bool,
}

fn d_true() -> bool {
    true
}
fn d_logo_height() -> u16 {
    36
}
fn d_banner() -> String {
    "banner".into()
}
fn d_comfortable() -> String {
    "comfortable".into()
}
fn d_solid() -> String {
    "solid".into()
}
fn d_line() -> String {
    "line".into()
}
fn d_days() -> u16 {
    90
}
fn d_history_days() -> u16 {
    14
}
fn d_periods() -> Vec<u16> {
    vec![1, 7, 30, 90]
}
fn d_hours() -> u16 {
    24
}
fn d_chart_height() -> u16 {
    180
}
fn d_limit() -> u16 {
    5
}
fn d_level() -> u8 {
    2
}
fn d_width() -> u8 {
    100
}
fn d_spacing() -> u16 {
    24
}

impl Default for Palette {
    fn default() -> Self {
        Self::light()
    }
}

impl Palette {
    pub fn light() -> Self {
        Self {
            background: "#f7f8f8".into(),
            surface: "#ffffff".into(),
            text: "#14191c".into(),
            muted: "#5b666c".into(),
            border: "#dfe4e6".into(),
            accent: "#2f4de0".into(),
            up: "#1a8754".into(),
            degraded: "#b7791f".into(),
            down: "#c8372d".into(),
            maintenance: "#5f7085".into(),
        }
    }

    pub fn dark() -> Self {
        Self {
            background: "#0f1416".into(),
            surface: "#171e21".into(),
            text: "#e8eded".into(),
            muted: "#93a1a6".into(),
            border: "#29343a".into(),
            accent: "#93a5ff".into(),
            up: "#3fb87f".into(),
            degraded: "#e0a63f".into(),
            down: "#ee6a5f".into(),
            maintenance: "#9fb0c4".into(),
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            mode: "auto".into(),
            colors: Palette::light(),
            colors_dark: Palette::dark(),
            font_body: "system".into(),
            font_heading: "system".into(),
            font_size: 16,
            radius: 8,
            width: 880,
            surface_style: "outlined".into(),
            background: Background::None,
        }
    }
}

impl Default for BoxStyle {
    fn default() -> Self {
        Self {
            background: Background::None,
            color: String::new(),
            align: "left".into(),
            padding_y: 0,
            padding_x: 0,
            margin_bottom: 24,
            width: "content".into(),
            frame: "none".into(),
            hide_on: vec![],
        }
    }
}
