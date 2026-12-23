//! Structural limits for stored layouts and lenient normalisation of incoming ones.
//!
//! [`normalise`] repairs what has an obvious repair (ranges, unknown options, missing IDs);
//! [`validate`] rejects the rest, naming each field, and runs before a layout is stored.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use monitorly_core::{Error, Result, time::zone};
use serde_json::Value;

use crate::{
    color::Rgb,
    html::{asset_url, link_url, valid_id},
    schema::*,
};

pub const MAX_SECTIONS: usize = 60;
pub const MAX_COLUMNS: usize = 4;
pub const MAX_BLOCKS: usize = 300;
pub const MAX_MONITORS_PER_BLOCK: usize = 300;
/// Every row carries up to ninety bars, so this bounds the size of the page.
pub const MAX_MONITORS_PER_PAGE: usize = 1_000;
/// More lines than this cannot be told apart in one chart.
pub const MAX_CHART_MONITORS: usize = 6;
const MAX_LINKS: usize = 20;
const MAX_GROUPS: usize = 60;
const SHORT: usize = 200;
const MEDIUM: usize = 1000;
const MARKDOWN: usize = 20_000;
const CSS: usize = 65_536;
const PLUGIN_CONFIG: usize = 16_384;

const MODES: &[&str] = &["auto", "light", "dark"];
const FONTS: &[&str] = &["system", "serif", "mono", "rounded", "humanist", "geometric"];
const SURFACES: &[&str] = &["outlined", "flat", "raised"];
const FITS: &[&str] = &["cover", "contain", "tile"];
const ALIGN: &[&str] = &["left", "center", "right"];
const WIDTHS: &[&str] = &["content", "wide", "full"];
const FRAMES: &[&str] = &["none", "surface", "outline"];
const DEVICES: &[&str] = &["desktop", "tablet", "mobile"];
const BANNERS: &[&str] = &["banner", "card", "text"];
const DENSITIES: &[&str] = &["comfortable", "compact"];
const BUTTONS: &[&str] = &["solid", "outline", "link"];
const LINES: &[&str] = &["line", "dashed", "space"];
pub const NETWORKS: &[&str] =
    &["website", "github", "x", "mastodon", "bluesky", "linkedin", "discord", "telegram", "youtube"];
pub const PERIODS: &[u16] = &[1, 7, 30, 90, 365];
pub const CHART_HOURS: &[u16] = &[24, 168, 720];

#[derive(Default)]
struct Checker {
    fields: BTreeMap<String, String>,
    first: Option<String>,
}

impl Checker {
    fn fail(&mut self, field: &str, message: impl Into<String>) {
        // A hostile document could otherwise produce an error per element.
        if self.fields.len() < 50 {
            let message = message.into();
            self.first.get_or_insert_with(|| format!("{field}: {message}"));
            self.fields.insert(field.to_owned(), message);
        }
    }

    fn len(&mut self, field: &str, text: &str, max: usize) {
        if text.chars().count() > max {
            self.fail(field, format!("must be at most {max} characters"));
        }
    }

    fn count(&mut self, field: &str, n: usize, max: usize) {
        if n > max {
            self.fail(field, format!("must have at most {max} entries"));
        }
    }

    fn one_of(&mut self, field: &str, value: &str, options: &[&str]) {
        if !options.contains(&value) {
            self.fail(field, format!("must be one of {}", options.join(", ")));
        }
    }

    fn range(&mut self, field: &str, value: impl Into<u32>, min: u32, max: u32) {
        if !(min..=max).contains(&value.into()) {
            self.fail(field, format!("must be between {min} and {max}"));
        }
    }

    fn color(&mut self, field: &str, value: &str, optional: bool) {
        if !(optional && value.is_empty()) && Rgb::parse(value).is_none() {
            self.fail(field, "must be a colour such as #2f4de0");
        }
    }

    fn link(&mut self, field: &str, url: &str, optional: bool) {
        if !(optional && url.is_empty()) && link_url(url).is_none() {
            self.fail(field, "must be an http, https, mailto or tel address");
        }
    }

    fn asset(&mut self, field: &str, url: &str, optional: bool) {
        if !(optional && url.is_empty()) && asset_url(url).is_none() {
            self.fail(field, "must be an uploaded image");
        }
    }

