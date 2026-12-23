//! Turns the loose text found in status feeds into plain text, times, regions and states.

use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, NaiveTime};
use monitorly_core::Millis;
use regex::Regex;
use serde_json::Value;

const DAY: Millis = 86_400_000;

/// Compiles a pattern written in this crate. A typo fails the unit tests, which touch every pattern.
macro_rules! re {
    ($($name:ident = $pattern:expr;)+) => {
        $(static $name: std::sync::LazyLock<regex::Regex> =
            std::sync::LazyLock::new(|| regex::Regex::new($pattern).expect("constant pattern"));)+
    };
}
pub(crate) use re;

/// Shortens to at most `max` characters, ending in an ellipsis when something was cut.
pub(crate) fn truncate(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        None => s.to_owned(),
        Some(_) => s.chars().take(max.saturating_sub(1)).chain(['…']).collect(),
    }
}

/// Decodes one entity name such as `amp` or `#8211`. Anything else, including entities declared in
/// a document type definition, stays unexpanded.
pub(crate) fn entity(name: &str) -> Option<char> {
    if let Some(n) = name.strip_prefix('#') {
        let code = match n.strip_prefix(['x', 'X']) {
            Some(h) => u32::from_str_radix(h, 16).ok()?,
            None => n.parse().ok()?,
        };
        return char::from_u32(code).filter(|c| !c.is_control() || matches!(c, '\n' | '\t' | '\r'));
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "bull" => '•',
        "middot" => '·',
        "deg" => '°',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "euro" => '€',
        "rarr" => '→',
        "eacute" => 'é',
        "auml" => 'ä',
        "ouml" => 'ö',
        "uuml" => 'ü',
        "szlig" => 'ß',
        _ => return None,
    })
}

pub(crate) fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.bytes().take(12).position(|b| b == b';');
        match end.and_then(|e| entity(&rest[1..e]).map(|c| (e, c))) {
            Some((e, c)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Plain text from HTML (or from text that merely might contain HTML). Never yields markup that was
/// markup in the source; block elements become line breaks.
pub(crate) fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(i) = rest.find('<') {
        out.push_str(&decode_entities(&rest[..i]));
        rest = &rest[i..];
        if let Some(c) = rest.strip_prefix("<!--") {
            rest = c.find("-->").map_or("", |e| &c[e + 3..]);
            continue;
        }
        let name: String = rest[1..]
            .trim_start_matches('/')
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        if !name.starts_with(|c: char| c.is_ascii_alphabetic()) && !rest.starts_with("<!") {
            out.push('<');
            rest = &rest[1..];
            continue;
        }
        let opening = !rest.starts_with("</");
        let Some(end) = rest.find('>') else {
            // An unterminated tag: drop it rather than guess.
            rest = "";
            break;
        };
        rest = &rest[end + 1..];
        match name.as_str() {
            "script" | "style" if opening => {
                let close = format!("</{name}");
                let at = rest.to_ascii_lowercase().find(&close);
                rest = at.map_or("", |e| &rest[e..]);
            }
            "li" if opening => out.push_str("\n- "),
            "br" | "p" | "div" | "tr" | "ul" | "ol" | "table" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                out.push('\n');
            }
            "td" | "th" | "small" | "var" => out.push(' '),
            _ => {}
        }
    }
    out.push_str(&decode_entities(rest));
    tidy(&out)
}

/// Collapses runs of spaces, limits blank lines to one and removes control characters.
pub(crate) fn tidy(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut blank = 0;
    for line in s.lines() {
        let mut words = line.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty());
        let Some(first) = words.next() else {
            blank += 1;
            continue;
        };
        if !out.is_empty() {
            out.push_str(if blank > 0 { "\n\n" } else { "\n" });
        }
        blank = 0;
        out.push_str(first);
        for w in words {
            out.push(' ');
            out.push_str(w);
        }
    }
    out
}

