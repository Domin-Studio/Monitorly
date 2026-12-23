//! Calendar dates: conversion to and from [`Millis`], time zones, and the date formats of other systems.
//!
//! Dates from feeds and registries are read here rather than with the parsers of `jiff`. Those reject
//! the last day of the year 9999, which certificates and registries use for "never", take unknown zone
//! names such as `CET` for UTC, and accept forms that are no valid dates in the format at hand.

use jiff::{
    SignedDuration,
    civil::{Date, DateTime},
    tz::{TimeZone, TimeZoneDatabase},
};

use crate::Millis;

const EPOCH: DateTime = DateTime::constant(1970, 1, 1, 0, 0, 0, 0);
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// The date and time in UTC, or `None` outside the years -9999 to 9999.
pub fn utc(ms: Millis) -> Option<DateTime> {
    EPOCH.checked_add(SignedDuration::from_millis(ms)).ok()
}

/// The inverse of [`utc`]; fractions of a millisecond are rounded down.
pub fn from_utc(t: DateTime) -> Millis {
    t.duration_since(EPOCH).as_nanos().div_euclid(1_000_000) as Millis
}

/// `2026-12-23T04:26:40+00:00`, with milliseconds when there are any.
pub fn rfc3339(ms: Millis) -> Option<String> {
    let format = if ms % 1000 == 0 { "%Y-%m-%dT%H:%M:%S+00:00" } else { "%Y-%m-%dT%H:%M:%S%.3f+00:00" };
    utc(ms).map(|t| t.strftime(format).to_string())
}

/// Finds a time zone by its exact IANA name. The data is part of the program, because containers and
/// Windows may have none.
pub fn zone(name: &str) -> Option<TimeZone> {
    // The database ignores case and has a placeholder for machines that are not set up.
    TimeZoneDatabase::bundled().get(name).ok().filter(|z| z.iana_name() == Some(name) && name != "Factory")
}

/// Reads RFC 3339, also with a space instead of the `T`.
pub fn parse_rfc3339(s: &str) -> Option<Millis> {
    let mut s = Scan(s);
    let mut f = Fields { year: s.number(4, 4)?, ..Fields::default() };
    s.eat('-')?;
    f.month = s.number(2, 2)?;
    s.eat('-')?;
    f.day = s.number(2, 2)?;
    s.eat('T').or_else(|| s.eat('t')).or_else(|| s.eat(' '))?;
    f.hour = s.number(2, 2)?;
    s.eat(':')?;
    f.minute = s.number(2, 2)?;
    s.eat(':')?;
    f.second = s.number(2, 2)?;
    f.millis = s.fraction()?;
    if s.eat('Z').or_else(|| s.eat('z')).is_none() {
        f.offset = s.offset(|s| s.eat(':'))?;
    }
    s.0.is_empty().then(|| f.millis()).flatten()
}

/// Reads the dates of mail, HTTP and RSS, with the obsolete forms that RFC 2822 asks to support. Zone
/// names other than those in the standard are refused: guessing would shift the time.
pub fn parse_rfc2822(s: &str) -> Option<Millis> {
    let mut s = Scan(s.trim_start());
    let mut f = Fields::default();
    if let Some(d) = s.name(&WEEKDAYS) {
        f.weekday = Some(d);
        s.eat(',')?;
        s.space();
    }
    f.day = s.number(1, 2)?;
    s.space()?;
    f.month = s.name(&MONTHS)? as i64 + 1;
    s.space()?;
    let before = s.0.len();
    let year = s.number(2, usize::MAX)?;
    f.year = match before - s.0.len() {
        2 if year < 50 => year + 2000,
        2 | 3 => year + 1900,
        _ => year,
    };
    s.space()?;
    f.hour = s.number(2, 2)?;
    s.space();
    s.eat(':')?;
    s.space();
    f.minute = s.number(2, 2)?;
    let spaced = s.space();
    if s.eat(':').is_some() {
        f.second = s.number(2, 2)?;
        s.space()?;
    } else {
        spaced?;
    }
    f.offset = s.mail_zone()?;
    while !s.0.is_empty() {
        s.comment()?;
    }
    f.millis()
}

