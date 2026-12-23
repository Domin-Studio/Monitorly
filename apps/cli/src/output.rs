//! Terminal output: aligned tables, colours when wanted, and no surprises from remote text.

use std::io::{IsTerminal, Write};

use monitorly_core::{Millis, now_ms};
use serde_json::Value;
use unicode_width::UnicodeWidthStr;

/// Writes to standard output. A closed pipe (`monitorly ... | head`) is not an error.
pub fn print(text: &str) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
}

pub fn json(v: &Value) {
    // Pretty-printing a `Value` cannot fail.
    print(&format!("{}\n", serde_json::to_string_pretty(v).unwrap_or_default()));
}

pub fn colour() -> bool {
    std::io::stdout().is_terminal()
        && std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty())
        && std::env::var_os("TERM").is_none_or(|t| t != "dumb")
}

/// Remote text could contain escape sequences that rewrite the terminal.
pub fn clean(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// A string field, cleaned; `-` when missing or empty.
pub fn field(v: &Value, key: &str) -> String {
    match &v[key] {
        Value::String(s) if !s.is_empty() => clean(s),
        Value::Null | Value::String(_) => "-".into(),
        other => other.to_string(),
    }
}

fn paint(s: &str) -> Option<&'static str> {
    Some(match s {
        "up" | "resolved" | "yes" => "32",
        "down" | "critical" | "failed" => "31",
        "degraded" | "major" | "investigating" | "identified" => "33",
        "maintenance" | "monitoring" => "36",
        "paused" | "pending" => "90",
        _ => return None,
    })
}

/// Colours a status word; other text is returned unchanged.
pub fn status(s: &str, colour: bool) -> String {
    match paint(s).filter(|_| colour) {
        Some(c) => format!("\x1b[{c}m{s}\x1b[0m"),
        None => s.to_owned(),
    }
}

pub fn table(head: &[&str], rows: &[Vec<String>]) -> String {
    render(head, rows, colour())
}

fn render(head: &[&str], rows: &[Vec<String>], colour: bool) -> String {
    let widths: Vec<usize> = (0..head.len())
        .map(|i| rows.iter().map(|r| r[i].width()).chain([head[i].width()]).max().unwrap_or(0))
        .collect();
    let line = |cells: &[String], colour: bool| {
        let mut out = String::new();
        for (i, c) in cells.iter().enumerate() {
            out.push_str(&status(c, colour));
            if i + 1 < cells.len() {
                out.push_str(&" ".repeat(widths[i] - c.width() + 2));
            }
        }
        out.truncate(out.trim_end().len());
        out.push('\n');
        out
    };
    let head: Vec<String> = head.iter().map(|h| (*h).to_owned()).collect();
    std::iter::once(line(&head, false)).chain(rows.iter().map(|r| line(r, colour))).collect()
}

/// `key   value` lines.
pub fn pairs(rows: &[(&str, String)]) -> String {
    let w = rows.iter().map(|(k, _)| k.width()).max().unwrap_or(0) + 2;
    let c = colour();
    rows.iter().map(|(k, v)| format!("{k}{}{}\n", " ".repeat(w - k.width()), status(v, c))).collect()
}

pub fn ago(v: &Value) -> String {
    match v.as_i64() {
        Some(at) => format_ago(now_ms() - at),
        None => "never".into(),
    }
}

fn format_ago(ms: Millis) -> String {
    match ms / 1000 {
        ..5 => "just now".into(),
        s @ 5..60 => format!("{s} s ago"),
        s @ 60..3_600 => format!("{} min ago", s / 60),
        s @ 3_600..172_800 => format!("{} h ago", s / 3_600),
        s => format!("{} days ago", s / 86_400),
    }
}

pub fn time(v: &Value) -> String {
    v.as_i64()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map_or_else(|| "-".into(), |t| t.format("%Y-%m-%d %H:%M UTC").to_string())
}

pub fn latency(v: &Value) -> String {
    v.as_f64().map_or_else(|| "-".into(), |ms| format!("{ms:.0} ms"))
}

pub fn percent(v: &Value) -> String {
    v.as_f64().map_or_else(|| "no data".into(), |p| format!("{p:.2}%"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_line_up_for_wide_text_and_colours() {
        let rows =
            vec![vec!["up".into(), "日本".into(), "x".into()], vec!["paused".into(), "a".into(), "y".into()]];
        assert_eq!(
            render(&["STATUS", "NAME", "ID"], &rows, false),
            "STATUS  NAME  ID\nup      日本  x\npaused  a     y\n"
        );
        let c = render(&["STATUS", "NAME", "ID"], &rows, true);
        assert!(c.contains("\x1b[32mup\x1b[0m      日本"));
    }

    #[test]
    fn remote_text_cannot_control_the_terminal() {
        assert_eq!(field(&serde_json::json!({"n": "a\u{1b}[2Jb\n"}), "n"), "a [2Jb ");
        assert_eq!(field(&serde_json::json!({"n": ""}), "n"), "-");
    }

    #[test]
    fn times() {
        assert_eq!(format_ago(-50), "just now");
        assert_eq!(format_ago(7_200_000), "2 h ago");
        assert_eq!(time(&serde_json::json!(0)), "1970-01-01 00:00 UTC");
    }
}
