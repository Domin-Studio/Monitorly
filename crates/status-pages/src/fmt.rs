//! Locale-aware dates, durations and numbers in the page's time zone.

use jiff::{Timestamp, ZonedDateTime, civil::Date, tz::TimeZone};
use monitorly_core::{Millis, time};

use crate::i18n::{DAY_UNIT, MONTHS, MONTHS_SHORT, language_index};

pub struct Formatter {
    lang: usize,
    /// `en-US` puts the month first and uses a 12-hour clock.
    us: bool,
    tz: TimeZone,
}

impl Formatter {
    pub fn new(language: &str, timezone: &str) -> Self {
        Self {
            lang: language_index(language),
            us: language.eq_ignore_ascii_case("en-us"),
            tz: time::zone(timezone).unwrap_or(TimeZone::UTC),
        }
    }

    fn at(&self, ms: Millis) -> ZonedDateTime {
        // Years far outside the calendar cannot be shifted into a time zone.
        let known = time::utc(ms).is_some_and(|t| (1..=9998).contains(&t.year()));
        let t = Timestamp::from_millisecond(if known { ms } else { 0 }).unwrap_or_default();
        t.to_zoned_datetime(self.tz.clone())
    }

    pub fn day(&self, ms: Millis) -> Date {
        self.at(ms).date()
    }

    /// `23 December 2026`.
    pub fn date_long(&self, d: Date) -> String {
        let (day, month, year) = (d.day(), MONTHS[self.lang][d.month() as usize - 1], d.year());
        match self.lang {
            0 if self.us => format!("{month} {day}, {year}"),
            1 => format!("{day}. {month} {year}"),
            2 if day == 1 => format!("1er {month} {year}"),
            3 | 6 => format!("{day} de {month} de {year}"),
            _ => format!("{day} {month} {year}"),
        }
    }

    /// `23 Dec`.
    pub fn date_short(&self, d: Date) -> String {
        let (day, month) = (d.day(), MONTHS_SHORT[self.lang][d.month() as usize - 1]);
        match self.lang {
            0 if self.us => format!("{month} {day}"),
            1 => format!("{day}. {month}"),
            _ => format!("{day} {month}"),
        }
    }

    fn clock(&self, t: &ZonedDateTime) -> String {
        if self.us {
            let hour = (t.hour() + 11) % 12 + 1;
            format!("{hour}:{:02} {}", t.minute(), if t.hour() >= 12 { "pm" } else { "am" })
        } else {
            format!("{:02}:{:02}", t.hour(), t.minute())
        }
    }

    /// `14:05`.
    pub fn time(&self, ms: Millis) -> String {
        self.clock(&self.at(ms))
    }

    /// `UTC`, `CET` or `UTC+03`.
    pub fn zone(&self, ms: Millis) -> String {
        let zone = self.at(ms).strftime("%Z").to_string();
        if zone.starts_with(['+', '-']) { format!("UTC{zone}") } else { zone }
    }

    /// `23 Dec, 14:05 UTC`; the year appears when it differs from that of `now`.
    pub fn moment(&self, ms: Millis, now: Millis) -> String {
        unbroken(format!("{}, {} {}", self.day_near(ms, now), self.time(ms), self.zone(ms)))
    }

    fn day_near(&self, ms: Millis, now: Millis) -> String {
        let day = self.day(ms);
        let short = self.date_short(day);
        if day.year() == self.day(now).year() { short } else { format!("{short} {}", day.year()) }
    }

    /// `23 Dec, 14:00 – 16:00 UTC`, or both dates when the range crosses midnight.
    pub fn range(&self, from: Millis, to: Millis, now: Millis) -> String {
        let start = unbroken(format!("{}, {}", self.day_near(from, now), self.time(from)));
        let end = if self.day(from) == self.day(to) {
            self.time(to)
        } else {
            format!("{}, {}", self.day_near(to, now), self.time(to))
        };
        format!("{start} – {}", unbroken(format!("{end} {}", self.zone(to))))
    }

    /// Value for `<time datetime>`.
    pub fn iso(&self, ms: Millis) -> String {
        iso(ms)
    }