    fn links(&mut self, field: &str, links: &[Link]) {
        self.count(field, links.len(), MAX_LINKS);
        for (i, link) in links.iter().enumerate() {
            self.len(&format!("{field}[{i}].label"), &link.label, SHORT);
            self.link(&format!("{field}[{i}].url"), &link.url, false);
        }
    }

    fn finish(self) -> Result<()> {
        match self.first {
            None => Ok(()),
            Some(message) => Err(Error::Validation { message, fields: self.fields }),
        }
    }

    fn size(&mut self, layout: &Layout) {
        self.count("sections", layout.sections.len(), MAX_SECTIONS);
        let blocks = || layout.sections.iter().flat_map(|s| &s.columns).flat_map(|c| &c.blocks);
        if blocks().count() > MAX_BLOCKS {
            self.fail("sections", format!("the page must have at most {MAX_BLOCKS} blocks"));
        }
        let shown: usize = blocks()
            .map(|b| match &b.kind {
                BlockKind::MonitorList { monitors, .. } => monitors.len(),
                BlockKind::ServiceGroups { groups, .. } => groups.iter().map(|g| g.monitors.len()).sum(),
                BlockKind::UptimeStats { monitors, .. } => monitors.len(),
                // A chart holds far more points than a row has bars.
                BlockKind::ResponseChart { monitors, .. } => monitors.len() * 5,
                BlockKind::IncidentHistory { .. } => 5,
                _ => 0,
            })
            .sum();
        if shown > MAX_MONITORS_PER_PAGE {
            self.fail(
                "sections",
                format!("the page shows too many monitors; at most {MAX_MONITORS_PER_PAGE} rows fit"),
            );
        }
    }

    fn monitor(&mut self, field: &str, id: &str) {
        if !valid_id(id) {
            self.fail(field, "is not a valid monitor");
        }
    }

    fn monitor_ids(&mut self, field: &str, ids: &[String], max: usize) {
        self.count(field, ids.len(), max);
        for (i, id) in ids.iter().enumerate().take(max) {
            self.monitor(&format!("{field}[{i}]"), id);
        }
    }

    fn monitor_refs(&mut self, field: &str, refs: &[MonitorRef]) {
        self.count(field, refs.len(), MAX_MONITORS_PER_BLOCK);
        for (i, r) in refs.iter().enumerate().take(MAX_MONITORS_PER_BLOCK) {
            self.monitor(&format!("{field}[{i}].id"), &r.id);
            self.len(&format!("{field}[{i}].label"), &r.label, SHORT);
            self.len(&format!("{field}[{i}].description"), &r.description, MEDIUM);
        }
    }

    fn background(&mut self, field: &str, background: &Background) {
        match background {
            Background::None => {}
            Background::Solid { color } => self.color(&format!("{field}.color"), color, false),
            Background::Gradient { from, to, angle } => {
                self.color(&format!("{field}.from"), from, false);
                self.color(&format!("{field}.to"), to, false);
                self.range(&format!("{field}.angle"), *angle, 0, 360);
            }
            Background::Image { url, fit, overlay } => {
                self.asset(&format!("{field}.url"), url, false);
                self.one_of(&format!("{field}.fit"), fit, FITS);
                self.color(&format!("{field}.overlay"), overlay, true);
            }
        }
    }

    fn style(&mut self, field: &str, style: &BoxStyle) {
        self.background(&format!("{field}.background"), &style.background);
        self.color(&format!("{field}.color"), &style.color, true);
        self.one_of(&format!("{field}.align"), &style.align, ALIGN);
        self.one_of(&format!("{field}.width"), &style.width, WIDTHS);
        self.one_of(&format!("{field}.frame"), &style.frame, FRAMES);
        self.range(&format!("{field}.padding_y"), style.padding_y, 0, 200);
        self.range(&format!("{field}.padding_x"), style.padding_x, 0, 200);
        self.range(&format!("{field}.margin_bottom"), style.margin_bottom, 0, 200);
        self.count(&format!("{field}.hide_on"), style.hide_on.len(), DEVICES.len());
        for device in style.hide_on.iter().take(DEVICES.len()) {
            self.one_of(&format!("{field}.hide_on"), device, DEVICES);
        }
    }

