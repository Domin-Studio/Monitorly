//! Server-side renderer. One self-contained document: inline CSS, no external requests and no script
//! needed to read it. The visual editor shows the same output with `editor` switched on.

mod blocks;
mod chart;
mod icons;
mod incidents;
mod monitors;
mod plugin;
mod style;

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

use monitorly_core::{
    Millis,
    model::{MaintenanceStatus, MonitorStatus},
};

use crate::{
    css::sanitise_css,
    data::*,
    fmt::Formatter,
    html::{asset_url, esc, link_url, safe_id},
    i18n::{Labels, labels},
    schema::*,
    validate::{blocks as layout_blocks, referenced_monitors},
};
use icons::reference;

const PROJECT_URL: &str = "https://github.com/Domin-Studio/Monitorly";
const SCRIPT: &str = include_str!("page.js");

pub struct RenderOptions<'a> {
    /// `/status/acme`, or empty on a custom domain.
    pub base_path: &'a str,
    /// Adds `data-section`, `data-column` and `data-block`, shows placeholders for blocks that would
    /// be empty and disables links, forms and scripts.
    pub editor: bool,
    /// CSP nonce for the inline style and script elements.
    pub nonce: &'a str,
    /// One-off message such as "Check your inbox to confirm".
    pub notice: Option<&'a str>,
    pub subscriptions_enabled: bool,
    pub canonical_url: Option<&'a str>,
    pub indexable: bool,
}

/// Everything a block needs while rendering.
struct Cx<'a> {
    layout: &'a Layout,
    data: &'a PageData,
    opts: &'a RenderOptions<'a>,
    l: Labels,
    f: Formatter,
    /// Public label by monitor ID; the page's own label wins over the monitor's name.
    names: BTreeMap<&'a str, &'a str>,
    referenced: BTreeSet<String>,
    overall: MonitorStatus,
}

impl<'a> Cx<'a> {
    fn new(layout: &'a Layout, data: &'a PageData, opts: &'a RenderOptions<'a>) -> Self {
        let mut names: BTreeMap<&str, &str> =
            data.monitors.iter().map(|(id, m)| (id.as_str(), m.name.as_str())).collect();
        let refs = layout_blocks(layout).flat_map(|b| -> Box<dyn Iterator<Item = &MonitorRef>> {
            match &b.kind {
                BlockKind::MonitorList { monitors, .. } => Box::new(monitors.iter()),
                BlockKind::ServiceGroups { groups, .. } => Box::new(groups.iter().flat_map(|g| &g.monitors)),
                _ => Box::new(std::iter::empty()),
            }
        });
        for r in refs.filter(|r| !r.label.trim().is_empty()) {
            names.insert(&r.id, &r.label);
        }
        Self {
            layout,
            data,
            opts,
            l: labels(&layout.settings.language),
            f: Formatter::new(&layout.settings.language, &layout.settings.timezone),
            names,
            referenced: referenced_monitors(layout),
            overall: overall_status(layout, data),
        }
    }

    fn now(&self) -> Millis {
        self.data.generated_at
    }

    fn time(&self, ms: Millis) -> String {
        self.stamp(ms, &self.f.moment(ms, self.now()))
    }

    fn stamp(&self, ms: Millis, text: &str) -> String {
        format!("<time datetime=\"{}\">{}</time>", self.f.iso(ms), esc(text))
    }

    /// Opening tag of a link, or an inert anchor in the editor or for an unusable address.
    fn a(&self, url: &str, class: &str) -> String {
        let class = if class.is_empty() { String::new() } else { format!(" class=\"{class}\"") };
        match link_url(url) {
            Some(url) if !self.opts.editor => format!("<a{class} href=\"{}\" rel=\"noopener\">", esc(url)),
            _ => format!("<a{class}>"),
        }
    }

    /// Path on this page's own site, e.g. `/feed.atom`.
    fn own(&self, path: &str) -> String {
        let base = self.opts.base_path.trim_end_matches('/');
        esc(&format!("{}{path}", link_url(base).unwrap_or_default()))
    }

