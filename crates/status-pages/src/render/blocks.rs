//! Maps each block kind to its HTML.

use std::fmt::Write;

use super::{
    Cx, chart,
    icons::reference,
    incidents,
    monitors::{self, ListOptions, OverallText},
    plugin,
};
use crate::{
    html::{asset_url, esc, link_url, safe_id},
    markdown,
    schema::*,
};

/// Class suffix, identical to the serialised block type.
pub fn name(kind: &BlockKind) -> &'static str {
    match kind {
        BlockKind::Header { .. } => "header",
        BlockKind::OverallStatus { .. } => "overall_status",
        BlockKind::MonitorList { .. } => "monitor_list",
        BlockKind::ServiceGroups { .. } => "service_groups",
        BlockKind::UptimeStats { .. } => "uptime_stats",
        BlockKind::ResponseChart { .. } => "response_chart",
        BlockKind::ActiveIncidents { .. } => "active_incidents",
        BlockKind::IncidentHistory { .. } => "incident_history",
        BlockKind::Maintenance { .. } => "maintenance",
        BlockKind::ProviderAnnouncements { .. } => "provider_announcements",
        BlockKind::Text { .. } => "text",
        BlockKind::Heading { .. } => "heading",
        BlockKind::Image { .. } => "image",
        BlockKind::Button { .. } => "button",
        BlockKind::Separator { .. } => "separator",
        BlockKind::Contact { .. } => "contact",
        BlockKind::SocialLinks { .. } => "social_links",
        BlockKind::SubscribeForm { .. } => "subscribe_form",
        BlockKind::Footer { .. } => "footer",
        BlockKind::Plugin { .. } => "plugin",
    }
}

/// Shown in the editor where a published page would show nothing.
pub fn placeholder(kind: &BlockKind) -> &'static str {
    match kind {
        BlockKind::MonitorList { .. } => "Choose monitors to list here",
        BlockKind::ServiceGroups { .. } => "Add a group and choose its monitors",
        BlockKind::UptimeStats { .. } => "Uptime figures appear here once the page shows a monitor",
        BlockKind::ResponseChart { .. } => "Choose a monitor with response times to draw this chart",
        BlockKind::ActiveIncidents { .. } => "Open incidents appear here. Visitors see nothing until then",
        BlockKind::IncidentHistory { .. } => "Past incidents appear here",
        BlockKind::Maintenance { .. } => "Upcoming maintenance appears here. Visitors see nothing until then",
        BlockKind::ProviderAnnouncements { .. } => {
            "Announcements from the chosen providers appear here. Visitors see nothing until then"
        }
        BlockKind::Text { .. } => "Empty text",
        BlockKind::Heading { .. } => "Empty heading",
        BlockKind::Image { .. } => "Choose an image",
        BlockKind::Button { .. } => "Add a label and an address to show this button",
        BlockKind::Contact { .. } => "Add contact details",
        BlockKind::SocialLinks { .. } => "Add social links",
        BlockKind::SubscribeForm { .. } => "Email subscriptions are switched off for this server",
        BlockKind::Footer { .. } => "Add footer text or links",
        BlockKind::Plugin { .. } => "This plugin has not returned any content yet",
        BlockKind::Header { .. } | BlockKind::OverallStatus { .. } | BlockKind::Separator { .. } => "",
    }
}

