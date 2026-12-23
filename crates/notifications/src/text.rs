//! Wording and text handling shared by all platforms.

use chrono::DateTime;
use monitorly_core::{
    Millis,
    event::{Event, EventKind, Severity},
};

use crate::Message;

/// Grouped events listed in one alert; the rest are counted.
const MAX_LISTED: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Tone {
    Up,
    Degraded,
    Down,
    Neutral,
}

impl Tone {
    pub fn of(e: &Event) -> Self {
        match e.severity {
            _ if e.kind.is_recovery() => Self::Up,
            Severity::Critical => Self::Down,
            Severity::Warning => Self::Degraded,
            Severity::Info => Self::Neutral,
        }
    }

    /// The dashboard's status colours. Test and information messages use the accent.
    pub fn colour(self) -> u32 {
        match self {
            Self::Up => 0x1a_8754,
            Self::Degraded => 0xa5_670f,
            Self::Down => 0xc8_372d,
            Self::Neutral => 0x2f_4de0,
        }
    }

    pub fn css(self) -> String {
        format!("#{:06x}", self.colour())
    }
}

pub(crate) fn label(kind: EventKind) -> &'static str {
    match kind {
        EventKind::MonitorDown => "Down",
        EventKind::MonitorUp => "Recovered",
        EventKind::MonitorDegraded => "Degraded",
        EventKind::CertificateExpiring => "Certificate expiring",
        EventKind::DomainExpiring => "Domain expiring",
        EventKind::HeartbeatMissed => "Heartbeat missed",
        EventKind::HeartbeatFailed => "Heartbeat failed",
        EventKind::AgentOffline => "Agent offline",
        EventKind::AgentOnline => "Agent online",
        EventKind::IncidentCreated => "New incident",
        EventKind::IncidentUpdated => "Incident updated",
        EventKind::IncidentResolved => "Incident resolved",
        EventKind::MaintenanceScheduled => "Maintenance scheduled",
        EventKind::MaintenanceStarted => "Maintenance started",
        EventKind::MaintenanceCompleted => "Maintenance completed",
        EventKind::ProviderIncident => "Provider incident",
        EventKind::ProviderMaintenance => "Provider maintenance",
        EventKind::ProviderResolved => "Provider incident resolved",
        EventKind::Test => "Test",
    }
}

pub(crate) fn time(at: Millis) -> String {
    DateTime::from_timestamp_millis(at)
        .map_or_else(String::new, |t| t.format("%-d %b %Y, %H:%M UTC").to_string())
}

pub(crate) fn headline(m: &Message) -> String {
    let title = one_line(&m.event.title);
    let title = if title.is_empty() { label(m.event.kind).to_owned() } else { title };
    if m.reminder { format!("Reminder: {title}") } else { title }
}

/// Name and value pairs shown below the message.
pub(crate) fn facts(m: &Message) -> Vec<(&'static str, String)> {
    let e = &m.event;
    let mut out = vec![("Status", label(e.kind).to_owned())];
    if let Some(monitor) = &e.monitor {
        out.push(("Monitor", one_line(&monitor.name)));
        out.push(("Target", one_line(&monitor.target)));
        out.push(("Tags", one_line(&monitor.tags.join(", "))));
    }
    out.push(("Time", time(e.at)));
    out.retain(|(_, v)| !v.is_empty());
    out
}

/// One line per grouped event, ending with a count when there are too many.
pub(crate) fn grouped(m: &Message) -> Vec<String> {
    let mut out: Vec<String> = m
        .grouped
        .iter()
        .take(MAX_LISTED)
        .map(|e| format!("{}: {}", label(e.kind), truncate(&one_line(&e.title), 120)))
        .collect();
    let more = m.grouped.len().saturating_sub(MAX_LISTED);
    if more > 0 {
        out.push(format!("and {more} more"));
    }
    out
}

/// A web address that may be offered as a link.
pub(crate) fn link(url: Option<&str>) -> Option<String> {
    let u = url::Url::parse(url?.trim()).ok()?;
    (matches!(u.scheme(), "http" | "https") && u.as_str().len() <= 500).then(|| u.into())
}

/// Collapses whitespace and removes control characters, for headlines and headers.
pub(crate) fn one_line(s: &str) -> String {
    s.split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Shortens to `max` UTF-16 units, the unit the chat platforms count in.
pub(crate) fn truncate(s: &str, max: usize) -> String {
    if s.encode_utf16().count() <= max {
        return s.to_owned();
    }
    let mut left = max.saturating_sub(1);
    let mut out: String = s
        .chars()
        .take_while(|c| {
            let fits = c.len_utf16() <= left;
            left = left.saturating_sub(c.len_utf16());
            fits
        })
        .collect();
    out.push('…');
    out
}

/// Shortens to `max` bytes of UTF-8.
pub(crate) fn truncate_bytes(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_owned();
    }
    let mut end = max.saturating_sub('…'.len_utf8());
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &s[..end])
}

/// Puts a zero-width space behind every sign that could start a mention (`@everyone`, `<!channel>`),
/// so that monitored content can never page people. The text looks the same.
pub(crate) fn defuse_mentions(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        let next = chars.peek();
        let mention = match c {
            '@' => next.is_some_and(|n| n.is_alphanumeric() || *n == '&' || *n == '!'),
            '<' => next.is_some_and(|n| matches!(n, '!' | '@' | '#')),
            _ => false,
        };
        if mention {
            out.push('\u{200b}');
        }
    }
    out
}

/// Escapes Markdown as understood by Discord and Mattermost.
pub(crate) fn escape_markdown(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '\\' | '*' | '_' | '~' | '`' | '|' | '[' | ']' | '(' | ')' | '<' | '>' | '#') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

pub(crate) fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncation_never_exceeds_the_limit_or_splits_characters() {
        assert_eq!(truncate("abc", 3), "abc");
        assert_eq!(truncate("abcd", 3), "ab…");
        assert_eq!(truncate("😀😀😀", 5), "😀😀…");
        assert_eq!(truncate("😀😀😀", 4), "😀…");
        assert_eq!(truncate_bytes("ééé", 5), "é…");
        assert_eq!(truncate_bytes("ééé", 6), "ééé");
    }

    #[test]
    fn mentions_are_defused() {
        for s in ["@everyone", "<!channel>", "<@U123>", "<@&99>", "<#C1>", "a@here"] {
            let d = defuse_mentions(s);
            assert!(d.contains('\u{200b}') && d.replace('\u{200b}', "") == s, "{s}");
        }
        assert_eq!(defuse_mentions("3 @ 4 < 5"), "3 @ 4 < 5");
    }

    #[test]
    fn links_are_limited_to_the_web() {
        assert!(link(Some("https://m.example/x")).is_some());
        for u in ["javascript:alert(1)", "x", "file:///etc/passwd"] {
            assert!(link(Some(u)).is_none());
        }
    }

    #[test]
    fn times_are_readable() {
        assert_eq!(time(1_798_000_000_000), "23 Dec 2026, 04:26 UTC");
        assert_eq!(time(i64::MAX), "");
    }
}
