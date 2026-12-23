//! Every string in the layout and data is replaced with attack payloads. The output is then read by a
//! strict tokenizer that accepts only known tags and attributes, so any breakout fails the test.

mod common;

use common::{full_data, full_layout, options};
use monitorly_status_pages::{
    MessageOptions, RenderOptions, atom_feed, badge_svg,
    data::PageData,
    render, render_message_page, render_password_page,
    schema::{Layout, Theme},
};
use serde_json::Value;

const PAYLOADS: [&str; 6] = [
    r#""'><img src=x onerror=alert(1)></style></title><script>alert(1)</script>"#,
    "javascript:alert(1)",
    "red;}</style><style>body{display:none}alert(1)",
    "/assets/x\");}body{background:url(https://evil.example/alert(1)",
    "[x](javascript:alert(1)) ![y](https://evil.example/alert(1).png) <svg/onload=alert(1)>",
    "x\" onmouseover=\"alert(1)",
];

const TAGS: &[&str] = &[
    "!doctype",
    "html",
    "head",
    "meta",
    "title",
    "link",
    "style",
    "body",
    "div",
    "a",
    "p",
    "main",
    "header",
    "footer",
    "nav",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "span",
    "svg",
    "use",
    "symbol",
    "circle",
    "path",
    "rect",
    "line",
    "picture",
    "source",
    "img",
    "ul",
    "ol",
    "li",
    "i",
    "details",
    "summary",
    "table",
    "thead",
    "tbody",
    "tr",
    "th",
    "td",
    "dl",
    "dt",
    "dd",
    "time",
    "article",
    "b",
    "strong",
    "em",
    "code",
    "pre",
    "blockquote",
    "hr",
    "br",
    "form",
    "label",
    "input",
    "button",
    "script",
    "s",
];
const ATTRIBUTES: &[&str] = &[
    "html",
    "lang",
    "charset",
    "name",
    "content",
    "property",
    "rel",
    "href",
    "type",
    "title",
    "media",
    "nonce",
    "class",
    "id",
    "role",
    "aria-label",
    "aria-hidden",
    "aria-invalid",
    "aria-describedby",
    "data-local",
    "data-section",
    "data-column",
    "data-block",
    "data-empty",
    "datetime",
    "src",
    "srcset",
    "alt",
    "loading",
    "width",
    "height",
    "viewBox",
    "d",
    "cx",
    "cy",
    "r",
    "rx",
    "fill",
    "stroke",
    "stroke-width",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-dasharray",
    "x1",
    "x2",
    "y1",
    "y2",
    "preserveAspectRatio",
    "scope",
    "tabindex",
    "open",
    "method",
    "action",
    "for",
    "autocomplete",
    "maxlength",
    "required",
    "autofocus",
    "start",
];

/// Fails on unknown markup, unquoted values and executable addresses.
#[track_caller]
fn check(html: &str, context: &str) {
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        let closing = rest.starts_with('/');
        rest = rest.strip_prefix('/').unwrap_or(rest);
        let end = rest.find(|c: char| c.is_whitespace() || matches!(c, '>' | '/')).unwrap();
        let tag = &rest[..end];
        assert!(TAGS.contains(&tag), "{context}: unexpected <{tag}>");
        rest = &rest[end..];
        loop {
            rest = rest.trim_start_matches([' ', '/']);
            if let Some(after) = rest.strip_prefix('>') {
                rest = after;
                break;
            }
            let end = rest.find(['=', ' ', '>', '/']).unwrap();
            let name = &rest[..end];
            assert!(ATTRIBUTES.contains(&name), "{context}: unexpected attribute {name:?} on <{tag}>");
            rest = &rest[end..];
            let Some(after) = rest.strip_prefix('=') else { continue };
            let value = after.strip_prefix('"').unwrap_or_else(|| panic!("{context}: unquoted {name}"));
            let end = value.find('"').unwrap();
            let (value, after) = (&value[..end], &value[end + 1..]);
            if matches!(name, "href" | "src" | "action" | "srcset") {
                let scheme = value.split([':', '/']).next().unwrap().to_ascii_lowercase();
                let icon = tag == "link" && value.starts_with("data:image/svg+xml,");
                assert!(
                    icon || !matches!(scheme.as_str(), "javascript" | "data" | "vbscript"),
                    "{context}: {value}"
                );
                if matches!(name, "src" | "srcset") {
                    assert!(value.starts_with("/assets/"), "{context}: external resource {value}");
                }
            }
            rest = after;
        }
        if !closing && matches!(tag, "style" | "script") {
            let end = rest.find(&format!("</{tag}")).unwrap();
            let body = &rest[..end];
            assert!(
                !body.contains("alert(") && !body.contains("evil.example"),
                "{context}: text reached <{tag}>"
            );
            assert!(tag != "style" || body.matches('{').count() == body.matches('}').count(), "{context}");
            rest = &rest[end..];
        }
    }
}