/// Reads a date in a fixed format, in UTC unless it has an offset. Parts that the format lacks are those
/// of 1970-01-01 00:00. Supports `%Y %m %d %H %M %S %a %b %B`, `%f` for an optional fraction with its
/// point, and `%z`. Numbers may lack leading zeros, and white space may be longer or missing.
pub fn parse(s: &str, format: &str) -> Option<Millis> {
    let mut s = Scan(s);
    let mut f = Fields::default();
    let mut format = format.chars();
    while let Some(c) = format.next() {
        match c {
            ' ' => drop(s.space()),
            '%' => match format.next()? {
                'Y' => f.year = s.year()?,
                'm' => f.month = s.spaced_number()?,
                'd' => f.day = s.spaced_number()?,
                'H' => f.hour = s.spaced_number()?,
                'M' => f.minute = s.spaced_number()?,
                'S' => f.second = s.spaced_number()?,
                'f' => f.millis = s.fraction()?,
                'a' => f.weekday = Some(s.name(&WEEKDAYS)?),
                'b' => f.month = s.name(&MONTHS)? as i64 + 1,
                'B' => {
                    let month = s.name(&MONTHS)?;
                    s.skip_ignoring_case(&MONTHS[month][3..]);
                    f.month = month as i64 + 1;
                }
                'z' => {
                    s.space();
                    f.offset = s.offset(|s| {
                        s.0 = s.0.trim_start_matches(|c: char| c == ':' || c.is_whitespace());
                        Some(())
                    })?;
                }
                _ => return None,
            },
            c => s.eat(c)?,
        }
    }
    s.0.is_empty().then(|| f.millis()).flatten()
}

/// Reads `2026-12-23`.
pub fn parse_date(s: &str) -> Option<Date> {
    parse(s, "%Y-%m-%d").and_then(utc).map(DateTime::date)
}

#[derive(Clone, Copy)]
struct Fields {
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
    millis: i64,
    /// Seconds east of UTC.
    offset: i64,
    /// Days since Monday; must agree with the date.
    weekday: Option<usize>,
}

impl Default for Fields {
    fn default() -> Self {
        Self {
            year: 1970,
            month: 1,
            day: 1,
            hour: 0,
            minute: 0,
            second: 0,
            millis: 0,
            offset: 0,
            weekday: None,
        }
    }
}

impl Fields {
    fn millis(self) -> Option<Millis> {
        let small = |n: i64| i8::try_from(n).ok();
        let date = Date::new(i16::try_from(self.year).ok()?, small(self.month)?, small(self.day)?).ok()?;
        if self.weekday.is_some_and(|d| d != date.weekday().to_monday_zero_offset() as usize)
            || self.offset.abs() >= 86_400
        {
            return None;
        }
        // A leap second is the first second of the next minute.
        let (second, leap) = if self.second == 60 { (59, 1000) } else { (self.second, 0) };
        let time = DateTime::new(
            date.year(),
            date.month(),
            date.day(),
            small(self.hour)?,
            small(self.minute)?,
            small(second)?,
            0,
        );
        Some(from_utc(time.ok()?) + leap + self.millis - self.offset * 1000)
    }
}

/// The unread part of a date. Methods return `None` when the text has something else.
struct Scan<'a>(&'a str);