    fn status_label(&self, s: MonitorStatus) -> &'static str {
        match s {
            MonitorStatus::Up => self.l.up,
            MonitorStatus::Degraded => self.l.degraded,
            MonitorStatus::Down => self.l.down,
            MonitorStatus::Maintenance => self.l.maintenance,
            MonitorStatus::Pending => self.l.pending,
            MonitorStatus::Paused => self.l.paused,
        }
    }

    fn status(&self, s: MonitorStatus) -> String {
        format!(
            "<span class=\"st {}\">{}{}</span>",
            tone(s),
            reference(s.as_str(), "icon"),
            self.status_label(s)
        )
    }

    /// Names of affected monitors, skipping IDs this page has no public name for.
    fn affected(&self, monitors: &[String]) -> Option<String> {
        let names: Vec<_> = monitors
            .iter()
            .filter_map(|m| self.names.get(m.as_str()).copied().or((!m.starts_with("mon_")).then_some(m)))
            .filter(|n| !n.trim().is_empty())
            .collect();
        let shown = names.iter().take(6).copied().collect::<Vec<_>>().join(", ");
        let more = names.len().saturating_sub(6);
        match (names.is_empty(), more) {
            (true, _) => None,
            (_, 0) => Some(shown),
            _ => Some(format!("{shown} +{more}")),
        }
    }

    /// Optional visible heading for a block.
    fn title(&self, title: &str) -> String {
        if title.trim().is_empty() {
            String::new()
        } else {
            format!("<h2 class=\"title\">{}</h2>", esc(title))
        }
    }
}

fn tone(s: MonitorStatus) -> &'static str {
    match s {
        MonitorStatus::Up => "t-up",
        MonitorStatus::Degraded => "t-degraded",
        MonitorStatus::Down => "t-down",
        MonitorStatus::Maintenance => "t-maintenance",
        MonitorStatus::Pending | MonitorStatus::Paused => "t-none",
    }
}

/// The most serious status in a set. Paused and pending monitors count only when nothing else does.
fn worst(statuses: impl Iterator<Item = MonitorStatus>) -> Option<MonitorStatus> {
    statuses.max_by_key(|s| match s {
        MonitorStatus::Paused => 0,
        MonitorStatus::Pending => 1,
        MonitorStatus::Up => 2,
        MonitorStatus::Maintenance => 3,
        MonitorStatus::Degraded => 4,
        MonitorStatus::Down => 5,
    })
}

/// Status of the whole page: the worst referenced monitor, raised to degraded while an incident is
/// open and to maintenance while a window is in progress.
pub fn overall_status(layout: &Layout, data: &PageData) -> MonitorStatus {
    let ids = referenced_monitors(layout);
    let monitors = data.monitors.values().filter(|m| ids.is_empty() || ids.contains(&m.id));
    let incident = data.incidents.iter().any(is_active).then_some(MonitorStatus::Degraded);
    let window = data.maintenance.iter().any(in_progress).then_some(MonitorStatus::Maintenance);
    worst(monitors.map(|m| m.status).chain(incident).chain(window)).unwrap_or(MonitorStatus::Up)
}

fn is_active(i: &PublicIncident) -> bool {
    i.resolved_at.is_none() && i.status != "resolved"
}

fn in_progress(m: &PublicMaintenance) -> bool {
    m.status == MaintenanceStatus::InProgress.as_str()
}

fn is_header(section: &Section) -> bool {
    section.columns.iter().flat_map(|c| &c.blocks).any(|b| matches!(b.kind, BlockKind::Header { .. }))
}

fn is_footer(section: &Section) -> bool {
    section.columns.iter().flat_map(|c| &c.blocks).any(|b| matches!(b.kind, BlockKind::Footer { .. }))
}

