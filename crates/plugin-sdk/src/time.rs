//! RFC 3339 timestamps, which nearly every API uses, without a date library.

/// Days since 1970-01-01 of a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// Parses e.g. `2026-01-31T09:30:00Z` or `2026-01-31T10:30:00.250+01:00` into Unix milliseconds.
pub fn parse_rfc3339(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    let num = |from: usize, to: usize| -> Option<i64> {
        let part = b.get(from..to)?;
        part.iter().try_fold(0, |n, c| c.is_ascii_digit().then(|| n * 10 + i64::from(c - b'0')))
    };
    let sep = |at: usize, any: &[u8]| b.get(at).is_some_and(|c| any.contains(c)).then_some(());
    let (y, mo, d) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let (h, mi, sec) = (num(11, 13)?, num(14, 16)?, num(17, 19)?);
    sep(4, b"-").and(sep(7, b"-")).and(sep(10, b"Tt ")).and(sep(13, b":")).and(sep(16, b":"))?;
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let month_days = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let last = *month_days.get(usize::try_from(mo - 1).ok()?)?;
    if d < 1 || d > last || h > 23 || mi > 59 || sec > 60 {
        return None;
    }
    let mut at = 19;
    let mut millis = 0;
    if b.get(at) == Some(&b'.') {
        let digits = b[at + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
        let n = digits.min(3);
        millis = num(at + 1, at + 1 + n)? * [1000, 100, 10, 1][n];
        if digits == 0 {
            return None;
        }
        at += 1 + digits;
    }
    let offset = match (b.get(at)?, b.len() - at) {
        (b'Z' | b'z', 1) => 0,
        (sign @ (b'+' | b'-'), 6) => {
            sep(at + 3, b":")?;
            let minutes = num(at + 1, at + 3)? * 60 + num(at + 4, at + 6)?;
            if *sign == b'+' { minutes } else { -minutes }
        }
        _ => return None,
    };
    let days = days_from_civil(y, mo, d);
    Some((((days * 24 + h) * 60 + mi - offset) * 60 + sec) * 1000 + millis)
}

/// `YYYY-MM-DD` in UTC.
pub fn format_date(ms: i64) -> String {
    let z = ms.div_euclid(86_400_000) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{:04}-{m:02}-{d:02}", yoe + era * 400 + i64::from(m <= 2))
}

#[cfg(test)]
mod tests {
    use super::parse_rfc3339 as p;

    #[test]
    fn dates_round_trip() {
        for day in ["1970-01-01", "1999-12-31", "2000-02-29", "2024-03-01", "2100-02-28", "1900-01-15"] {
            assert_eq!(super::format_date(p(&format!("{day}T23:59:59Z")).unwrap()), day);
        }
    }

    #[test]
    fn valid() {
        assert_eq!(p("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(p("2000-02-29T12:00:00Z"), Some(951_825_600_000));
        assert_eq!(p("2026-01-31T10:30:00.25+01:00"), p("2026-01-31T09:30:00.250Z"));
        assert_eq!(p("2026-01-31T04:30:00.123456-05:00"), p("2026-01-31T09:30:00.123Z"));
        assert_eq!(p("1969-12-31T23:59:59Z"), Some(-1000));
    }

    #[test]
    fn invalid() {
        for s in [
            "",
            "2026-01-31",
            "2026-02-29T00:00:00Z",
            "2026-13-01T00:00:00Z",
            "2026-01-01T24:00:00Z",
            "2026-01-01T00:00:00",
            "2026-01-01T00:00:00.Z",
            "2026-01-01T00:00:00+0100",
            "2026-01-01T00:00:00Zjunk",
            "éééé-01-01T00:00:00Z",
        ] {
            assert_eq!(p(s), None, "{s}");
        }
    }
}
