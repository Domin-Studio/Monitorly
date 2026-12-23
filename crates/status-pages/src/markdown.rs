//! Markdown subset: headings, emphasis, lists, quotes, links and code. Raw HTML is shown as text and
//! images become links, so the output never contains markup chosen by the author.

use std::fmt::Write;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use crate::html::{esc, link_url, push_esc};

/// `heading_base` is the level given to a top-level Markdown heading. With `links` off, link text is
/// kept but not clickable.
pub fn render(source: &str, heading_base: u8, links: bool) -> String {
    let mut out = String::with_capacity(source.len() + source.len() / 4);
    // Whether each open link was accepted, so the closing tag matches.
    let mut open = Vec::new();
    let level = |l: pulldown_cmark::HeadingLevel| (l as u8 + heading_base - 1).clamp(1, 6);
    for event in Parser::new_ext(source, Options::ENABLE_STRIKETHROUGH) {
        match event {
            Event::Text(t) | Event::Html(t) | Event::InlineHtml(t) => push_esc(&mut out, &t),
            Event::Code(t) => _ = write!(out, "<code>{}</code>", esc(&t)),
            Event::SoftBreak => out.push('\n'),
            Event::HardBreak => out.push_str("<br>"),
            Event::Rule => out.push_str("<hr>"),
            Event::Start(tag) => match tag {
                Tag::Paragraph => out.push_str("<p>"),
                Tag::Heading { level: l, .. } => _ = write!(out, "<h{}>", level(l)),
                Tag::BlockQuote(_) => out.push_str("<blockquote>"),
                Tag::CodeBlock(_) => {
                    out.push_str("<pre tabindex=\"0\"><code>");
                }
                Tag::List(None) => out.push_str("<ul>"),
                Tag::List(Some(1)) => out.push_str("<ol>"),
                Tag::List(Some(n)) => _ = write!(out, "<ol start=\"{n}\">"),
                Tag::Item => out.push_str("<li>"),
                Tag::Emphasis => out.push_str("<em>"),
                Tag::Strong => out.push_str("<strong>"),
                Tag::Strikethrough => out.push_str("<s>"),
                Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } => {
                    let url = link_url(&dest_url).filter(|_| links);
                    if let Some(url) = url {
                        _ = write!(out, "<a href=\"{}\" rel=\"noopener\">", esc(url));
                    }
                    open.push(url.is_some());
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => out.push_str("</p>"),
                TagEnd::Heading(l) => _ = write!(out, "</h{}>", level(l)),
                TagEnd::BlockQuote(_) => out.push_str("</blockquote>"),
                TagEnd::CodeBlock => out.push_str("</code></pre>"),
                TagEnd::List(true) => out.push_str("</ol>"),
                TagEnd::List(false) => out.push_str("</ul>"),
                TagEnd::Item => out.push_str("</li>"),
                TagEnd::Emphasis => out.push_str("</em>"),
                TagEnd::Strong => out.push_str("</strong>"),
                TagEnd::Strikethrough => out.push_str("</s>"),
                TagEnd::Link | TagEnd::Image => {
                    out.push_str(if open.pop() == Some(true) { "</a>" } else { "" });
                }
                _ => {}
            },
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::render;

    #[test]
    fn supports_the_subset() {
        let html = render("# Hi\n\nA **b** *c* `d` [e](https://f.example)\n\n- one\n- two\n\n3. x", 2, true);
        for part in [
            "<h2>Hi</h2>",
            "<strong>b</strong>",
            "<em>c</em>",
            "<code>d</code>",
            "<a href=\"https://f.example\" rel=\"noopener\">e</a>",
            "<ul><li>one</li>",
            "<ol start=\"3\">",
        ] {
            assert!(html.contains(part), "{part} missing in {html}");
        }
    }

    #[test]
    fn hostile_input_stays_text() {
        let html = render(
            "<script>alert(1)</script>\n\nx <img src=x onerror=alert(1)> [a](javascript:alert(1)) \
             ![b](https://t.example/p.png) [q](https://a.example/\"onclick=1)\n\n```<b>\n</code><script>\n```",
            2,
            true,
        );
        assert!(!html.contains("<script") && !html.contains("<img") && !html.contains("href=\"javascript"));
        assert!(!html.contains("\"onclick") && !html.contains("<b>"));
        assert!(html.contains(">b</a>"));
    }

    #[test]
    fn deep_nesting_is_handled() {
        render(&">".repeat(20_000), 2, true);
        render(&"*a ".repeat(20_000), 2, true);
        render(&"[".repeat(20_000), 2, true);
    }
}
