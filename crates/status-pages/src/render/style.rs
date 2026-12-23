//! Turns the theme and per-element styles into CSS. Every value is re-parsed here, so an unvalidated
//! layout cannot place text in the stylesheet.

use std::{fmt::Write, sync::LazyLock};

use crate::{
    color::{BLACK, GRAPHIC, Rgb, TEXT, WHITE},
    html::{asset_url, safe_id},
    schema::*,
};

/// Comments and line breaks removed once per process.
fn minify(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some((before, after)) = rest.split_once("/*") {
        out.push_str(before);
        rest = after.split_once("*/").map_or("", |(_, r)| r);
    }
    out.push_str(rest);
    out.replace('\n', "")
}

pub static PAGE_CSS: LazyLock<String> = LazyLock::new(|| minify(include_str!("page.css")));
pub static EDITOR_CSS: LazyLock<String> = LazyLock::new(|| minify(include_str!("editor.css")));

fn font(name: &str) -> &'static str {
    match name {
        "serif" => "Charter,\"Bitstream Charter\",\"Sitka Text\",Cambria,Georgia,serif",
        "mono" => MONO,
        "rounded" => {
            "ui-rounded,\"Hiragino Maru Gothic ProN\",Quicksand,Comfortaa,\"Arial Rounded MT Bold\",Nunito,Calibri,sans-serif"
        }
        "humanist" => {
            "Seravek,\"Gill Sans Nova\",Ubuntu,Calibri,\"DejaVu Sans\",\"Source Sans 3\",sans-serif"
        }
        "geometric" => {
            "Avenir,\"Avenir Next\",Montserrat,\"Century Gothic\",Corbel,\"URW Gothic\",sans-serif"
        }
        _ => {
            "system-ui,-apple-system,\"Segoe UI Variable Text\",\"Segoe UI\",Roboto,\"Noto Sans\",\"Helvetica Neue\",Arial,sans-serif"
        }
    }
}

const MONO: &str = "ui-monospace,\"Cascadia Code\",\"SF Mono\",Menlo,Consolas,\"DejaVu Sans Mono\",monospace";

/// A palette with the backgrounds its text may sit on.
#[derive(Clone)]
pub struct Scheme {
    grounds: Vec<Rgb>,
    surface: Rgb,
    text: Rgb,
    muted: Rgb,
    border: Rgb,
    accent: Rgb,
    /// up, degraded, down, maintenance
    status: [Rgb; 4],
    /// An explicit text colour is used as given.
    fixed_text: bool,
}

const STATUS: [&str; 4] = ["up", "degraded", "down", "maintenance"];
/// Chart lines after the accent; hues avoid the status colours where possible.
const SERIES: [&str; 5] = ["#f47230", "#00a888", "#e24d8b", "#8a6ff0", "#c08400"];

impl Scheme {
    fn new(p: &Palette, base: &Palette, background: &Background) -> Self {
        let get = |v: &str, d: &str| Rgb::parse(v).or_else(|| Rgb::parse(d)).unwrap_or(BLACK);
        let bg = get(&p.background, &base.background).over(WHITE);
        Self {
            grounds: grounds(background, bg).unwrap_or_else(|| vec![bg]),
            surface: get(&p.surface, &base.surface).over(bg),
            text: get(&p.text, &base.text).over(bg),
            muted: get(&p.muted, &base.muted).over(bg),
            border: get(&p.border, &base.border).over(bg),
            accent: get(&p.accent, &base.accent).over(bg),
            status: [
                get(&p.up, &base.up).over(bg),
                get(&p.degraded, &base.degraded).over(bg),
                get(&p.down, &base.down).over(bg),
                get(&p.maintenance, &base.maintenance).over(bg),
            ],
            fixed_text: false,
        }
    }

    /// The scheme inside an element with its own background or text colour.
    fn within(&self, grounds: Vec<Rgb>, color: Option<Rgb>) -> Self {
        let middle = grounds[0].mix(*grounds.last().unwrap_or(&grounds[0]), 0.5);
        let keep = grounds.iter().all(|g| self.text.contrast(*g) >= TEXT);
        let text = color.unwrap_or(if keep { self.text } else { middle.readable() });
        Self {
            surface: middle,
            text,
            muted: text.mix(middle, 0.25),
            border: middle.mix(text, 0.2),
            grounds,
            fixed_text: color.is_some(),
            ..self.clone()
        }
    }

    fn on_surface(&self) -> Self {
        Self { grounds: vec![self.surface], ..self.clone() }
    }

