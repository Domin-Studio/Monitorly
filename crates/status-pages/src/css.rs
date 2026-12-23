//! Custom CSS sanitiser. Input is tokenised, checked and re-serialised, so nothing the tokenizer did
//! not understand survives, and every selector is confined to `.page`.

use cssparser::{ParseError, Parser, ToCss, Token};

use crate::html::asset_url;

const MAX_WARNINGS: usize = 20;
const MAX_DEPTH: u8 = 8;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SanitisedCss {
    pub css: String,
    /// What was removed and why, for the editor.
    pub warnings: Vec<String>,
}

#[derive(Default)]
struct Warnings(Vec<String>);

impl Warnings {
    fn add(&mut self, line: u32, message: impl std::fmt::Display) {
        if self.0.len() < MAX_WARNINGS {
            self.0.push(format!("Line {}: {message}", line + 1));
        }
    }
}

/// Keeps ordinary rules plus `@media`, `@supports`, `@container` and `@keyframes`. Drops imports,
/// fonts, remote or script-capable values, fixed positioning and nested rules.
pub fn sanitise_css(css: &str) -> SanitisedCss {
    let mut warnings = Warnings::default();
    let mut out = String::with_capacity(css.len() + 64);
    rules(&mut Parser::new(css), &mut out, &mut warnings, 0);
    // Serialisation never emits this; the check guards the one sequence that could end the element.
    if out.contains("</") {
        out.clear();
        warnings.add(0, "the stylesheet could not be made safe and was ignored");
    }
    SanitisedCss { css: out, warnings: warnings.0 }
}

/// Consumes a rule prelude and returns its tokens as text, plus whether a block follows.
fn prelude(p: &mut Parser) -> (Option<String>, bool) {
    let mut text = Some(String::new());
    loop {
        match p.next_including_whitespace_and_comments().cloned() {
            Err(_) => return (text, false),
            Ok(Token::Semicolon) => return (text, false),
            Ok(Token::CurlyBracketBlock) => return (text, true),
            Ok(token) => {
                let piece = plain(p, &token);
                text = text.zip(piece).map(|(a, b)| a + &b);
            }
        }
    }
}

/// Serialises a token that may not load anything or open a block. `None` rejects the construct.
fn plain(p: &mut Parser, token: &Token) -> Option<String> {
    match token {
        Token::WhiteSpace(_) | Token::Comment(_) => Some(" ".into()),
        Token::Function(name) => {
            let blocked = ["url", "src", "expression", "image", "image-set", "-webkit-image-set"];
            let ok = !blocked.iter().any(|b| name.eq_ignore_ascii_case(b));
            let inner = nested(p, plain)?;
            ok.then(|| format!("{}{inner})", css(token)))
        }
        Token::ParenthesisBlock => Some(format!("({})", nested(p, plain)?)),
        Token::SquareBracketBlock => Some(format!("[{}]", nested(p, plain)?)),
        Token::CurlyBracketBlock
        | Token::UnquotedUrl(_)
        | Token::BadUrl(_)
        | Token::BadString(_)
        | Token::AtKeyword(_)
        | Token::Semicolon
        | Token::CDO
        | Token::CDC => None,
        t if t.is_parse_error() => None,
        t => Some(css(t)),
    }
}

/// Applies `each` to every token of the block just opened.
fn nested(p: &mut Parser, each: fn(&mut Parser, &Token) -> Option<String>) -> Option<String> {
    p.parse_nested_block(|p| -> Result<Option<String>, ParseError<()>> {
        let mut out = Some(String::new());
        while let Ok(token) = p.next_including_whitespace_and_comments().cloned() {
            let piece = each(p, &token);
            out = out.zip(piece).map(|(a, b)| a + &b);
        }
        Ok(out)
    })
    .ok()
    .flatten()
}

/// Token text with `<` neutralised, so `</style` cannot appear even inside strings.
fn css(token: &Token) -> String {
    match token {
        Token::Delim('<') => "< ".into(),
        Token::Delim('\\') => String::new(),
        t => t.to_css_string().replace('<', "\\3c "),
    }
}

fn rules(p: &mut Parser, out: &mut String, warnings: &mut Warnings, depth: u8) {
    loop {
        p.skip_whitespace();
        let line = p.current_source_location().line;
        let start = p.state();
        match p.next().cloned() {
            Err(_) => return,
            Ok(Token::Semicolon | Token::CDO | Token::CDC) => {}
            Ok(Token::AtKeyword(name)) => at_rule(p, &name.to_ascii_lowercase(), line, out, warnings, depth),
            Ok(_) => {
                p.reset(&start);
                let (selectors, block) = prelude(p);
                if !block {
                    warnings.add(line, "a rule without a block was removed");
                    continue;
                }
                let scoped = selectors.as_deref().and_then(scope_selectors);
                if scoped.is_none() {
                    warnings.add(line, "a rule with an unsupported selector was removed");
                }
                let body = block_of(p, |p| declarations(p, warnings));
                if let (Some(selector), Some(body)) = (scoped, body)
                    && !body.is_empty()
                {
                    out.push_str(&format!("{selector}{{{body}}}"));
                }
            }
        }
    }
}