/// Only web links are passed on; feeds are not trusted to supply other schemes.
pub(crate) fn web_url(s: &str) -> Option<String> {
    let u = url::Url::parse(s.trim()).ok()?;
    (matches!(u.scheme(), "http" | "https") && u.has_host() && u.as_str().len() <= 2000).then(|| u.into())
}

/// Reads RFC 3339, RFC 2822, `2027-01-19 05:00:00 UTC` and Unix times in seconds or milliseconds.
pub(crate) fn parse_time(s: &str) -> Option<Millis> {
    let s = s.trim();
    if s.is_empty() || s.len() > 64 {
        return None;
    }
    // Oracle and Azure write UTC and Z, which RFC 2822 does not know.
    let mail = |s: &str| {
        let known = s.strip_suffix(" UTC").or_else(|| s.strip_suffix(" Z")).map(|s| format!("{s} GMT"));
        DateTime::parse_from_rfc2822(known.as_deref().unwrap_or(s))
    };
    if let Ok(t) = DateTime::parse_from_rfc3339(s).or_else(|_| mail(s)) {
        return Some(t.timestamp_millis());
    }
    if let Ok(n) = s.parse::<f64>() {
        return epoch(n);
    }
    let bare = s.trim_end_matches("UTC").trim_end_matches("GMT").trim_end_matches('Z').trim_end();
    for f in ["%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M", "%Y-%m-%dT%H:%M"] {
        if let Ok(t) = NaiveDateTime::parse_from_str(bare, f) {
            return Some(t.and_utc().timestamp_millis());
        }
    }
    for f in ["%Y-%m-%d %H:%M:%S%.f %z", "%Y-%m-%dT%H:%M:%S%.f%z", "%a, %d %b %Y %H:%M:%S %z"] {
        if let Ok(t) = DateTime::parse_from_str(s, f) {
            return Some(t.timestamp_millis());
        }
    }
    Some(
        NaiveDate::parse_from_str(bare, "%Y-%m-%d")
            .ok()?
            .and_time(NaiveTime::MIN)
            .and_utc()
            .timestamp_millis(),
    )
}

pub(crate) fn time_value(v: &Value) -> Option<Millis> {
    match v {
        Value::String(s) => parse_time(s),
        Value::Number(n) => epoch(n.as_f64()?),
        _ => None,
    }
}

fn epoch(n: f64) -> Option<Millis> {
    // Seconds stay below 1e11 until the year 5138; milliseconds passed it in 1973.
    (n.is_finite() && (1e8..1e14).contains(&n)).then_some(if n < 1e11 {
        (n * 1000.0) as Millis
    } else {
        n as Millis
    })
}

const STAMP: &str = r"(\d{4}-\d{2}-\d{2}[T ]\d{1,2}:\d{2}(?::\d{2})?(?:Z| ?[+-]\d{2}:?\d{2})?|[A-Z][a-z]{2,8} \d{1,2}, \d{4},? \d{1,2}:\d{2}|\d{2}/\d{2}/\d{4} \d{1,2}:\d{2})";
re! {
    START = &format!(r"(?i:\bstart(?:s|ing)?(?: time| date| on)?)\s*:?\s*{STAMP}");
    END = &format!(r"(?i:\bend(?:s|ing)?(?: time| date| on)?)\s*:?\s*{STAMP}");
    RANGE = r"(?i)\b(jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]* (\d{1,2})(?:st|nd|rd|th)?(?:,? (\d{4}))?,?\s*(?:at|from|between)?\s*(\d{1,2}):(\d{2})\s*(?:to|and|until|-|–)\s*(?:(jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]* (\d{1,2})(?:,? \d{4})?,?\s*(?:at\s*)?)?(\d{1,2}):(\d{2})\s*(?:UTC|GMT)";
    STATUS_IN_TITLE = r"(?i)^\s*\[?\s*(resolved|completed|complete|cancell?ed|closed|fixed|ongoing|planned|scheduled|postponed|investigating|identified|monitoring|in progress|update|updated)\s*(?:\]|:|\s[-–]\s)";
    STATUS_AT_END = r"(?i)(?:[-–(\[]\s*)(resolved|completed|cancell?ed)\s*[)\]]?\s*$";
    LOCATION_CODE = r"(?i)\b(?:us|eu|ap|ca|sa|me|af|cn|il|mx|br|fr|nl|pl|de|it|es|uk|gb|se|jp|sg|id|asia|europe|northamerica|southamerica|australia|africa)-(?:gov-)?[a-z]{3,}(?:-[a-z]{2,3})*(?:-?\d{1,2})?(?:-?[a-d])?\b";
    SITE_CODE = r"\b([A-Z]{3,4})(\d{1,2})(?:-DC\d+)?\b";
    AIRPORT = r" - \(([A-Z]{3})\)$";
}