    fn theme(&mut self, theme: &Theme) {
        self.one_of("theme.mode", &theme.mode, MODES);
        self.palette("theme.colors", &theme.colors);
        self.palette("theme.colors_dark", &theme.colors_dark);
        self.one_of("theme.font_body", &theme.font_body, FONTS);
        self.one_of("theme.font_heading", &theme.font_heading, FONTS);
        self.range("theme.font_size", theme.font_size, 14, 20);
        self.range("theme.radius", theme.radius, 0, 24);
        self.range("theme.width", theme.width, 640, 1280);
        self.one_of("theme.surface_style", &theme.surface_style, SURFACES);
        self.background("theme.background", &theme.background);
    }

    fn palette(&mut self, field: &str, p: &Palette) {
        for (name, value) in p.entries() {
            self.color(&format!("{field}.{name}"), value, false);
        }
    }
}

impl Palette {
    pub(crate) fn entries(&self) -> [(&'static str, &String); 10] {
        [
            ("background", &self.background),
            ("surface", &self.surface),
            ("text", &self.text),
            ("muted", &self.muted),
            ("border", &self.border),
            ("accent", &self.accent),
            ("up", &self.up),
            ("degraded", &self.degraded),
            ("down", &self.down),
            ("maintenance", &self.maintenance),
        ]
    }
}

/// Only the limits on the amount of content. Drafts may be incomplete, but not arbitrarily large:
/// a short document can repeat a monitor thousands of times.
pub fn check_size(layout: &Layout) -> Result<()> {
    let mut c = Checker::default();
    c.size(layout);
    c.finish()
}

/// Checks a theme on its own. Fields are named like in a layout, for example `theme.colors.text`.
pub fn validate_theme(theme: &Theme) -> Result<()> {
    let mut c = Checker::default();
    c.theme(theme);
    c.finish()
}

/// Checks every limit. The error lists each offending field by path, for example
/// `sections[0].columns[1].blocks[2].props.url`.
pub fn validate(layout: &Layout) -> Result<()> {
    let mut c = Checker::default();
    c.theme(&layout.theme);

    let s = &layout.settings;
    c.len("settings.title", &s.title, SHORT);
    c.len("settings.description", &s.description, MEDIUM);
    c.asset("settings.favicon", &s.favicon, true);
    c.asset("settings.social_image", &s.social_image, true);
    if s.custom_css.len() > CSS {
        c.fail("settings.custom_css", "must be at most 64 KB");
    }
    if s.language.len() > 35 || !s.language.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        c.fail("settings.language", "must be a language code such as en or de");
    }
    if !s.timezone.is_empty() && zone(&s.timezone).is_none() {
        c.fail("settings.timezone", "must be a time zone such as Europe/London");
    }

    c.size(layout);
    let mut ids = HashSet::new();
    let mut id = |c: &mut Checker, field: &str, id: &str| {
        if !valid_id(id) {
            c.fail(&format!("{field}.id"), "must be 1 to 64 letters, digits, hyphens or underscores");
        } else if !ids.insert(id.to_owned()) {
            c.fail(&format!("{field}.id"), "is used more than once");
        }
    };
    for (si, section) in layout.sections.iter().enumerate().take(MAX_SECTIONS) {
        let path = format!("sections[{si}]");
        id(&mut c, &path, &section.id);
        c.len(&format!("{path}.name"), &section.name, SHORT);
        c.style(&format!("{path}.style"), &section.style);
        c.range(&format!("{path}.columns"), section.columns.len() as u32, 1, MAX_COLUMNS as u32);
        if section.columns.iter().map(|c| u32::from(c.span)).sum::<u32>() > 12 {
            c.fail(&format!("{path}.columns"), "must not be wider than 12 in total");
        }
        for (ci, column) in section.columns.iter().enumerate().take(MAX_COLUMNS) {
            let path = format!("{path}.columns[{ci}]");
            id(&mut c, &path, &column.id);
            c.range(&format!("{path}.span"), column.span, 1, 12);
            for (bi, block) in column.blocks.iter().enumerate().take(MAX_BLOCKS) {
                let path = format!("{path}.blocks[{bi}]");
                id(&mut c, &path, &block.id);
                c.style(&format!("{path}.style"), &block.style);
                block_props(&mut c, &format!("{path}.props"), &block.kind);
            }
        }
    }
    c.finish()
}