fn block_of<T>(p: &mut Parser, body: impl FnOnce(&mut Parser) -> T) -> Option<T> {
    p.parse_nested_block(|p| -> Result<T, ParseError<()>> { Ok(body(p)) }).ok()
}

fn at_rule(p: &mut Parser, name: &str, line: u32, out: &mut String, warnings: &mut Warnings, depth: u8) {
    let (prelude, block) = prelude(p);
    if !block {
        warnings.add(line, format_args!("@{name} was removed"));
        return;
    }
    let conditional = matches!(name, "media" | "supports" | "container");
    let keyframes = matches!(name, "keyframes" | "-webkit-keyframes");
    let Some(prelude) = prelude.filter(|_| (conditional || keyframes) && depth < MAX_DEPTH) else {
        warnings.add(line, format_args!("@{name} was removed"));
        return;
    };
    let mut inner = String::new();
    block_of(p, |p| {
        if conditional {
            rules(p, &mut inner, warnings, depth + 1);
        } else {
            frames(p, &mut inner, warnings);
        }
    });
    if !inner.is_empty() {
        out.push_str(&format!("@{name} {}{{{inner}}}", prelude.trim()));
    }
}

fn frames(p: &mut Parser, out: &mut String, warnings: &mut Warnings) {
    while !p.is_exhausted() {
        let line = p.current_source_location().line;
        let (stops, block) = prelude(p);
        if !block {
            return;
        }
        let stops = stops.filter(|s| {
            s.split(',').map(str::trim).all(|s| {
                s.eq_ignore_ascii_case("from")
                    || s.eq_ignore_ascii_case("to")
                    || s.strip_suffix('%').is_some_and(|n| n.parse::<f32>().is_ok())
            })
        });
        let body = block_of(p, |p| declarations(p, warnings));
        match (stops, body) {
            (Some(stops), Some(body)) => out.push_str(&format!("{}{{{body}}}", stops.trim())),
            _ => warnings.add(line, "an invalid keyframe was removed"),
        }
    }
}

/// Splits at top-level commas and confines each selector to the page element.
fn scope_selectors(text: &str) -> Option<String> {
    let mut p = Parser::new(text);
    let mut parts = vec![String::new()];
    while let Ok(token) = p.next_including_whitespace_and_comments().cloned() {
        if token == Token::Comma {
            parts.push(String::new());
        } else {
            let piece = plain(&mut p, &token)?;
            parts.last_mut()?.push_str(&piece);
        }
    }
    let scoped: Option<Vec<_>> = parts.iter().map(|s| scope(s.trim())).collect();
    scoped.map(|s| s.join(","))
}

fn scope(selector: &str) -> Option<String> {
    if selector.is_empty() || selector.contains('&') {
        return None;
    }
    // Rules written for the document root apply to the page element instead.
    let mut rest = selector;
    let mut rooted = false;
    loop {
        let root = [":root", "html", "body", ".page"].iter().find_map(|r| {
            let after = rest.get(r.len()..)?;
            let boundary = !after.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '\\'));
            (rest.get(..r.len())?.eq_ignore_ascii_case(r) && boundary).then_some(after)
        });
        let Some(after) = root else { break };
        rooted = true;
        let next = after.trim_start();
        let next = next.strip_prefix('>').map_or(next, str::trim_start);
        // `html body .x` and `html > body` collapse to one page element.
        if next.len() < after.len() && [":root", "html", "body", ".page"].iter().any(|r| next.starts_with(r))
        {
            rest = next;
        } else {
            rest = after;
            break;
        }
    }
    if !rooted {
        return Some(format!(".page {selector}"));
    }
    // Siblings of the page element are outside the page.
    if rest.trim_start().starts_with(['+', '~']) {
        return None;
    }
    Some(format!(".page{rest}"))
}