fn stamp(s: &str) -> Option<Millis> {
    parse_time(s).or_else(|| {
        ["%B %d, %Y %H:%M", "%b %d, %Y %H:%M", "%B %d, %Y, %H:%M", "%d/%m/%Y %H:%M"]
            .iter()
            .find_map(|f| NaiveDateTime::parse_from_str(s, f).ok())
            .map(|t| t.and_utc().timestamp_millis())
    })
}

/// A start and end announced in prose. Dates without a year are placed near `published`.
/// Times are read as UTC unless they carry an offset.
pub(crate) fn window_in(text: &str, published: Millis) -> (Option<Millis>, Option<Millis>) {
    let find = |re: &Regex| re.captures(text).and_then(|c| stamp(&c[1]));
    if let Some(start) = find(&START) {
        return (Some(start), find(&END).filter(|e| *e > start));
    }
    RANGE.captures(text).and_then(|c| range(&c, published)).map_or((None, None), |(s, e)| (Some(s), Some(e)))
}

fn range(c: &regex::Captures<'_>, published: Millis) -> Option<(Millis, Millis)> {
    let num = |i: usize| c.get(i).and_then(|m| m.as_str().parse::<u32>().ok());
    let month = |i: usize| {
        let m = c.get(i)?.as_str().to_ascii_lowercase();
        let all = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
        all.iter().position(|x| *x == m).map(|p| p as u32 + 1)
    };
    let at = |y: i32, m: u32, d: u32, h: u32, min: u32| {
        Some(NaiveDate::from_ymd_opt(y, m, d)?.and_hms_opt(h, min, 0)?.and_utc().timestamp_millis())
    };
    let (m, d) = (month(1)?, num(2)?);
    let start_in = |y: i32| at(y, m, d, num(4)?, num(5)?);
    let start = match num(3) {
        Some(y) => start_in(y as i32)?,
        None => {
            let year = DateTime::from_timestamp_millis(published)?.year();
            (year - 1..=year + 1).filter_map(start_in).min_by_key(|t| (t - published).abs())?
        }
    };
    let year = DateTime::from_timestamp_millis(start)?.year();
    let (em, ed) = (month(6).unwrap_or(m), num(7).unwrap_or(d));
    let mut end = at(year, em, ed, num(8)?, num(9)?)?;
    if end <= start {
        end = if month(6).is_some() { at(year + 1, em, ed, num(8)?, num(9)?)? } else { end + DAY };
    }
    (end > start).then_some((start, end))
}

/// Maps the status vocabulary of the common status page products to `scheduled`, `active` or `resolved`.
pub(crate) fn state_from_word(word: &str) -> Option<&'static str> {
    let w = word.trim().to_ascii_lowercase().replace([' ', '-'], "_");
    Some(match w.as_str() {
        "resolved"
        | "completed"
        | "complete"
        | "cancelled"
        | "canceled"
        | "closed"
        | "fixed"
        | "postmortem"
        | "available"
        | "maintenance_complete"
        | "maintenance_completed"
        | "done"
        | "finished"
        | "ok"
        | "inactive" => "resolved",
        "scheduled"
        | "planned"
        | "upcoming"
        | "maintenance_scheduled"
        | "not_started"
        | "notstarted"
        | "future"
        | "pending"
        | "postponed" => "scheduled",
        "investigating"
        | "identified"
        | "monitoring"
        | "in_progress"
        | "inprogress"
        | "verifying"
        | "ongoing"
        | "active"
        | "open"
        | "started"
        | "update"
        | "updated"
        | "mitigating"
        | "firing"
        | "triggered"
        | "maintenance_in_progress"
        | "maintenance_verifying"
        | "service_disruption"
        | "service_outage"
        | "service_information" => "active",
        _ => return None,
    })
}