fn block_props(c: &mut Checker, path: &str, kind: &BlockKind) {
    let at = |name: &str| format!("{path}.{name}");
    match kind {
        BlockKind::Header { logo, logo_dark, logo_height, title, links, show_subscribe: _ } => {
            c.asset(&at("logo"), logo, true);
            c.asset(&at("logo_dark"), logo_dark, true);
            c.range(&at("logo_height"), *logo_height, 16, 160);
            c.len(&at("title"), title, SHORT);
            c.links(&at("links"), links);
        }
        BlockKind::OverallStatus {
            variant,
            text_up,
            text_degraded,
            text_down,
            text_maintenance,
            show_updated: _,
        } => {
            c.one_of(&at("variant"), variant, BANNERS);
            c.len(&at("text_up"), text_up, SHORT);
            c.len(&at("text_degraded"), text_degraded, SHORT);
            c.len(&at("text_down"), text_down, SHORT);
            c.len(&at("text_maintenance"), text_maintenance, SHORT);
        }
        BlockKind::MonitorList { title, monitors, days, density, .. } => {
            c.len(&at("title"), title, SHORT);
            c.monitor_refs(&at("monitors"), monitors);
            c.range(&at("days"), *days, 7, 365);
            c.one_of(&at("density"), density, DENSITIES);
        }
        BlockKind::ServiceGroups { groups, days, .. } => {
            c.count(&at("groups"), groups.len(), MAX_GROUPS);
            for (i, group) in groups.iter().enumerate().take(MAX_GROUPS) {
                c.len(&at(&format!("groups[{i}].name")), &group.name, SHORT);
                c.monitor_refs(&at(&format!("groups[{i}].monitors")), &group.monitors);
            }
            c.range(&at("days"), *days, 7, 365);
        }
        BlockKind::UptimeStats { title, monitors, periods } => {
            c.len(&at("title"), title, SHORT);
            c.monitor_ids(&at("monitors"), monitors, MAX_MONITORS_PER_BLOCK);
            c.range(&at("periods"), periods.len() as u32, 1, PERIODS.len() as u32);
            if !periods.iter().all(|p| PERIODS.contains(p)) {
                c.fail(&at("periods"), "must be 1, 7, 30, 90 or 365 days");
            }
        }
        BlockKind::ResponseChart { title, monitors, hours, height } => {
            c.len(&at("title"), title, SHORT);
            c.monitor_ids(&at("monitors"), monitors, MAX_CHART_MONITORS);
            if !CHART_HOURS.contains(hours) {
                c.fail(&at("hours"), "must be 24, 168 or 720 hours");
            }
            c.range(&at("height"), *height, 80, 600);
        }
        BlockKind::ActiveIncidents { title, .. } | BlockKind::Maintenance { title, .. } => {
            c.len(&at("title"), title, SHORT);
        }
        BlockKind::IncidentHistory { title, days, .. } => {
            c.len(&at("title"), title, SHORT);
            c.range(&at("days"), *days, 1, 365);
        }
        BlockKind::ProviderAnnouncements { title, providers, limit } => {
            c.len(&at("title"), title, SHORT);
            c.count(&at("providers"), providers.len(), 100);
            for provider in providers.iter().take(100) {
                c.len(&at("providers"), provider, 100);
            }
            c.range(&at("limit"), *limit, 1, 50);
        }
        BlockKind::Text { markdown } => c.len(&at("markdown"), markdown, MARKDOWN),
        BlockKind::Heading { text, level } => {
            c.len(&at("text"), text, SHORT);
            c.range(&at("level"), *level, 1, 4);
        }
        BlockKind::Image { url, alt, link, width } => {
            c.asset(&at("url"), url, true);
            c.len(&at("alt"), alt, MEDIUM);
            c.link(&at("link"), link, true);
            c.range(&at("width"), *width, 10, 100);
        }
        BlockKind::Button { label, url, variant } => {
            c.len(&at("label"), label, SHORT);
            c.link(&at("url"), url, true);
            c.one_of(&at("variant"), variant, BUTTONS);
        }
        BlockKind::Separator { variant, spacing } => {
            c.one_of(&at("variant"), variant, LINES);
            c.range(&at("spacing"), *spacing, 0, 200);
        }
        BlockKind::Contact { title, email, phone, url, note } => {
            c.len(&at("title"), title, SHORT);
            c.len(&at("email"), email, 254);
            if !email.is_empty() && link_url(&format!("mailto:{email}")).is_none_or(|_| !email.contains('@'))
            {
                c.fail(&at("email"), "must be an email address");
            }
            c.len(&at("phone"), phone, 50);
            if !phone.chars().all(|ch| ch.is_ascii_digit() || " +()-./".contains(ch)) {
                c.fail(&at("phone"), "must be a phone number");
            }
            c.link(&at("url"), url, true);
            c.len(&at("note"), note, MEDIUM);
        }
        BlockKind::SocialLinks { links } => {
            c.count(&at("links"), links.len(), MAX_LINKS);
            for (i, link) in links.iter().enumerate().take(MAX_LINKS) {
                c.one_of(&at(&format!("links[{i}].network")), &link.network, NETWORKS);
                c.link(&at(&format!("links[{i}].url")), &link.url, false);
            }
        }
        BlockKind::SubscribeForm { title, description, button } => {
            c.len(&at("title"), title, SHORT);
            c.len(&at("description"), description, MEDIUM);
            c.len(&at("button"), button, SHORT);
        }
        BlockKind::Footer { text, links } => {
            c.len(&at("text"), text, MEDIUM);
            c.links(&at("links"), links);
        }
        BlockKind::Plugin { plugin_id, component, config } => {
            c.len(&at("plugin_id"), plugin_id, SHORT);
            c.len(&at("component"), component, SHORT);
            if config.to_string().len() > PLUGIN_CONFIG {
                c.fail(&at("config"), "is too large");
            }
        }
    }
}