fn declarations(p: &mut Parser, warnings: &mut Warnings) -> String {
    let mut out = String::new();
    loop {
        p.skip_whitespace();
        let line = p.current_source_location().line;
        let token = match p.next().cloned() {
            Err(_) => return out,
            Ok(Token::Semicolon) => continue,
            Ok(t) => t,
        };
        let name = match token {
            Token::Ident(name) if p.try_parse(|p| p.expect_colon()).is_ok() => name,
            _ => {
                skip_declaration(p);
                warnings.add(line, "nested rules and invalid declarations are not supported");
                continue;
            }
        };
        match declaration(p, &name) {
            Some(value) => out.push_str(&format!("{}:{value};", css(&Token::Ident(name)))),
            None => warnings.add(line, format_args!("the value of {:?} is not allowed", &*name)),
        }
    }
}

/// Skips to the next semicolon or past the next block, whichever comes first.
fn skip_declaration(p: &mut Parser) {
    while let Ok(token) = p.next() {
        if matches!(token, Token::Semicolon | Token::CurlyBracketBlock) {
            return;
        }
    }
}

fn declaration(p: &mut Parser, name: &str) -> Option<String> {
    let mut value = Some(String::new());
    while let Ok(token) = p.next_including_whitespace_and_comments().cloned() {
        if token == Token::Semicolon {
            break;
        }
        let piece = value_token(p, &token);
        value = value.zip(piece).map(|(a, b)| a + &b);
    }
    let name = name.to_ascii_lowercase();
    value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty() && allowed(&name, v))
}

fn allowed(name: &str, value: &str) -> bool {
    let value = value.to_ascii_lowercase();
    match name {
        "behavior" | "behaviour" | "-ms-behavior" | "-moz-binding" => false,
        // Variables could smuggle in `fixed`, which would let page CSS cover the editor or a form.
        "position" => {
            let value = value.trim_end_matches("!important").trim_end_matches("! important").trim();
            matches!(value, "static" | "relative" | "absolute" | "sticky" | "inherit" | "initial" | "unset")
        }
        _ => true,
    }
}

fn value_token(p: &mut Parser, token: &Token) -> Option<String> {
    match token {
        Token::UnquotedUrl(url) => safe_url(url),
        Token::Function(name) => {
            let lower = name.to_ascii_lowercase();
            match lower.as_str() {
                "url" | "src" => {
                    let url = p
                        .parse_nested_block(|p| -> Result<String, ParseError<()>> {
                            let url = p.expect_string_cloned()?;
                            p.expect_exhausted()?;
                            Ok(url.to_string())
                        })
                        .ok()?;
                    safe_url(&url)
                }
                // Strings here are URLs, and a variable could supply one after these checks.
                "image" | "image-set" | "-webkit-image-set" | "expression" | "attr" | "element" => {
                    nested(p, |_, _| Some(String::new()));
                    None
                }
                _ => Some(format!("{}{})", css(token), nested(p, value_token)?)),
            }
        }
        Token::ParenthesisBlock => Some(format!("({})", nested(p, value_token)?)),
        Token::SquareBracketBlock => Some(format!("[{}]", nested(p, value_token)?)),
        other => plain(p, other),
    }
}

fn safe_url(url: &str) -> Option<String> {
    let url = url.trim();
    let raster = || {
        let data = url.strip_prefix("data:image/")?;
        let (kind, body) = data.split_once(";base64,")?;
        let ok = matches!(kind, "png" | "jpeg" | "gif" | "webp" | "avif")
            && body.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='));
        ok.then_some(url)
    };
    asset_url(url).or_else(raster).map(|u| format!("url(\"{u}\")"))
}

#[cfg(test)]
mod tests {
    use super::sanitise_css;

    fn clean(css: &str) -> String {
        sanitise_css(css).css
    }

    #[test]
    fn scopes_every_selector() {
        assert_eq!(clean("a, .b > c { color: red }"), ".page a,.page .b > c{color:red;}");
        assert_eq!(clean("body { margin: 0 }"), ".page{margin:0;}");
        assert_eq!(clean("html body .x{top:0}"), ".page .x{top:0;}");
        assert_eq!(clean("html > body{top:0}"), ".page{top:0;}");
        assert_eq!(clean(":root:hover{--a:1}"), ".page:hover{--a:1;}");
        assert_eq!(clean(".page .x{top:0}"), ".page .x{top:0;}");
        assert_eq!(clean(".pages{top:0}"), ".page .pages{top:0;}");
        assert_eq!(clean(":is(a,b){top:0}"), ".page :is(a,b){top:0;}");
        assert_eq!(clean("> a{top:0}"), ".page > a{top:0;}");
        assert_eq!(clean("a:nth-child(2n+1){top:0}"), ".page a:nth-child(2n+1){top:0;}");
        for dropped in ["body + script{top:0}", "& a{top:0}", "a,,b{top:0}", "{top:0}", "@x a{top:0}"] {
            assert_eq!(clean(dropped), "", "{dropped}");
        }
    }