pub(crate) fn state_in_title(title: &str) -> Option<&'static str> {
    let c = STATUS_IN_TITLE.captures(title).or_else(|| STATUS_AT_END.captures(title))?;
    state_from_word(&c[1])
}

pub(crate) fn mentions_maintenance(s: &str) -> bool {
    let s = s.to_ascii_lowercase();
    ["maintenance", "this is a scheduled event", "planned work", "scheduled upgrade"]
        .iter()
        .any(|k| s.contains(k))
}

/// `true` when the whole term is a location code such as `eu-west-1`, `FR-PAR` or `GRA11`.
pub(crate) fn is_region(term: &str) -> bool {
    let whole = |re: &Regex| re.find(term).is_some_and(|m| m.len() == term.len());
    whole(&LOCATION_CODE) || (whole(&SITE_CODE) && site(term))
}

/// Product names have the same shape as site codes.
fn site(code: &str) -> bool {
    let letters = code.trim_end_matches(|c: char| !c.is_ascii_uppercase());
    let letters = letters.split(|c: char| !c.is_ascii_uppercase()).next().unwrap_or_default();
    ![
        "HTTP", "IPV", "PHP", "SHA", "TLS", "WEB", "CDN", "AES", "MIFI", "RTX", "GEN", "UTF", "PCI", "RFC",
        "SMB",
    ]
    .contains(&letters)
}

/// Location codes mentioned in a title or component name.
pub(crate) fn regions_in(text: &str) -> Vec<String> {
    // Host names such as `uk-fast-node1.example.com` merely begin like a location.
    let whole = |m: &regex::Match<'_>| {
        let mut after = text[m.end()..].chars();
        match after.next() {
            Some('-' | '_') => false,
            Some('.') => !after.next().is_some_and(char::is_alphanumeric),
            _ => true,
        }
    };
    let mut out: Vec<String> =
        LOCATION_CODE.find_iter(text).filter(whole).map(|m| m.as_str().to_owned()).collect();
    out.extend(SITE_CODE.find_iter(text).map(|m| m.as_str()).filter(|s| site(s)).map(str::to_owned));
    out.extend(AIRPORT.captures(text).map(|c| c[1].to_owned()));
    out
}