    fn all(&self) -> Vec<Rgb> {
        let mut all = self.grounds.clone();
        all.push(self.surface);
        all
    }

    fn tokens(&self, out: &mut String) {
        let all = self.all();
        let tints = self.status.map(|c| self.surface.mix(c, 0.08));
        let text = if self.fixed_text {
            self.text
        } else {
            self.text.ensure(&[all.as_slice(), &tints].concat(), TEXT)
        };
        let muted = self.muted.ensure(&all, TEXT);
        let accent = self.accent;
        let on_accent = accent.readable();
        let mut set = |name: &str, c: Rgb| _ = write!(out, "--{name}:{};", c.hex());
        set("bg", self.grounds[0]);
        set("surface", self.surface);
        set("text", text);
        set("muted", muted);
        set("border", self.border);
        set("rule", self.border.mix(self.text, 0.16));
        set("control", self.border.ensure(&all, GRAPHIC));
        set("fill", self.surface.mix(self.text, 0.06));
        set("accent", accent);
        // Move away from the label colour so hovering never lowers contrast.
        set("accent-hover", accent.mix(if on_accent == WHITE { BLACK } else { WHITE }, 0.14));
        set("on-accent", on_accent);
        set("accent-text", accent.ensure(&all, TEXT));
        set("accent-line", accent.ensure(&all, GRAPHIC));
        let idle = muted.mix(self.surface, 0.2);
        set("idle", idle);
        set("on-idle", idle.readable());
        for ((name, c), tint) in STATUS.iter().zip(self.status).zip(tints) {
            let mut behind = all.clone();
            behind.push(tint);
            set(name, c);
            set(&format!("on-{name}"), c.readable());
            set(&format!("{name}-text"), c.ensure(&behind, TEXT));
            set(&format!("{name}-tint"), tint);
        }
        set("tint-muted", muted.ensure(&tints, TEXT));
        for (i, c) in SERIES.iter().enumerate() {
            set(&format!("c{}", i + 2), Rgb::parse(c).unwrap_or(BLACK).ensure(&all, GRAPHIC));
        }
        out.push_str("color:var(--text);");
    }
}

/// Colours text may appear on for a background, or `None` when it adds nothing certain.
fn grounds(background: &Background, below: Rgb) -> Option<Vec<Rgb>> {
    match background {
        Background::None => None,
        Background::Solid { color } => Some(vec![Rgb::parse(color)?.over(below)]),
        Background::Gradient { from, to, .. } => {
            Some(vec![Rgb::parse(from)?.over(below), Rgb::parse(to)?.over(below)])
        }
        // A photograph is unknown; a strong overlay decides what the text sits on.
        Background::Image { overlay, .. } => {
            Rgb::parse(overlay).filter(|c| c.a >= 0.5).map(|c| vec![c.over(below)])
        }
    }
}

fn background_css(background: &Background) -> Option<String> {
    let color = |c: &str| Rgb::parse(c).map(Rgb::hex);
    match background {
        Background::None => None,
        Background::Solid { color: c } => Some(format!("background:{};", color(c)?)),
        Background::Gradient { from, to, angle } => {
            Some(format!("background:linear-gradient({}deg,{},{});", angle % 361, color(from)?, color(to)?))
        }
        Background::Image { url, fit, overlay } => {
            let url = asset_url(url)?;
            let place = match fit.as_str() {
                "tile" => "0 0/auto repeat",
                "contain" => "center/contain no-repeat",
                _ => "center/cover no-repeat",
            };
            let overlay = color(overlay).map(|c| format!("linear-gradient({c},{c}),")).unwrap_or_default();
            Some(format!("background:{overlay}url(\"{url}\") {place};"))
        }
    }
}

/// Emits `rule(scheme)` for the active mode, or for both when it follows the visitor.
struct Modes {
    light: Scheme,
    dark: Scheme,
    mode: Mode,
}

#[derive(PartialEq, Clone, Copy)]
enum Mode {
    Light,
    Dark,
    Auto,
}

impl Modes {
    fn new(theme: &Theme) -> Self {
        Self {
            light: Scheme::new(&theme.colors, &Palette::light(), &theme.background),
            dark: Scheme::new(&theme.colors_dark, &Palette::dark(), &theme.background),
            mode: match theme.mode.as_str() {
                "light" => Mode::Light,
                "dark" => Mode::Dark,
                _ => Mode::Auto,
            },
        }
    }

    fn map(&self, f: impl Fn(&Scheme) -> Scheme) -> Self {
        Self { light: f(&self.light), dark: f(&self.dark), mode: self.mode }
    }