/// Parses a layout of any known version, fills defaults, clamps ranges and replaces unknown
/// options. Text, links and structure are left for [`validate`], so a half-typed draft still renders.
pub fn normalise(mut value: Value) -> Result<Layout> {
    migrate(&mut value)?;
    fill_ids(&mut value);
    let mut layout: Layout = serde_path_to_error::deserialize(value).map_err(|e| {
        let path = e.path().to_string();
        Error::field(if path == "." { "layout" } else { &path }, e.inner().to_string())
    })?;
    let t = &mut layout.theme;
    option(&mut t.mode, MODES);
    option(&mut t.font_body, FONTS);
    option(&mut t.font_heading, FONTS);
    option(&mut t.surface_style, SURFACES);
    t.font_size = t.font_size.clamp(14, 20);
    t.radius = t.radius.min(24);
    t.width = t.width.clamp(640, 1280);
    repair_palette(&mut t.colors, Palette::light());
    repair_palette(&mut t.colors_dark, Palette::dark());
    repair_background(&mut t.background);
    if !layout.settings.timezone.is_empty() && zone(&layout.settings.timezone).is_none() {
        layout.settings.timezone.clear();
    }
    for section in &mut layout.sections {
        repair_style(&mut section.style);
        for column in &mut section.columns {
            column.span = column.span.clamp(1, 12);
            for block in &mut column.blocks {
                repair_style(&mut block.style);
                repair_props(&mut block.kind);
            }
        }
    }
    Ok(layout)
}

/// Brings an older document up to [`SCHEMA_VERSION`]. Newer documents pass through: unknown fields
/// are ignored and unknown block types are reported by the parser.
fn migrate(value: &mut Value) -> Result<()> {
    let Some(doc) = value.as_object_mut() else {
        return Err(Error::field("layout", "must be an object"));
    };
    // Documents written before versioning have the shape of version 1.
    if doc.get("version").and_then(Value::as_u64).unwrap_or(0) == 0 {
        doc.insert("version".into(), SCHEMA_VERSION.into());
    }
    doc.entry("sections").or_insert_with(|| Value::Array(vec![]));
    Ok(())
}

/// Gives sections, columns and blocks without an ID, or with a repeated one, a unique ID.
fn fill_ids(doc: &mut Value) {
    let mut seen = HashSet::new();
    let mut next = 0u32;
    // Keep IDs already in use from being handed out below.
    let mut taken = HashSet::new();
    collect_ids(doc, &mut taken);
    let mut fix = |node: &mut Value, prefix: &str| {
        let Some(node) = node.as_object_mut() else { return };
        let id = node.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
        if id.is_empty() || !seen.insert(id) {
            let id = loop {
                next += 1;
                let id = format!("{prefix}{next}");
                if !taken.contains(&id) {
                    break id;
                }
            };
            seen.insert(id.clone());
            node.insert("id".into(), id.into());
        }
    };
    for section in children(doc, "sections") {
        fix(section, "s");
        let columns = section.get("columns").and_then(Value::as_array).map_or(1, Vec::len).max(1);
        for column in children(section, "columns") {
            fix(column, "c");
            if let Some(column) = column.as_object_mut() {
                column.entry("span").or_insert_with(|| (12 / columns).max(1).into());
                column.entry("blocks").or_insert_with(|| Value::Array(vec![]));
            }
            for block in children(column, "blocks") {
                fix(block, "b");
            }
        }
    }
}