/// Renders the page. Safe for layouts that did not pass validation, such as drafts in the editor.
pub fn render(layout: &Layout, data: &PageData, opts: &RenderOptions) -> String {
    let cx = Cx::new(layout, data, opts);
    let mut body = String::with_capacity(64 * 1024);

    let mut has_h1 = false;
    for block in layout_blocks(layout) {
        has_h1 |= match &block.kind {
            BlockKind::Header { title, logo, .. } => !title.trim().is_empty() || asset_url(logo).is_none(),
            BlockKind::Heading { level: 0 | 1, .. } => true,
            _ => false,
        };
    }
    let heading =
        if has_h1 { String::new() } else { format!("<h1 class=\"vh\">{}</h1>", esc(page_title(&cx))) };

    // The header and footer sit outside <main> so assistive technology can skip them.
    let sections = &layout.sections;
    let lead = usize::from(sections.first().is_some_and(is_header));
    let tail = sections.len() - usize::from(sections.len() > lead && sections.last().is_some_and(is_footer));
    for section in &sections[..lead] {
        push_section(&cx, &mut body, section);
    }
    if let Some(notice) = opts.notice {
        _ = write!(body, "<p class=\"notice\" role=\"status\">{}</p>", esc(notice));
    }
    _ = write!(body, "<main id=\"content\">{heading}");
    for section in &sections[lead..tail] {
        push_section(&cx, &mut body, section);
    }
    body.push_str("</main>");
    for section in &sections[tail..] {
        push_section(&cx, &mut body, section);
    }
    if !layout.settings.hide_powered_by {
        _ = write!(
            body,
            "<p class=\"powered\">{} {}Monitorly</a></p>",
            cx.l.powered_by,
            cx.a(PROJECT_URL, "")
        );
    }

    let mut css = style::layout_css(layout);
    if opts.editor {
        css.push_str(&style::EDITOR_CSS);
    }
    let flush = sections.first().is_some_and(|s| s.style.width == "full");
    let class = format!(
        "page surface-{}{}{}",
        match layout.theme.surface_style.as_str() {
            s @ ("flat" | "raised") => s,
            _ => "outlined",
        },
        if flush { " flush-top" } else { "" },
        if opts.editor { " editor" } else { "" },
    );
    let page = format!(
        "<div class=\"{class}\" data-local=\"{}\"><a class=\"skip\" href=\"#content\">{}</a>{body}</div>",
        esc(cx.l.your_time),
        cx.l.skip
    );
    document(&Document {
        title: page_title(&cx),
        settings: &layout.settings,
        theme: &layout.theme,
        nonce: opts.nonce,
        head: &head(&cx),
        css: &css,
        custom_css: &sanitise_css(&layout.settings.custom_css).css,
        body: &page,
        script: !opts.editor,
    })
}

fn page_title<'a>(cx: &Cx<'a>) -> &'a str {
    let header = || {
        layout_blocks(cx.layout).find_map(|b| match &b.kind {
            BlockKind::Header { title, .. } if !title.trim().is_empty() => Some(title.as_str()),
            _ => None,
        })
    };
    Some(cx.layout.settings.title.as_str())
        .filter(|t| !t.trim().is_empty())
        .or_else(header)
        .unwrap_or("Status")
}

fn push_section(cx: &Cx, out: &mut String, section: &Section) {
    let id = safe_id(&section.id);
    let columns = &section.columns;
    let width = match section.style.width.as_str() {
        "wide" => " w-wide",
        "full" => " w-full",
        _ => "",
    };
    _ = write!(out, "<div class=\"section s-{id}{width}{}\"", box_classes(&section.style));
    if cx.opts.editor {
        _ = write!(out, " data-section=\"{id}\"");
    }
    _ = write!(out, "><div class=\"cols{}\">", if columns.len() > 2 { " many-cols" } else { "" });
    let mut content = false;
    let start = out.len();
    for column in columns {
        _ = write!(out, "<div class=\"col span-{}\"", column.span.clamp(1, 12));
        if cx.opts.editor {
            _ = write!(out, " data-column=\"{}\" data-empty=\"Empty column\"", safe_id(&column.id));
        }
        out.push('>');
        for block in &column.blocks {
            content |= push_block(cx, out, block);
        }
        out.push_str("</div>");
    }
    if !content && !cx.opts.editor {
        // A section whose blocks all had nothing to show would leave an unexplained gap or box.
        let open = out[..start].rfind("<div class=\"section").unwrap_or(start);
        out.truncate(open);
        return;
    }
    out.push_str("</div></div>");
}