    fn rule(&self, out: &mut String, selector: &str, extra: impl Fn(&Scheme) -> String) {
        let one = |out: &mut String, s: &Scheme| {
            _ = write!(out, "{selector}{{{}", extra(s));
            s.tokens(out);
            out.push('}');
        };
        match self.mode {
            Mode::Light => one(out, &self.light),
            Mode::Dark => one(out, &self.dark),
            Mode::Auto => {
                one(out, &self.light);
                out.push_str("@media (prefers-color-scheme:dark){");
                one(out, &self.dark);
                out.push('}');
            }
        }
    }
}

/// `(light, dark)` page colours for `<meta name="theme-color">`; one is `None` when unused.
pub fn theme_colors(theme: &Theme) -> (Option<String>, Option<String>) {
    let m = Modes::new(theme);
    (
        (m.mode != Mode::Dark).then(|| m.light.grounds[0].hex()),
        (m.mode != Mode::Light).then(|| m.dark.grounds[0].hex()),
    )
}

/// Status colour used by the generated favicon.
pub fn status_hex(theme: &Theme, index: Option<usize>) -> String {
    let m = Modes::new(theme);
    let s = if m.mode == Mode::Dark { &m.dark } else { &m.light };
    index.and_then(|i| s.status.get(i).copied()).unwrap_or(s.muted).hex()
}

/// Styles that depend only on the theme.
pub fn theme_css(theme: &Theme) -> String {
    let mut out = String::with_capacity(4096);
    let modes = Modes::new(theme);
    let radius = theme.radius.min(24);
    _ = write!(
        out,
        ":root{{color-scheme:{};--font:{};--font-heading:{};--font-mono:{MONO};--size:{}px;--width:{}px;--r:{radius}px;--r-s:{}px}}",
        match modes.mode {
            Mode::Light => "light",
            Mode::Dark => "dark",
            Mode::Auto => "light dark",
        },
        font(&theme.font_body),
        font(&theme.font_heading),
        theme.font_size.clamp(14, 20),
        theme.width.clamp(640, 1280),
        (f64::from(radius) * 0.75).round(),
    );
    modes.rule(&mut out, ":root", |s| {
        // Copies that stay readable from inside a coloured section, used by the tooltip and footer.
        let all = s.all();
        let text = s.text.ensure(&all, TEXT);
        format!(
            "--p-text:{};--p-bg:{};--page-muted:{};",
            text.hex(),
            text.readable().hex(),
            s.muted.ensure(&all, TEXT).hex()
        )
    });
    if let Some(css) = background_css(&theme.background) {
        // A fixed layer keeps gradients and photographs from stretching over a long page.
        _ = write!(
            out,
            "body::before{{content:\"\";position:fixed;inset:0;z-index:-1;{css}}}body{{background:none}}html{{background:var(--bg)}}"
        );
    }
    modes.map(Scheme::on_surface).rule(&mut out, ".f-surface,.v-card,.pop-body", |_| String::new());
    out
}

fn px(n: u16) -> u16 {
    n.min(200)
}

/// Rules for one section or block. `inset` adds comfortable padding when the element has a visible
/// edge but no padding of its own.
fn box_css(out: &mut String, modes: &Modes, selector: &str, style: &BoxStyle, inset: bool) -> Option<Modes> {
    let color = Rgb::parse(&style.color);
    let surface = style.frame == "surface";
    let background = background_css(&style.background);
    let base = if surface { modes.map(Scheme::on_surface) } else { modes.map(Scheme::clone) };
    let inner = base.map(|s| match grounds(&style.background, s.grounds[0]) {
        Some(g) => s.within(g, color),
        None if color.is_some() => s.within(s.grounds.clone(), color),
        None => s.clone(),
    });
    let recolour = color.is_some() || grounds(&style.background, WHITE).is_some();
    if recolour {
        inner.rule(out, selector, |_| String::new());
    }
    let mut own = background.clone().unwrap_or_default();
    if style.margin_bottom != 24 {
        _ = write!(own, "margin-bottom:{}px;", px(style.margin_bottom));
    }
    let edge = background.is_some() || matches!(style.frame.as_str(), "surface" | "outline");
    let (y, x) = match (style.padding_y, style.padding_x) {
        (0, 0) if edge && inset => (22, 24),
        (y, x) => (px(y), px(x)),
    };
    if (y, x) != (0, 0) {
        _ = write!(own, "padding:{y}px min({x}px,5.5vw);");
    }
    if !own.is_empty() {
        _ = write!(out, "{selector}{{{own}}}");
    }
    (recolour || surface).then_some(inner)
}

