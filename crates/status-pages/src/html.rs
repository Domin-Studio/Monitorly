//! Escaping and URL rules shared by every renderer.

use url::Url;

/// Escapes text for element content and quoted attributes. Control characters, which are invalid in
/// XML and invisible in HTML, are dropped.
pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    push_esc(&mut out, s);
    out
}

pub fn push_esc(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\n' | '\t' => out.push(c),
            c if c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => out.push(c),
        }
    }
}

/// A link target visitors may follow: http(s), mailto, tel, a path on this site or a fragment.
pub fn link_url(url: &str) -> Option<&str> {
    let url = url.trim();
    if url.is_empty() || url.len() > 2048 || url.chars().any(|c| c.is_control() || c == '\\' || c == ' ') {
        return None;
    }
    if url.starts_with('#') || (url.starts_with('/') && !url.starts_with("//")) {
        return Some(url);
    }
    let parsed = Url::parse(url).ok()?;
    match parsed.scheme() {
        "http" | "https" => parsed.has_host().then_some(url),
        "mailto" | "tel" => (!parsed.path().is_empty()).then_some(url),
        _ => None,
    }
}

/// An uploaded asset. Images come only from this server so visiting a page contacts no third party.
pub fn asset_url(url: &str) -> Option<&str> {
    let name = url.strip_prefix("/assets/")?;
    let valid = !name.is_empty()
        && url.len() <= 300
        && !name.contains("..")
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/'));
    valid.then_some(url)
}

pub fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

/// Reduces an unvalidated ID to characters that are inert in HTML and CSS.
pub fn safe_id(id: &str) -> String {
    id.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')).take(64).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_limited_to_safe_targets() {
        for ok in
            ["https://a.example/x?y=1", "http://a", "mailto:a@b.example", "tel:+4420", "/assets/x", "#top"]
        {
            assert!(link_url(ok).is_some(), "{ok}");
        }
        for bad in [
            "",
            "javascript:alert(1)",
            " JaVaScRiPt:alert(1)",
            "java\nscript:alert(1)",
            "data:text/html,x",
            "//evil.example",
            "/\\evil.example",
            "vbscript:x",
            "ftp://a",
            "example.com",
            "mailto:",
            "https://",
        ] {
            assert!(link_url(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn images_come_from_assets_only() {
        assert!(asset_url("/assets/ast_01ab").is_some());
        for bad in
            ["/assets/", "/assets/../x", "/assets/a)b", "/assets/a\"", "https://a/assets/x", "//assets/x"]
        {
            assert!(asset_url(bad).is_none(), "{bad}");
        }
    }
}