/// `None` when the block has nothing to show.
pub fn render(cx: &Cx, block: &Block) -> Option<String> {
    let html = match &block.kind {
        BlockKind::Header { logo, logo_dark, title, links, show_subscribe, .. } => {
            header(cx, block, [logo, logo_dark], title, links, *show_subscribe)
        }
        BlockKind::OverallStatus {
            variant,
            text_up,
            text_degraded,
            text_down,
            text_maintenance,
            show_updated,
        } => {
            let text = OverallText {
                up: text_up,
                degraded: text_degraded,
                down: text_down,
                maintenance: text_maintenance,
            };
            monitors::overall(cx, variant, &text, *show_updated)
        }
        BlockKind::MonitorList { title, monitors, show_bars, days, show_uptime, show_latency, density } => {
            let options = ListOptions {
                bars: *show_bars,
                days: *days,
                uptime: *show_uptime,
                latency: *show_latency,
                compact: density == "compact",
                level: 3,
            };
            monitors::list(cx, title, monitors, &options)?
        }
        BlockKind::ServiceGroups { groups, show_bars, days } => {
            monitors::groups(cx, groups, *show_bars, *days)?
        }
        BlockKind::UptimeStats { title, monitors, periods } => monitors::stats(cx, title, monitors, periods)?,
        BlockKind::ResponseChart { title, monitors, hours, .. } => {
            chart::render(cx, title, monitors, *hours)?
        }
        BlockKind::ActiveIncidents { title, show_empty } => incidents::active(cx, title, *show_empty)?,
        BlockKind::IncidentHistory { title, days, show_empty_days } => {
            incidents::history(cx, title, *days, *show_empty_days)
        }
        BlockKind::Maintenance { title, show_empty, show_completed } => {
            incidents::maintenance(cx, title, *show_empty, *show_completed)?
        }
        BlockKind::ProviderAnnouncements { title, providers, limit } => {
            incidents::announcements(cx, title, providers, *limit)?
        }
        BlockKind::Text { markdown: source } => {
            Some(source.trim()).filter(|s| !s.is_empty())?;
            format!("<div class=\"md\">{}</div>", markdown::render(source, 2, !cx.opts.editor))
        }
        BlockKind::Heading { text, level } => {
            Some(text.trim()).filter(|t| !t.is_empty())?;
            let level = (*level).clamp(1, 4);
            format!("<h{level} class=\"h-{level}\">{}</h{level}>", esc(text))
        }
        BlockKind::Image { url, alt, link, .. } => {
            let img = format!("<img src=\"{}\" alt=\"{}\" loading=\"lazy\">", esc(asset_url(url)?), esc(alt));
            match link_url(link) {
                Some(_) => format!("{}{img}</a>", cx.a(link, "pic")),
                None => format!("<span class=\"pic\">{img}</span>"),
            }
        }
        BlockKind::Button { label, url, variant } => {
            let class = match variant.as_str() {
                "outline" => "btn outline",
                "link" => "btn link",
                _ => "btn",
            };
            let missing = label.trim().is_empty() || link_url(url).is_none();
            // A draft keeps its button visible while the address is still being typed.
            if missing && (!cx.opts.editor || label.trim().is_empty()) {
                return None;
            }
            format!("{}{}</a>", cx.a(url, class), esc(label))
        }
        BlockKind::Separator { variant, .. } => match variant.as_str() {
            "space" => "<div></div>".into(),
            "dashed" => "<hr class=\"dashed\">".into(),
            _ => "<hr>".into(),
        },
        BlockKind::Contact { title, email, phone, url, note } => {
            contact(cx, title, [email, phone, url], note)?
        }
        BlockKind::SocialLinks { links } => social(cx, links)?,
        BlockKind::SubscribeForm { title, description, button } => {
            subscribe_block(cx, block, title, description, button)?
        }
        BlockKind::Footer { text, links } => footer(cx, text, links)?,
        BlockKind::Plugin { .. } => plugin::render(cx, cx.data.plugin_blocks.get(&block.id)?)?,
    };
    Some(html)
}

fn nav(cx: &Cx, links: &[Link], label: &str) -> String {
    let links: Vec<_> = links
        .iter()
        .filter(|l| !l.label.trim().is_empty() && (cx.opts.editor || link_url(&l.url).is_some()))
        .collect();
    if links.is_empty() {
        return String::new();
    }
    let mut out = format!("<nav class=\"nav flow\" aria-label=\"{}\">", esc(label));
    for link in links {
        _ = write!(out, "{}{}</a>", cx.a(&link.url, ""), esc(&link.label));
    }
    out.push_str("</nav>");
    out
}

fn header(
    cx: &Cx,
    block: &Block,
    logos: [&String; 2],
    title: &str,
    links: &[Link],
    show_subscribe: bool,
) -> String {
    let mut out = String::from("<header class=\"head\"><div class=\"brand\">");
    let light = asset_url(logos[0]);
    let dark = asset_url(logos[1]);
    let mode = cx.layout.theme.mode.as_str();
    // Beside a visible title the logo is decorative; alone it names the page.
    let alt = if title.trim().is_empty() { esc(super::page_title(cx)) } else { String::new() };
    let img = |src: &str| format!("<img src=\"{}\" alt=\"{alt}\">", esc(src));
    match (light, dark) {
        (Some(l), Some(d)) if mode != "light" && mode != "dark" => {
            _ = write!(
                out,
                "<picture><source srcset=\"{}\" media=\"(prefers-color-scheme:dark)\">{}</picture>",
                esc(d),
                img(l)
            );
        }
        (_, Some(d)) if mode == "dark" || light.is_none() => out.push_str(&img(d)),
        (Some(l), _) => out.push_str(&img(l)),
        _ => {}
    }
    let name =
        if title.trim().is_empty() && light.or(dark).is_none() { super::page_title(cx) } else { title };
    if !name.trim().is_empty() {
        _ = write!(out, "<h1>{}</h1>", esc(name));
    }
    out.push_str("</div>");
    out.push_str(&nav(cx, links, cx.l.navigation));
    if show_subscribe {
        let form = super::layout_blocks(cx.layout)
            .find(|b| matches!(b.kind, BlockKind::SubscribeForm { .. }))
            .filter(|_| cx.opts.subscriptions_enabled);
        match form {
            Some(form) => {
                let target = format!("#b-{}", safe_id(&form.id));
                _ = write!(out, "{}{}</a>", cx.a(&target, "btn outline small"), cx.l.subscribe);
            }
            None if cx.opts.subscriptions_enabled => {
                _ = write!(
                    out,
                    "<details class=\"pop\"><summary class=\"btn outline small\">{}</summary><div class=\"pop-body\"><p class=\"sub-note\">{}</p>{}</div></details>",
                    cx.l.subscribe,
                    cx.l.subscribe_note,
                    form_html(cx, &block.id, "")
                );
            }
            None => {
                _ = write!(
                    out,
                    "{}{}{}</a>",
                    feed_open(cx, "btn outline small"),
                    reference("feed", "icon"),
                    cx.l.feed
                )
            }
        }
    }
    out.push_str("</header>");
    out
}