fn box_classes(style: &BoxStyle) -> String {
    let mut out = String::new();
    match style.frame.as_str() {
        "surface" => out.push_str(" framed f-surface"),
        "outline" => out.push_str(" framed f-outline"),
        // Coloured boxes share the theme's corners; edge-to-edge sections stay square.
        _ if style.background != Background::None && style.width != "full" => out.push_str(" framed"),
        _ => {}
    }
    match style.align.as_str() {
        "center" => out.push_str(" a-center"),
        "right" => out.push_str(" a-right"),
        _ => {}
    }
    for device in ["desktop", "tablet", "mobile"] {
        if style.hide_on.iter().any(|d| d == device) {
            _ = write!(out, " hide-{device}");
        }
    }
    out
}

/// Returns whether anything was written.
fn push_block(cx: &Cx, out: &mut String, block: &Block) -> bool {
    let kind = blocks::name(&block.kind);
    let html = match blocks::render(cx, block) {
        Some(html) => html,
        None if cx.opts.editor => {
            format!("<p class=\"placeholder\">{}</p>", blocks::placeholder(&block.kind))
        }
        None => return false,
    };
    let id = safe_id(&block.id);
    _ = write!(out, "<div id=\"b-{id}\" class=\"block block-{kind} b-{id}{}\"", box_classes(&block.style));
    if cx.opts.editor {
        _ = write!(out, " data-block=\"{id}\"");
    }
    _ = write!(out, ">{html}</div>");
    true
}

fn head(cx: &Cx) -> String {
    let s = &cx.layout.settings;
    let mut out = String::new();
    let mut meta = |attr: &str, name: &str, content: &str| {
        if !content.trim().is_empty() {
            _ = write!(out, "<meta {attr}=\"{name}\" content=\"{}\">", esc(content));
        }
    };
    meta("name", "description", &s.description);
    meta("property", "og:title", page_title(cx));
    meta("property", "og:description", &s.description);
    meta("property", "og:type", "website");
    if !cx.opts.indexable || cx.opts.editor {
        meta("name", "robots", "noindex, nofollow");
    }
    let canonical = cx.opts.canonical_url.filter(|u| link_url(u).is_some_and(|u| u.starts_with("http")));
    if let Some(url) = canonical {
        meta("property", "og:url", url);
        // Previews need an absolute image address.
        if let Some(image) = asset_url(&s.social_image)
            && let Ok(image) = url::Url::parse(url).and_then(|u| u.join(image))
        {
            meta("property", "og:image", image.as_str());
            meta("name", "twitter:card", "summary_large_image");
        }
    }
    if let Some(url) = canonical {
        _ = write!(out, "<link rel=\"canonical\" href=\"{}\">", esc(url));
    }
    if !cx.opts.editor {
        _ = write!(
            out,
            "<link rel=\"alternate\" type=\"application/atom+xml\" title=\"{}\" href=\"{}\">",
            esc(page_title(cx)),
            cx.own("/feed.atom")
        );
    }
    out.push_str(&favicon(&cx.layout.theme, &s.favicon, Some(cx.overall)));
    out
}

/// The uploaded favicon, or a dot in the colour of the current status.
fn favicon(theme: &Theme, url: &str, status: Option<MonitorStatus>) -> String {
    if let Some(url) = asset_url(url) {
        return format!("<link rel=\"icon\" href=\"{}\">", esc(url));
    }
    let index = status.and_then(|s| match s {
        MonitorStatus::Up => Some(0),
        MonitorStatus::Degraded => Some(1),
        MonitorStatus::Down => Some(2),
        MonitorStatus::Maintenance => Some(3),
        MonitorStatus::Pending | MonitorStatus::Paused => None,
    });
    let color = style::status_hex(theme, index).replace('#', "%23");
    format!(
        "<link rel=\"icon\" href=\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'%3E%3Ccircle cx='8' cy='8' r='7' fill='{color}'/%3E%3C/svg%3E\">"
    )
}

struct Document<'a> {
    title: &'a str,
    settings: &'a PageSettings,
    theme: &'a Theme,
    nonce: &'a str,
    head: &'a str,
    css: &'a str,
    custom_css: &'a str,
    body: &'a str,
    script: bool,
}