fn collect_ids(node: &Value, out: &mut HashSet<String>) {
    if let Some(id) = node.get("id").and_then(Value::as_str) {
        out.insert(id.to_owned());
    }
    for key in ["sections", "columns", "blocks"] {
        for child in node.get(key).and_then(Value::as_array).into_iter().flatten() {
            collect_ids(child, out);
        }
    }
}

fn children<'a>(node: &'a mut Value, key: &str) -> impl Iterator<Item = &'a mut Value> {
    node.get_mut(key).and_then(Value::as_array_mut).into_iter().flatten()
}

/// Replaces an unknown option with the first, default one.
fn option(value: &mut String, options: &[&str]) {
    if !options.contains(&value.as_str()) {
        *value = options[0].to_owned();
    }
}

fn repair_color(value: &mut String, fallback: &str) {
    if Rgb::parse(value).is_none() {
        *value = fallback.to_owned();
    }
}

fn repair_palette(p: &mut Palette, base: Palette) {
    let fields = [
        (&mut p.background, base.background),
        (&mut p.surface, base.surface),
        (&mut p.text, base.text),
        (&mut p.muted, base.muted),
        (&mut p.border, base.border),
        (&mut p.accent, base.accent),
        (&mut p.up, base.up),
        (&mut p.degraded, base.degraded),
        (&mut p.down, base.down),
        (&mut p.maintenance, base.maintenance),
    ];
    for (value, fallback) in fields {
        repair_color(value, &fallback);
    }
}

fn repair_background(background: &mut Background) {
    match background {
        Background::Gradient { angle, .. } => *angle = (*angle).min(360),
        Background::Image { fit, .. } => option(fit, FITS),
        Background::None | Background::Solid { .. } => {}
    }
}

fn repair_style(style: &mut BoxStyle) {
    repair_background(&mut style.background);
    if !style.color.is_empty() {
        repair_color(&mut style.color, "");
    }
    option(&mut style.align, ALIGN);
    option(&mut style.width, WIDTHS);
    option(&mut style.frame, FRAMES);
    style.padding_y = style.padding_y.min(200);
    style.padding_x = style.padding_x.min(200);
    style.margin_bottom = style.margin_bottom.min(200);
    style.hide_on.retain(|d| DEVICES.contains(&d.as_str()));
    style.hide_on.sort();
    style.hide_on.dedup();
}

fn repair_props(kind: &mut BlockKind) {
    match kind {
        BlockKind::Header { logo_height, .. } => *logo_height = (*logo_height).clamp(16, 160),
        BlockKind::OverallStatus { variant, .. } => option(variant, BANNERS),
        BlockKind::MonitorList { days, density, .. } => {
            *days = (*days).clamp(7, 365);
            option(density, DENSITIES);
        }
        BlockKind::ServiceGroups { days, .. } => *days = (*days).clamp(7, 365),
        BlockKind::UptimeStats { periods, .. } => {
            periods.retain(|p| PERIODS.contains(p));
            periods.sort_unstable();
            periods.dedup();
            if periods.is_empty() {
                *periods = vec![1, 7, 30, 90];
            }
        }
        BlockKind::ResponseChart { hours, height, .. } => {
            *hours = CHART_HOURS.iter().copied().find(|h| *hours <= *h).unwrap_or(720);
            *height = (*height).clamp(80, 600);
        }
        BlockKind::IncidentHistory { days, .. } => *days = (*days).clamp(1, 365),
        BlockKind::ProviderAnnouncements { limit, .. } => *limit = (*limit).clamp(1, 50),
        BlockKind::Heading { level, .. } => *level = (*level).clamp(1, 4),
        BlockKind::Image { width, .. } => *width = (*width).clamp(10, 100),
        BlockKind::Button { variant, .. } => option(variant, BUTTONS),
        BlockKind::Separator { variant, spacing } => {
            option(variant, LINES);
            *spacing = (*spacing).min(200);
        }
        BlockKind::SocialLinks { links } => {
            for link in links {
                option(&mut link.network, NETWORKS);
            }
        }
        BlockKind::ActiveIncidents { .. }
        | BlockKind::Maintenance { .. }
        | BlockKind::Text { .. }
        | BlockKind::Contact { .. }
        | BlockKind::SubscribeForm { .. }
        | BlockKind::Footer { .. }
        | BlockKind::Plugin { .. } => {}
    }
}