fn feed_open(cx: &Cx, class: &str) -> String {
    if cx.opts.editor {
        format!("<a class=\"{class}\">")
    } else {
        format!("<a class=\"{class}\" href=\"{}\">", cx.own("/feed.atom"))
    }
}

fn form_html(cx: &Cx, id: &str, button: &str) -> String {
    let id = safe_id(id);
    let button = if button.trim().is_empty() { cx.l.subscribe } else { button };
    let (action, kind) = if cx.opts.editor {
        (String::new(), "button")
    } else {
        (format!(" method=\"post\" action=\"{}\"", cx.own("/subscribe")), "submit")
    };
    format!(
        "<form class=\"form\"{action}><div class=\"field\"><label for=\"e-{id}\">{}</label><input id=\"e-{id}\" name=\"email\" type=\"email\" autocomplete=\"email\" maxlength=\"254\" required></div><button class=\"btn\" type=\"{kind}\">{}</button></form>",
        cx.l.email_address,
        esc(button)
    )
}

fn subscribe_block(cx: &Cx, block: &Block, title: &str, description: &str, button: &str) -> Option<String> {
    if !cx.opts.subscriptions_enabled {
        return None;
    }
    let mut out = cx.title(title);
    if !description.trim().is_empty() {
        _ = write!(out, "<p class=\"sub-note\">{}</p>", esc(description));
    }
    _ = write!(
        out,
        "{}{}{}{}</a>",
        form_html(cx, &block.id, button),
        feed_open(cx, "feed"),
        reference("feed", "icon"),
        cx.l.feed
    );
    Some(out)
}

fn contact(cx: &Cx, title: &str, [email, phone, url]: [&String; 3], note: &str) -> Option<String> {
    let mut items = String::new();
    let mut item = |label: &str, href: &str, text: &str| {
        if link_url(href).is_some() {
            _ = write!(items, "<div><dt>{label}</dt><dd>{}{}</a></dd></div>", cx.a(href, ""), esc(text));
        }
    };
    if !email.trim().is_empty() {
        item(cx.l.email, &format!("mailto:{}", email.trim()), email);
    }
    if !phone.trim().is_empty() {
        let dial: String = phone.chars().filter(|c| c.is_ascii_digit() || *c == '+').collect();
        item(cx.l.phone, &format!("tel:{dial}"), phone);
    }
    if !url.trim().is_empty() {
        let text = url.trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/');
        item(cx.l.website, url, text);
    }
    if items.is_empty() && note.trim().is_empty() {
        return None;
    }
    let mut out = cx.title(title);
    if !items.is_empty() {
        _ = write!(out, "<dl class=\"contact flow\">{items}</dl>");
    }
    if !note.trim().is_empty() {
        _ = write!(out, "<p class=\"note\">{}</p>", esc(note));
    }
    Some(out)
}

fn social(cx: &Cx, links: &[SocialLink]) -> Option<String> {
    let mut items = String::new();
    for link in links {
        if link_url(&link.url).is_none() && !cx.opts.editor {
            continue;
        }
        let (icon, label) = match link.network.as_str() {
            "github" => ("github", "GitHub"),
            "x" => ("x", "X"),
            "mastodon" => ("mastodon", "Mastodon"),
            "bluesky" => ("bluesky", "Bluesky"),
            "linkedin" => ("linkedin", "LinkedIn"),
            "discord" => ("discord", "Discord"),
            "telegram" => ("telegram", "Telegram"),
            "youtube" => ("youtube", "YouTube"),
            _ => ("website", cx.l.website),
        };
        // `me` lets Mastodon and similar services verify the link.
        let open = cx.a(&link.url, "").replace("rel=\"noopener\"", "rel=\"me noopener\"");
        _ = write!(items, "<li>{open}{}<span class=\"vh\">{label}</span></a></li>", reference(icon, "icon"));
    }
    (!items.is_empty())
        .then(|| format!("<ul class=\"social flow\" aria-label=\"{}\">{items}</ul>", esc(cx.l.social)))
}

fn footer(cx: &Cx, text: &str, links: &[Link]) -> Option<String> {
    let nav = nav(cx, links, cx.l.footer);
    if text.trim().is_empty() && nav.is_empty() {
        return None;
    }
    let text = if text.trim().is_empty() {
        String::new()
    } else {
        format!("<div class=\"md\">{}</div>", markdown::render(text, 3, !cx.opts.editor))
    };
    Some(format!("<footer class=\"foot flow\">{text}{nav}</footer>"))
}