/// Adds values that are not present yet, ignoring case.
pub(crate) fn extend_unique(into: &mut Vec<String>, from: impl IntoIterator<Item = String>) {
    for v in from {
        let v = truncate(&tidy(&v), 200);
        if !v.is_empty() && !into.iter().any(|x| x.eq_ignore_ascii_case(&v)) {
            into.push(v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> Millis {
        DateTime::parse_from_rfc3339(s).unwrap().timestamp_millis()
    }

    #[test]
    fn html_becomes_plain_text() {
        assert_eq!(
            html_to_text("<p>One &amp; two</p><ul><li>a</li><li>b</li></ul><script>alert('x')</script>end"),
            "One & two\n\n- a\n- b\nend"
        );
        assert_eq!(
            html_to_text("latency < 5 ms &lt;b&gt; &unknown; & done"),
            "latency < 5 ms <b> &unknown; & done"
        );
        assert_eq!(html_to_text("a<!-- <b> -->b<img src=x onerror=alert(1)>c<unterminated"), "abc");
        assert_eq!(html_to_text("&#8211;&#x2014;&#0;&#99999999;"), "–—&#0;&#99999999;");
        assert_eq!(html_to_text("<é>&é;"), "<é>&é;");
        assert_eq!(html_to_text("<SCRIPT>İİ</SCRIPT>ok"), "ok");
    }

    #[test]
    fn times_in_every_supported_form() {
        let want = t("2027-01-19T05:00:00Z");
        for s in [
            "2027-01-19T05:00:00Z",
            "2027-01-19T06:00:00.000+01:00",
            "Tue, 19 Jan 2027 05:00:00 GMT",
            "Tue, 19 Jan 2027 05:00:00 UTC",
            "Mon, 18 Jan 2027 21:00:00 PST",
            "Tue, 19 Jan 2027 05:00:00 Z",
            "2027-01-19 05:00:00 UTC",
            "2027-01-19 05:00",
            "2027-01-19 07:00:00 +0200",
            "1800334800",
            "1800334800000",
        ] {
            assert_eq!(parse_time(s), Some(want), "{s}");
        }
        for s in ["", "yesterday", "12", "NaN", "-5", "2027-13-40"] {
            assert_eq!(parse_time(s), None, "{s}");
        }
    }

    #[test]
    fn windows_in_prose() {
        let published = t("2026-12-20T00:00:00Z");
        let w = |s: &str| window_in(s, published);
        let (a, b) = (t("2027-01-06T13:00:00Z"), t("2027-01-06T15:00:00Z"));
        for s in [
            "on Wednesday, January 6, from 13:00 to 15:00 UTC (13:00 to 15:00 GMT).",
            "THIS IS A SCHEDULED EVENT Jan 6, 13:00 - 15:00 UTC",
            "Start Time: 2027-01-06 13:00:00 UTC\nEnd Time: 2027-01-06 15:00:00 UTC",
            "Start time : 06/01/2027 13:00 UTC\nEnd time : 06/01/2027 15:00 UTC",
            "Start Time : January 6, 2027 13:00 UTC End Time : January 6, 2027 15:00 UTC",
            "Start: 2027-01-06T13:00:00+00:00\nEnds on: 2027-01-06T15:00:00+00:00",
        ] {
            assert_eq!(w(s), (Some(a), Some(b)), "{s}");
        }
        assert_eq!(
            w("Dec 31, 23:00 - Jan 1, 02:00 UTC"),
            (Some(t("2026-12-31T23:00:00Z")), Some(t("2027-01-01T02:00:00Z")))
        );
        assert_eq!(w("Dec 31, 23:00 - 02:00 UTC").1, Some(t("2027-01-01T02:00:00Z")));
        assert_eq!(w("We start soon and end later"), (None, None));
        assert_eq!(w("Feb 31, 10:00 - 11:00 UTC"), (None, None));
    }

    #[test]
    fn states_and_regions() {
        assert_eq!(state_in_title("[Completed] .FR registry maintenance"), Some("resolved"));
        assert_eq!(state_in_title("RESOLVED: Users cannot sign in"), Some("resolved"));
        assert_eq!(state_in_title("Network issue - Resolved"), Some("resolved"));
        assert_eq!(state_in_title("[PLANNED] Upgrade"), Some("scheduled"));
        assert_eq!(state_in_title("Scheduled maintenance in FRA1"), None);
        for r in
            ["eu-west-1", "FR-PAR", "us-gov-west-1", "GRA11", "EU-WEST-PAR", "europe-west2", "me-central-1a"]
        {
            assert!(is_region(r), "{r}");
        }
        for r in ["SERVERLESS-JOBS", "HTTP2", "IPV6", "in-progress", "Web Hosting", "GLOBAL"] {
            assert!(!is_region(r), "{r}");
        }
        assert_eq!(regions_in("San Jose, United States - (SJC)"), ["SJC"]);
        assert_eq!(regions_in("HTTP2 Pooler in eu-north-1 and eu-west-3."), ["eu-north-1", "eu-west-3"]);
        assert!(regions_in("Server uk-fast-web1481 and uk-fast-pve-node3200.example.io").is_empty());
    }

    #[test]
    fn links_are_limited_to_the_web() {
        assert!(web_url("https://example.com/a").is_some());
        for u in ["javascript:alert(1)", "data:text/html,x", "/relative", "file:///etc/passwd"] {
            assert!(web_url(u).is_none(), "{u}");
        }
    }
}