/// Paths of all strings except the tags that select a variant.
fn strings(value: &Value, path: String, out: &mut Vec<String>) {
    match value {
        // Monitor status is an enum, so other values never reach the renderer.
        Value::String(_) if path.starts_with("/monitors") && path.ends_with("/status") => {}
        Value::String(_) if !path.ends_with("/type") && !path.ends_with("/kind") => out.push(path),
        // Announcement kinds are free text rather than a variant tag.
        Value::String(_) if path.starts_with("/announcements") => out.push(path),
        Value::Array(items) => {
            items.iter().enumerate().for_each(|(i, v)| strings(v, format!("{path}/{i}"), out));
        }
        Value::Object(map) => map.iter().for_each(|(k, v)| strings(v, format!("{path}/{k}"), out)),
        _ => {}
    }
}

fn each_string(document: &Value, mut test: impl FnMut(&str, Value)) {
    let mut paths = Vec::new();
    strings(document, String::new(), &mut paths);
    assert!(paths.len() > 50, "the fixture should cover every field");
    for payload in PAYLOADS {
        let mut all = document.clone();
        for path in &paths {
            let mut one = document.clone();
            *one.pointer_mut(path).unwrap() = payload.into();
            // Tones and directions are closed sets, so a payload there discards the node instead.
            if !path.ends_with("/tone") && !path.ends_with("/direction") && !path.ends_with("/date") {
                *all.pointer_mut(path).unwrap() = payload.into();
            }
            test(path, one);
        }
        test("all fields", all);
    }
}

#[test]
fn fixture_renders_every_block_and_passes_the_checker() {
    let html = render(&common::layout(), &common::data(), &options(false));
    check(&html, "fixture");
    for block in
        full_layout()["sections"].as_array().unwrap().iter().flat_map(|s| s["columns"].as_array().unwrap())
    {
        for b in block["blocks"].as_array().unwrap() {
            let class = format!("block-{} b-{}", b["type"].as_str().unwrap(), b["id"].as_str().unwrap());
            assert!(html.contains(&class), "{class}");
        }
    }
}

#[test]
#[should_panic(expected = "unexpected attribute")]
fn checker_notices_injection() {
    check("<p title=\"x\" onclick=\"y\">", "self-test");
}

#[test]
fn layout_strings_cannot_inject() {
    let data = common::data();
    each_string(&full_layout(), |path, doc| {
        // Deserialised directly: drafts reach the renderer before validation.
        let layout: Layout = serde_json::from_value(doc).unwrap();
        for editor in [false, true] {
            check(&render(&layout, &data, &options(editor)), path);
        }
        roxml(&atom_feed(&layout, &data, "https://status.example.com"), path);
    });
}

#[test]
fn data_strings_cannot_inject() {
    let layout = common::layout();
    each_string(&full_data(), |path, doc| {
        let data: PageData = serde_json::from_value(doc).unwrap();
        for editor in [false, true] {
            check(&render(&layout, &data, &options(editor)), path);
        }
        roxml(&atom_feed(&layout, &data, "https://status.example.com"), path);
    });
}

/// The feed holds text only, so any extra element would be an injection.
#[track_caller]
fn roxml(xml: &str, context: &str) {
    for tag in xml.split('<').skip(2) {
        let name = tag.trim_start_matches('/').split([' ', '>', '/']).next().unwrap();
        let known =
            ["feed", "title", "id", "link", "updated", "author", "name", "entry", "published", "content"];
        assert!(known.contains(&name), "{context}: <{name}> in feed");
    }
}

#[test]
fn options_and_standalone_pages_cannot_inject() {
    let (layout, data) = (common::layout(), common::data());
    for p in PAYLOADS {
        let opts = RenderOptions {
            base_path: p,
            nonce: p,
            notice: Some(p),
            canonical_url: Some(p),
            ..options(false)
        };
        check(&render(&layout, &data, &opts), "options");
        check(&render_password_page(p, &Theme::default(), p, Some(p), p), "password");
        let message = MessageOptions { nonce: p, language: p, action: Some((p, p)) };
        check(&render_message_page(p, &Theme::default(), p, p, &message), "message");
        let badge = badge_svg(p, monitorly_core::model::MonitorStatus::Down);
        assert!(!badge.contains("<img") && !badge.contains("<script") && !badge.contains("\" onmouse"));
    }
}