fn document(d: &Document) -> String {
    let nonce = esc(d.nonce);
    let lang = &d.settings.language;
    let lang_ok = !lang.is_empty() && lang.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let mut out = String::with_capacity(d.body.len() + 32 * 1024);
    _ = write!(
        out,
        "<!doctype html><html lang=\"{}\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>{}</title>",
        if lang_ok { lang } else { "en" },
        esc(d.title),
    );
    let (light, dark) = style::theme_colors(d.theme);
    match (light, dark) {
        (Some(l), Some(k)) => {
            _ = write!(
                out,
                "<meta name=\"theme-color\" content=\"{l}\" media=\"(prefers-color-scheme:light)\"><meta name=\"theme-color\" content=\"{k}\" media=\"(prefers-color-scheme:dark)\">"
            );
        }
        (Some(c), None) | (None, Some(c)) => _ = write!(out, "<meta name=\"theme-color\" content=\"{c}\">"),
        (None, None) => {}
    }
    _ = write!(
        out,
        "{}<style nonce=\"{nonce}\">{}{}{}</style>",
        d.head,
        style::theme_css(d.theme),
        *style::PAGE_CSS,
        d.css
    );
    if !d.custom_css.is_empty() {
        _ = write!(out, "<style nonce=\"{nonce}\">{}</style>", d.custom_css);
    }
    _ = write!(out, "</head><body>{}{}", d.body, icons::sprite(d.body));
    if d.script {
        _ = write!(out, "<script nonce=\"{nonce}\">{SCRIPT}</script>");
    }
    out.push_str("</body></html>");
    out
}

/// Settings for pages shown before or beside the layout.
pub struct MessageOptions<'a> {
    pub nonce: &'a str,
    /// BCP 47 language of the page.
    pub language: &'a str,
    /// Button below the text: label and address.
    pub action: Option<(&'a str, &'a str)>,
}

/// Password prompt that posts `password` to `{base_path}/unlock`.
pub fn render_password_page(
    title: &str,
    theme: &Theme,
    base_path: &str,
    error: Option<&str>,
    nonce: &str,
) -> String {
    render_password_page_in(title, theme, base_path, error, nonce, "en")
}

/// [`render_password_page`] in the page's language.
pub fn render_password_page_in(
    title: &str,
    theme: &Theme,
    base_path: &str,
    error: Option<&str>,
    nonce: &str,
    language: &str,
) -> String {
    let l = labels(language);
    let base = link_url(base_path.trim_end_matches('/')).unwrap_or_default();
    let (describe, message) = match error {
        Some(e) => (
            " aria-invalid=\"true\" aria-describedby=\"error\"",
            format!(
                "<p class=\"err\" id=\"error\" role=\"alert\">{}{}</p>",
                reference("down", "icon"),
                esc(e)
            ),
        ),
        None => ("", String::new()),
    };
    let body = format!(
        "<h1>{}</h1><form method=\"post\" action=\"{}/unlock\"><div class=\"field\"><label for=\"password\">{}</label><input id=\"password\" name=\"password\" type=\"password\" autocomplete=\"current-password\" required autofocus{describe}></div>{message}<button class=\"btn\">{}</button></form>",
        l.protected,
        esc(base),
        l.password,
        l.view_page
    );
    solo(title, theme, language, nonce, &body)
}

/// A page with one message: subscription confirmed, unsubscribed, not found.
pub fn render_message_page(
    title: &str,
    theme: &Theme,
    heading: &str,
    body: &str,
    opts: &MessageOptions,
) -> String {
    let mut html = format!("<h1>{}</h1><p class=\"body\">{}</p>", esc(heading), esc(body));
    if let Some((label, url)) = opts.action
        && let Some(url) = link_url(url)
    {
        _ = write!(html, "<a class=\"btn outline\" href=\"{}\">{}</a>", esc(url), esc(label));
    }
    solo(title, theme, opts.language, opts.nonce, &html)
}

fn solo(title: &str, theme: &Theme, language: &str, nonce: &str, body: &str) -> String {
    document(&Document {
        title,
        settings: &PageSettings { language: language.to_owned(), ..PageSettings::default() },
        theme,
        nonce,
        head: &format!("<meta name=\"robots\" content=\"noindex\">{}", favicon(theme, "", None)),
        css: "",
        custom_css: "",
        body: &format!("<div class=\"solo\"><main><p class=\"site\">{}</p>{body}</main></div>", esc(title)),
        script: false,
    })
}