    #[test]
    fn keeps_conditions_and_keyframes() {
        assert_eq!(
            clean("@media (max-width:600px){a{top:0}@supports (display:grid){b{top:1px}}}"),
            "@media (max-width:600px){.page a{top:0;}@supports (display:grid){.page b{top:1px;}}}"
        );
        assert_eq!(clean("@media (width < 600px){a{top:0}}"), "@media (width <  600px){.page a{top:0;}}");
        assert_eq!(clean("@keyframes f{from{top:0}50%{top:1px}}"), "@keyframes f{from{top:0;}50%{top:1px;}}");
    }

    #[test]
    fn drops_anything_that_loads_or_runs() {
        for css in [
            "@import 'https://evil.example/x.css';",
            "@import url(//evil.example);",
            "@font-face{font-family:x;src:url(/assets/x)}",
            "a{background:url(https://evil.example/x.png)}",
            "a{background:url('//evil.example')}",
            "a{background:u\\72l(https://evil.example)}",
            "a{background:url(data:image/svg+xml;base64,AAAA)}",
            "a{background:url(data:text/html,x)}",
            "a{background:image-set('https://evil.example' 1x)}",
            "a{background:image-set(var(--x) 1x)}",
            "a{background:-webkit-image-set(url(https://evil.example) 1x)}",
            "a{--x:url(https://evil.example)}",
            "a{content:attr(value)}",
            "a{width:expression(alert(1))}",
            "a{behavior:url(/assets/x)}",
            "a{-moz-binding:url(/assets/x)}",
            "a{position:fixed}",
            "a{position:FIXED !important}",
            "a{position:var(--p)}",
            "a{p\\6fsition:fixed}",
            "a[x=url(https://evil.example)]{top:0}",
            "@media url(https://evil.example){a{top:0}}",
            "@charset \"utf-7\";",
            "@namespace url(http://x);",
        ] {
            let result = sanitise_css(css);
            assert!(!result.css.contains("evil") && !result.css.contains("{top"), "{css} -> {}", result.css);
            assert_eq!(result.css, "", "{css}");
            assert!(!result.warnings.is_empty(), "{css}");
        }
    }

    #[test]
    fn comments_cannot_join_tokens() {
        assert!(!clean("a{background:url/**/(https://evil.example)}").contains("url("));
        assert!(!clean("a{width:ex/**/pression(1)}").contains("expression"));
    }

    #[test]
    fn keeps_local_images() {
        assert_eq!(
            clean("a{background:url(/assets/x) no-repeat}"),
            ".page a{background:url(\"/assets/x\") no-repeat;}"
        );
        assert!(clean("a{background:url('data:image/png;base64,iVBOR/+=')}").contains("data:image/png"));
    }

    #[test]
    fn cannot_leave_the_style_element_or_a_rule() {
        for css in [
            "a{content:'</style><script>alert(1)</script>'}",
            "</style><script>alert(1)</script>",
            "a{--x:</style>}",
            "a[title='</style>']{top:0}",
            "@media (a:'</style>'){a{top:0}}",
            "a{color:red}}</style>body{display:none}",
            "a{color:\\3c/style>}",
            "<!-- </style> -->",
            "a{content:\"\\</style>\"}",
            "\\</style>{top:0}",
            "a{color:red;/*</style>*/}",
        ] {
            let out = clean(css);
            assert!(!out.to_ascii_lowercase().contains("</"), "{css} -> {out}");
            assert_eq!(out.matches('{').count(), out.matches('}').count(), "{css} -> {out}");
            for rule in out.split('}').filter(|r| !r.trim().is_empty()) {
                assert!(rule.starts_with(".page") || rule.starts_with('@'), "{css} -> {out}");
            }
        }
    }

    #[test]
    fn output_is_stable_and_malformed_input_is_harmless() {
        let css =
            "a{color:red;b{top:0}margin:1px 2px!important}.x::before{content:'\\2014'}@media print{a{top:0}}";
        let once = clean(css);
        assert!(once.contains("margin:1px 2px!important"));
        assert_eq!(clean(&once), once);
        for bad in
            ["a{", "a{color", "}}}}", "@", "@media", "@media{", "a{b:c", "\0", "'", "a{content:'x", "/*"]
        {
            sanitise_css(bad);
        }
        sanitise_css(&"@media print{".repeat(5000));
        sanitise_css(&format!("a{{width:{}}}", "calc(".repeat(5000)));
        sanitise_css(&"(".repeat(50_000));
        assert!(sanitise_css(&"@import 'x';".repeat(100)).warnings.len() <= 20);
    }
}