impl Scan<'_> {
    fn eat(&mut self, c: char) -> Option<()> {
        self.0 = self.0.strip_prefix(c)?;
        Some(())
    }

    /// Skips white space; `None` when there is none.
    fn space(&mut self) -> Option<()> {
        let rest = self.0.trim_start();
        let found = rest.len() < self.0.len();
        self.0 = rest;
        found.then_some(())
    }

    fn number(&mut self, min: usize, max: usize) -> Option<i64> {
        let len = self.0.bytes().take(max).take_while(u8::is_ascii_digit).count();
        if len < min {
            return None;
        }
        let (digits, rest) = self.0.split_at(len);
        self.0 = rest;
        digits.parse().ok()
    }

    fn spaced_number(&mut self) -> Option<i64> {
        self.space();
        self.number(1, 2)
    }

    /// Four digits, or any number of them behind a sign.
    fn year(&mut self) -> Option<i64> {
        self.space();
        if self.eat('-').is_some() {
            self.number(1, usize::MAX).map(|y| -y)
        } else if self.eat('+').is_some() {
            self.number(1, usize::MAX)
        } else {
            self.number(1, 4)
        }
    }

    /// Milliseconds from an optional `.123456`.
    fn fraction(&mut self) -> Option<i64> {
        if self.eat('.').is_none() {
            return Some(0);
        }
        let len = self.0.bytes().take_while(u8::is_ascii_digit).count();
        if len == 0 {
            return None;
        }
        let (digits, rest) = self.0.split_at(len);
        self.0 = rest;
        Some(digits.bytes().chain(*b"00").take(3).fold(0, |n, b| n * 10 + i64::from(b - b'0')))
    }

    /// The position of the name whose first three letters come next.
    fn name(&mut self, names: &[&str]) -> Option<usize> {
        let start = self.0.get(..3)?;
        let found = names.iter().position(|n| n[..3].eq_ignore_ascii_case(start))?;
        self.0 = &self.0[3..];
        Some(found)
    }

    fn skip_ignoring_case(&mut self, word: &str) {
        if self.0.get(..word.len()).is_some_and(|s| s.eq_ignore_ascii_case(word)) {
            self.0 = &self.0[word.len()..];
        }
    }

    /// Seconds east of UTC from `+0100` with `separator` in the middle. Some systems write a real minus.
    fn offset(&mut self, separator: impl Fn(&mut Self) -> Option<()>) -> Option<i64> {
        let sign = if self.eat('+').is_some() {
            1
        } else {
            self.eat('-').or_else(|| self.eat('\u{2212}'))?;
            -1
        };
        let hours = self.number(2, 2)?;
        separator(self)?;
        let minutes = self.number(2, 2).filter(|m| *m < 60)?;
        Some(sign * (hours * 3600 + minutes * 60))
    }

    fn mail_zone(&mut self) -> Option<i64> {
        let len = self.0.bytes().take_while(u8::is_ascii_alphabetic).count();
        if len == 0 {
            return if self.0.starts_with('\u{2212}') { None } else { self.offset(|_| Some(())) };
        }
        let (name, rest) = self.0.split_at(len);
        self.0 = rest;
        let hours = match name.to_ascii_uppercase().as_str() {
            "GMT" | "UT" => 0,
            "EDT" => -4,
            "EST" | "CDT" => -5,
            "CST" | "MDT" => -6,
            "MST" | "PDT" => -7,
            "PST" => -8,
            // The military zones were specified with the wrong sign, so they say nothing. J is unused.
            "J" => return None,
            letter if letter.len() == 1 => 0,
            _ => return None,
        };
        Some(hours * 3600)
    }

    /// Skips `(a comment (nested))` and the white space before it.
    fn comment(&mut self) -> Option<()> {
        self.space();
        self.eat('(')?;
        let (mut depth, mut escaped) = (1, false);
        for (i, b) in self.0.bytes().enumerate() {
            match b {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                b'(' => depth += 1,
                b')' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                self.0 = &self.0[i + 1..];
                return Some(());
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2027-01-19T05:00:00Z
    const T: Millis = 1_800_334_800_000;
    /// 9999-12-31T23:59:59Z, beyond the range of `jiff::Timestamp`.
    const NEVER: Millis = 253_402_300_799_000;

    #[test]
    fn timestamps_convert_both_ways() {
        for ms in [0, 1, -1, T + 123, NEVER + 999, -62_135_596_800_000] {
            assert_eq!(utc(ms).map(from_utc), Some(ms));
        }
        for ms in [i64::MIN, i64::MAX, NEVER + 1000] {
            assert_eq!((utc(ms), rfc3339(ms)), (None, None));
        }
        assert_eq!(rfc3339(T).unwrap(), "2027-01-19T05:00:00+00:00");
        assert_eq!(rfc3339(T + 20).unwrap(), "2027-01-19T05:00:00.020+00:00");
        assert_eq!(rfc3339(-1).unwrap(), "1969-12-31T23:59:59.999+00:00");
        assert_eq!(rfc3339(NEVER).unwrap(), "9999-12-31T23:59:59+00:00");
    }

    #[test]
    fn zones_are_bundled_and_named_exactly() {
        for name in ["UTC", "Etc/UTC", "Europe/Warsaw", "US/Pacific", "GMT+0", "EST5EDT", "Asia/Kolkata"] {
            assert_eq!(zone(name).unwrap().iana_name(), Some(name));
        }
        for name in ["", "utc", "europe/warsaw", "Etc/Unknown", "Factory", "../etc/passwd", "+02:00", "CEST"]
        {
            assert!(zone(name).is_none(), "{name}");
        }
    }

    #[test]
    fn rfc3339_is_strict() {
        for (s, want) in [
            ("2027-01-19T05:00:00Z", T),
            ("2027-01-19 05:00:00z", T),
            ("2027-01-19t06:30:00+01:30", T),
            ("2027-01-19T04:00:00\u{2212}01:00", T),
            ("2027-01-19T05:00:00.1239999999999Z", T + 123),
            ("2027-01-19T04:59:60Z", T),
            ("9999-12-31T23:59:59Z", NEVER),
            ("0001-01-01T00:00:00Z", -62_135_596_800_000),
        ] {
            assert_eq!(parse_rfc3339(s), Some(want), "{s}");
        }
        for s in [
            "",
            "2027-01-19",
            "2027-01-19T05:00Z",
            "2027-01-19T05:00:00",
            "2027-01-19T05:00:00+01",
            "2027-01-19T05:00:00+0100",
            "2027-01-19T05:00:00+24:00",
            "2027-01-19T05:00:00.Z",
            "2027-01-19T05:00:00,5Z",
            "2027-01-19T05:00:00Z[UTC]",
            "2027-01-19T05:00:61Z",
            "2027-01-19T24:00:00Z",
            "2027-02-29T05:00:00Z",
            "20270119T050000Z",
            "+002027-01-19T05:00:00Z",
            " 2027-01-19T05:00:00Z",
            "2027-01-19é05:00:00Z",
        ] {
            assert_eq!(parse_rfc3339(s), None, "{s}");
        }
    }

    #[test]
    fn mail_dates_include_obsolete_forms() {
        for (s, want) in [
            ("Tue, 19 Jan 2027 05:00:00 GMT", T),
            ("tue,19 JAN 27 05:00 ut", T),
            ("  19  Jan  127  05 : 00:00  -0000", T),
            ("Mon, 18 Jan 2027 21:00:00 PST", T),
            ("Tue, 19 Jan 2027 06:00:00 +0100", T),
            ("Tue, 19 Jan 2027 05:00:00 A", T),
            ("Tue, 19 Jan 2027 05:00:00 GMT (a (nested \\) one)) (b)", T),
            ("Tue, 19 Jan 2027 04:59:60 GMT", T),
            ("Fri, 31 Dec 9999 23:59:59 GMT", NEVER),
            ("Thu, 1 Jan 70 00:00:00 GMT", 0),
        ] {
            assert_eq!(parse_rfc2822(s), Some(want), "{s}");
        }
        for s in [
            "",
            "Mon, 19 Jan 2027 05:00:00 GMT",
            "Tue 19 Jan 2027 05:00:00 GMT",
            "Tuesday, 19 Jan 2027 05:00:00 GMT",
            "Tue, 19 January 2027 05:00:00 GMT",
            "Tue, 19 Jan 2027 5:00:00 GMT",
            "Tue, 19 Jan 2027 05:00:00",
            "Tue, 19 Jan 2027 05:00:00 +01:00",
            "Tue, 19 Jan 2027 05:00:00 CET",
            "Tue, 19 Jan 2027 05:00:00 J",
            "Tue, 19 Jan 2027 05:00:00 GMT (open",
            "Tue, 19 Jan 2027 05:00:00 GMT ",
            "Tue, 19 Jan 99999999999999999999 05:00:00 GMT",
        ] {
            assert_eq!(parse_rfc2822(s), None, "{s}");
        }
    }

    #[test]
    fn fixed_formats_are_lenient_about_padding() {
        let p = |s, f| parse(s, f);
        for (s, f) in [
            ("2027-1-19 5:0:0", "%Y-%m-%d %H:%M:%S%f"),
            (" 2027-01-19\u{a0} 05:00:00.0", "%Y-%m-%d %H:%M:%S%f"),
            ("2027-01-19 07:00:00 +02 00", "%Y-%m-%d %H:%M:%S%f %z"),
            ("Tue, 19 Jan 2027 06:00:00+01:00", "%a, %d %b %Y %H:%M:%S %z"),
            ("january 19, 2027 05:00", "%B %d, %Y %H:%M"),
            ("Jan 19,2027 05:00", "%B %d, %Y %H:%M"),
        ] {
            assert_eq!(p(s, f), Some(T), "{s}");
        }
        assert_eq!(p("09:30", "%H:%M"), Some(9 * 3_600_000 + 30 * 60_000));
        for (s, f) in [
            ("24:00", "%H:%M"),
            ("9am", "%H:%M"),
            ("09:30 ", "%H:%M"),
            ("2027-01-19", "%Y-%m-%d %H:%M"),
            ("99999-01-19", "%Y-%m-%d"),
            ("+99999-01-19", "%Y-%m-%d"),
            ("Wed, 19 Jan 2027 06:00:00 +0100", "%a, %d %b %Y %H:%M:%S %z"),
            ("January 19, 2027 05:00", "%b %d, %Y %H:%M"),
        ] {
            assert_eq!(p(s, f), None, "{s}");
        }
        assert_eq!(parse_date("2026-12-23").unwrap().to_string(), "2026-12-23");
        assert_eq!(parse_date("2026-02-30"), None);
    }
}