pub(crate) fn blocks(layout: &Layout) -> impl Iterator<Item = &Block> {
    layout.sections.iter().flat_map(|s| &s.columns).flat_map(|c| &c.blocks)
}

/// IDs of every monitor the layout shows, for loading data and checking ownership.
pub fn referenced_monitors(layout: &Layout) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for block in blocks(layout) {
        match &block.kind {
            BlockKind::MonitorList { monitors, .. } => out.extend(monitors.iter().map(|m| m.id.clone())),
            BlockKind::ServiceGroups { groups, .. } => {
                out.extend(groups.iter().flat_map(|g| &g.monitors).map(|m| m.id.clone()));
            }
            BlockKind::UptimeStats { monitors, .. } | BlockKind::ResponseChart { monitors, .. } => {
                out.extend(monitors.iter().cloned());
            }
            _ => {}
        }
    }
    out
}

pub fn referenced_providers(layout: &Layout) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for block in blocks(layout) {
        if let BlockKind::ProviderAnnouncements { providers, .. } = &block.kind {
            out.extend(providers.iter().cloned());
        }
    }
    out
}

/// How much history the layout displays; zero or empty means the data is not needed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DataNeeds {
    /// Days of [`crate::data::PublicMonitor::days`].
    pub max_days: u16,
    /// Keys of [`crate::data::PublicMonitor::uptime`].
    pub uptime_periods: BTreeSet<u16>,
    /// Hours of [`crate::data::PublicMonitor::latency`].
    pub latency_hours: u16,
    /// Days of resolved incidents, completed maintenance and provider announcements.
    pub history_days: u16,
}

pub fn data_needs(layout: &Layout) -> DataNeeds {
    let mut needs = DataNeeds::default();
    for block in blocks(layout) {
        match &block.kind {
            BlockKind::MonitorList { days, show_bars, show_uptime, .. } => {
                if *show_bars || *show_uptime {
                    needs.max_days = needs.max_days.max(*days);
                }
                if *show_uptime && PERIODS.contains(days) {
                    needs.uptime_periods.insert(*days);
                }
            }
            BlockKind::ServiceGroups { days, show_bars: true, .. } => {
                needs.max_days = needs.max_days.max(*days);
                if PERIODS.contains(days) {
                    needs.uptime_periods.insert(*days);
                }
            }
            BlockKind::UptimeStats { periods, .. } => needs.uptime_periods.extend(periods),
            BlockKind::ResponseChart { hours, .. } => needs.latency_hours = needs.latency_hours.max(*hours),
            BlockKind::IncidentHistory { days, .. } => needs.history_days = needs.history_days.max(*days),
            BlockKind::Maintenance { show_completed: true, .. } | BlockKind::ProviderAnnouncements { .. } => {
                needs.history_days = needs.history_days.max(14);
            }
            _ => {}
        }
    }
    needs
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn needs_cover_every_block() {
        let block = |kind: &str, props: Value| json!({"type": kind, "props": props});
        let layout = normalise(json!({"sections": [{"columns": [{"blocks": [
            block("monitor_list", json!({"monitors": [{"id": "a"}], "days": 60})),
            block("service_groups", json!({"groups": [{"name": "g", "monitors": [{"id": "b"}]}], "days": 90})),
            block("uptime_stats", json!({"monitors": ["c"], "periods": [7]})),
            block("response_chart", json!({"monitors": ["d"], "hours": 100})),
            block("incident_history", json!({"days": 30})),
            block("provider_announcements", json!({"providers": ["hetzner"]})),
        ]}]}]}))
        .unwrap();
        assert_eq!(
            data_needs(&layout),
            DataNeeds { max_days: 90, uptime_periods: [7, 90].into(), latency_hours: 168, history_days: 30 }
        );
        assert_eq!(referenced_monitors(&layout), ["a", "b", "c", "d"].map(String::from).into());
        assert_eq!(referenced_providers(&layout), ["hetzner".to_owned()].into());
        assert_eq!(data_needs(&normalise(json!({})).unwrap()), DataNeeds::default());
    }
}