/// Per-element rules for the whole layout, keyed by the classes `s-<id>` and `b-<id>`.
pub fn layout_css(layout: &Layout) -> String {
    let mut out = String::new();
    let page = Modes::new(&layout.theme);
    for section in &layout.sections {
        let nested = box_css(&mut out, &page, &format!(".s-{}", safe_id(&section.id)), &section.style, true);
        let around = nested.as_ref().unwrap_or(&page);
        for column in &section.columns {
            for block in &column.blocks {
                let selector = format!(".b-{}", safe_id(&block.id));
                // These draw to their own edge.
                let inset = !matches!(block.kind, BlockKind::Image { .. } | BlockKind::OverallStatus { .. });
                box_css(&mut out, around, &selector, &block.style, inset);
                match &block.kind {
                    BlockKind::Header { logo_height, .. } => {
                        _ = write!(
                            out,
                            "{selector} .brand img{{height:{}px}}",
                            (*logo_height).clamp(16, 160)
                        );
                    }
                    BlockKind::Image { width, .. } => {
                        _ = write!(out, "{selector} .pic{{width:{}%}}", (*width).clamp(10, 100));
                    }
                    BlockKind::Separator { spacing, .. } => {
                        // The spacing replaces the ordinary gap between blocks.
                        _ = write!(
                            out,
                            "{selector}{{padding-block:{0}px;margin-bottom:0}}",
                            px(*spacing) / 2
                        );
                    }
                    BlockKind::ResponseChart { height, .. } => {
                        _ = write!(
                            out,
                            "{selector} .plot,{selector} .chart-y{{height:{}px}}",
                            (*height).clamp(80, 600)
                        );
                    }
                    _ => {}
                }
            }
        }
    }
    for span in 1..=12 {
        if layout.sections.iter().flat_map(|s| &s.columns).any(|c| c.span == span) {
            _ = write!(out, ".span-{span}{{grid-column:span {span}}}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token(css: &str, name: &str) -> Rgb {
        let at = css.find(&format!("--{name}:")).unwrap_or_else(|| panic!("{name}"));
        Rgb::parse(css[at..].split(':').nth(1).unwrap().split(';').next().unwrap()).unwrap()
    }

    fn check(s: &Scheme) {
        let mut css = String::new();
        s.tokens(&mut css);
        for ground in s.all() {
            for name in ["text", "muted", "accent-text", "up-text", "degraded-text", "down-text"] {
                let c = token(&css, name).contrast(ground);
                assert!(c >= 4.5, "{name} on {}: {c:.2}", ground.hex());
            }
            assert!(token(&css, "control").contrast(ground) >= 3.0);
        }
        for name in ["accent", "up", "degraded", "down", "maintenance", "idle"] {
            assert!(token(&css, name).contrast(token(&css, &format!("on-{name}"))) >= 4.5, "{name}");
        }
        assert!(token(&css, "accent-hover").contrast(token(&css, "on-accent")) >= 4.5);
        for name in STATUS {
            let tint = token(&css, &format!("{name}-tint"));
            assert!(token(&css, &format!("{name}-text")).contrast(tint) >= 4.5, "{name}");
            assert!(token(&css, "tint-muted").contrast(tint) >= 4.5, "{name}");
            assert!(token(&css, "text").contrast(tint) >= 4.5, "{name}");
        }
    }

    #[test]
    fn default_palettes_and_coloured_boxes_meet_aa() {
        let page = Modes::new(&Theme::default());
        for s in [&page.light, &page.dark] {
            check(s);
            check(&s.on_surface());
            for bg in ["#2f4de0", "#ffd54a", "#0b1020", "#777777", "#ffffff", "#c8372d"] {
                check(&s.within(vec![Rgb::parse(bg).unwrap()], None));
            }
        }
    }

    #[test]
    fn poor_palettes_are_corrected() {
        let p = Palette {
            text: "#dddddd".into(),
            muted: "#eeeeee".into(),
            accent: "#ffee00".into(),
            ..Palette::light()
        };
        check(&Scheme::new(&p, &Palette::light(), &Background::None));
    }

    #[test]
    fn theme_mode_controls_emitted_rules() {
        let css = |mode: &str| theme_css(&Theme { mode: mode.into(), ..Theme::default() });
        assert!(css("auto").contains("prefers-color-scheme:dark"));
        assert!(!css("light").contains("prefers-color-scheme"));
        assert!(css("dark").contains("color-scheme:dark;") && css("dark").contains("--bg:#0f1416"));
    }
}