    /// `2 h 13 min`; at most two units.
    pub fn duration(&self, ms: i64) -> String {
        let secs = ms.max(0) / 1000;
        let (d, h, m, s) = (secs / 86_400, secs / 3600 % 24, secs / 60 % 60, secs % 60);
        let units = [(d, DAY_UNIT[self.lang]), (h, "h"), (m, "min"), (s, "s")];
        let first = units.iter().position(|(n, _)| *n > 0).unwrap_or(3);
        // Seconds add nothing once an event lasted minutes.
        let last = if first == 2 { 2 } else { (first + 1).min(3) };
        units[first..=last]
            .iter()
            .enumerate()
            .filter(|(i, (n, _))| *i == 0 || *n > 0)
            .map(|(_, (n, unit))| format!("{n} {unit}"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn decimal(&self, s: String) -> String {
        if self.lang == 0 { s } else { s.replace('.', ",") }
    }

    /// Two decimals, rounded down so that an outage never reads as 100%.
    pub fn percent(&self, pct: f64) -> String {
        if !pct.is_finite() {
            return "–".into();
        }
        let cents = (pct.clamp(0.0, 100.0) * 100.0 + 1e-6).floor() as i64;
        let text = match (cents / 100, cents % 100) {
            (whole, 0) => format!("{whole}"),
            (whole, part) => format!("{whole}.{part:02}"),
        };
        format!("{}%", self.decimal(text))
    }

    /// `124 ms` or `1.24 s`.
    pub fn latency(&self, ms: f64) -> String {
        if !ms.is_finite() || ms < 0.0 {
            "–".into()
        } else if ms >= 1000.0 {
            self.decimal(format!("{:.2} s", ms / 1000.0))
        } else if ms >= 10.0 {
            format!("{ms:.0} ms")
        } else {
            self.decimal(format!("{ms:.1} ms"))
        }
    }

    /// A number as given, without a trailing `.0`.
    pub fn number(&self, n: f64) -> String {
        if !n.is_finite() {
            return "–".into();
        }
        self.decimal(format!("{}", (n * 100.0).round() / 100.0))
    }

    /// Axis label for a chart covering `hours`.
    pub fn tick(&self, ms: Millis, hours: u16) -> String {
        if hours <= 48 { self.time(ms) } else { self.date_short(self.day(ms)) }
    }
}

/// Non-breaking spaces keep a date and its time on one line.
fn unbroken(s: String) -> String {
    s.replace(' ', "\u{a0}")
}

pub fn iso(ms: Millis) -> String {
    time::utc(ms).or_else(|| time::utc(0)).unwrap_or_default().strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: Millis = 1_798_034_700_000;

    #[test]
    fn dates_follow_language_and_zone() {
        let day = jiff::civil::date(2026, 3, 1);
        let f = |l| Formatter::new(l, "UTC").date_long(day);
        assert_eq!(f("en"), "1 March 2026");
        assert_eq!(f("en-US"), "March 1, 2026");
        assert_eq!(f("de-AT"), "1. März 2026");
        assert_eq!(f("fr"), "1er mars 2026");
        assert_eq!(f("es"), "1 de marzo de 2026");
        assert_eq!(f("xx"), "1 March 2026");
        let utc = Formatter::new("en", "UTC");
        let warsaw = Formatter::new("en", "Europe/Warsaw");
        assert_ne!(utc.time(T), warsaw.time(T));
        assert_eq!(warsaw.zone(T), "CET");
        assert_eq!(Formatter::new("en", "nonsense").zone(T), "UTC");
        assert_eq!(Formatter::new("en", "America/Sao_Paulo").zone(T), "UTC-03");
        assert!(Formatter::new("en-US", "UTC").time(T).ends_with("pm"));
    }

    #[test]
    fn clocks_and_timestamps_keep_their_form() {
        let us = |ms| Formatter::new("en-US", "UTC").time(ms);
        assert_eq!(
            [0, 11, 12, 23].map(|h| us(h * 3_600_000)),
            ["12:00 am", "11:00 am", "12:00 pm", "11:00 pm"]
        );
        assert_eq!(iso(T + 999), "2026-12-23T14:05:00Z");
        assert_eq!(iso(253_402_300_799_999), "9999-12-31T23:59:59Z");
        assert_eq!(iso(i64::MAX), "1970-01-01T00:00:00Z");
        assert_eq!(Formatter::new("en", "europe/warsaw").zone(T), "UTC");
        assert_eq!(Formatter::new("en", "Asia/Kolkata").zone(T), "IST");
        assert_eq!(Formatter::new("en", "Asia/Kathmandu").zone(T), "UTC+0545");
    }

    #[test]
    fn ranges_collapse_within_one_day() {
        let f = Formatter::new("en", "UTC");
        let noon = 1_767_268_800_000; // 2026-01-01T12:00:00Z
        let range = |to| f.range(noon, to, noon).replace('\u{a0}', " ");
        assert_eq!(range(noon + 7_200_000), "1 Jan, 12:00 – 14:00 UTC");
        assert_eq!(range(noon + 86_400_000), "1 Jan, 12:00 – 2 Jan, 12:00 UTC");
        assert!(f.moment(noon - 86_400_000, noon).contains("2025"));
    }

    #[test]
    fn numbers_never_hide_downtime() {
        let f = Formatter::new("en", "UTC");
        assert_eq!(f.percent(100.0), "100%");
        assert_eq!(f.percent(99.9999), "99.99%");
        assert_eq!(f.percent(99.98), "99.98%");
        assert_eq!(f.percent(f64::NAN), "–");
        assert_eq!(Formatter::new("de", "UTC").percent(99.5), "99,50%");
        assert_eq!(f.latency(1240.0), "1.24 s");
        assert_eq!(f.latency(4.25), "4.2 ms");
        assert_eq!(f.duration(7_980_000), "2 h 13 min");
        assert_eq!(f.duration(125_000), "2 min");
        assert_eq!(f.duration(12_000), "12 s");
        assert_eq!(f.duration(-5), "0 s");
        assert_eq!(Formatter::new("fr", "UTC").duration(90_000_000), "1 j 1 h");
    }

    #[test]
    fn extreme_timestamps_do_not_panic() {
        let f = Formatter::new("en", "Pacific/Kiritimati");
        for ms in [i64::MIN, i64::MAX, -1, 253_402_300_799_999] {
            f.moment(ms, 0);
            f.iso(ms);
        }
    }
}
