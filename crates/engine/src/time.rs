//! Calendars: weekly windows, cron expressions and recurring maintenance.

use jiff::{
    Timestamp, ToSpan, ZonedDateTime,
    civil::{Date, DateTime},
    tz::{AmbiguousOffset, TimeZone},
};
use monitorly_core::{Error, Millis, Result, model::ScheduleWindow, time};

pub const DAY_MS: Millis = 86_400_000;

pub fn timezone(name: &str) -> Result<TimeZone> {
    if name.is_empty() {
        return Ok(TimeZone::UTC);
    }
    time::zone(name).ok_or_else(|| Error::field("timezone", format!("`{name}` is not an IANA time zone")))
}

fn at(ms: Millis, tz: &TimeZone) -> ZonedDateTime {
    Timestamp::from_millisecond(ms).unwrap_or_default().to_zoned_datetime(tz.clone())
}

/// The first moment with this local time, or `None` when clocks skip it.
fn earliest(local: DateTime, tz: &TimeZone) -> Option<Millis> {
    let found = tz.to_ambiguous_timestamp(local);
    match found.offset() {
        AmbiguousOffset::Gap { .. } => None,
        _ => found.earlier().ok().map(Timestamp::as_millisecond),
    }
}

fn minutes(hhmm: &str) -> Option<i64> {
    time::parse(hhmm, "%H:%M").map(|ms| ms / 60_000)
}

pub fn validate_windows(windows: &[ScheduleWindow], tz: &str) -> Result<()> {
    timezone(tz)?;
    for w in windows {
        if w.days.is_empty() || w.days.iter().any(|d| !(1..=7).contains(d)) {
            return Err(Error::field("days", "must list days from 1 (Monday) to 7 (Sunday)"));
        }
        if minutes(&w.start).is_none() || minutes(&w.end).is_none() {
            return Err(Error::field("start", "times must use the form HH:MM"));
        }
    }
    Ok(())
}

pub fn in_windows(windows: &[ScheduleWindow], tz: &str, now: Millis) -> bool {
    let Ok(tz) = timezone(tz) else { return false };
    let local = at(now, &tz);
    let day = local.weekday().to_monday_one_offset() as u8;
    let yesterday = if day == 1 { 7 } else { day - 1 };
    let minute = i64::from(local.hour()) * 60 + i64::from(local.minute());
    windows.iter().any(|w| {
        let (Some(start), Some(end)) = (minutes(&w.start), minutes(&w.end)) else { return false };
        if start < end {
            w.days.contains(&day) && (start..end).contains(&minute)
        } else {
            (w.days.contains(&day) && minute >= start) || (w.days.contains(&yesterday) && minute < end)
        }
    })
}

/// First moment at or after `now` outside every window. Gives up after two weeks, when the windows
/// cover the whole week.
pub fn windows_end(windows: &[ScheduleWindow], tz: &str, now: Millis) -> Millis {
    const MINUTE: Millis = 60_000;
    if !in_windows(windows, tz, now) {
        return now;
    }
    let start = now - now.rem_euclid(MINUTE);
    (1..14 * 24 * 60)
        .map(|i| start + i * MINUTE)
        .find(|t| !in_windows(windows, tz, *t))
        .unwrap_or(now + 14 * DAY_MS)
}

pub fn parse_cron(expr: &str) -> Result<croner::Cron> {
    expr.parse::<croner::Cron>()
        .map_err(|_| Error::field("cron", format!("`{expr}` is not a valid cron expression")))
}

/// Next occurrence strictly after `after`.
pub fn next_cron(expr: &str, tz: &str, after: Millis) -> Result<Millis> {
    let tz = timezone(tz)?;
    parse_cron(expr)?
        .find_next_occurrence(&at(after, &tz), false)
        .map(|t| t.timestamp().as_millisecond())
        .map_err(|_| Error::field("cron", "never matches"))
}

/// Start of the occurrence that follows `starts_at`, or `None` for one-off maintenance. Local wall
/// time is kept across daylight-saving changes. Monthly repetition falls on `day`, or on the last day
/// of a shorter month.
pub fn next_occurrence(starts_at: Millis, recurrence: &str, tz: &str, day: i64) -> Option<Millis> {
    let tz = timezone(tz).ok()?;
    let local = at(starts_at, &tz).datetime();
    let next = match recurrence {
        "daily" => local.checked_add(1.day()),
        "weekly" => local.checked_add(7.days()),
        "monthly" => local.first_of_month().checked_add(1.month()).and_then(|first| {
            first.checked_add((day.clamp(1, i64::from(first.date().days_in_month())) - 1).days())
        }),
        _ => return None,
    }
    .ok()?;
    // The time does not exist on the day clocks go forward.
    earliest(next, &tz).or_else(|| earliest(next.checked_add(1.hour()).ok()?, &tz))
}

/// Day of the month in `tz`.
pub fn month_day(ms: Millis, tz: &str) -> i64 {
    at(ms, &timezone(tz).unwrap_or(TimeZone::UTC)).day().into()
}

/// Midnight in `tz` on the day containing `ms`, and the date itself.
pub fn day_start(ms: Millis, tz: &str) -> (Millis, Date) {
    let tz = timezone(tz).unwrap_or(TimeZone::UTC);
    let date = at(ms, &tz).date();
    (midnight(date, &tz), date)
}

fn midnight(date: Date, tz: &TimeZone) -> Millis {
    (0..4).find_map(|h| earliest(date.at(h, 0, 0, 0), tz)).unwrap_or(0)
}

/// The last `n` calendar days including today: `(date, start, end)`, oldest first.
pub fn last_days(n: u32, now: Millis, tz: &str) -> Vec<(String, Millis, Millis)> {
    let zone = timezone(tz).unwrap_or(TimeZone::UTC);
    let (_, today) = day_start(now, tz);
    (0..n)
        .rev()
        .filter_map(|i| {
            let d = today.checked_sub(i64::from(i).days()).ok()?;
            let end = midnight(d.checked_add(1.day()).ok()?, &zone);
            Some((d.to_string(), midnight(d, &zone), end))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(s: &str) -> Millis {
        time::parse_rfc3339(s).unwrap()
    }
    fn w(days: &[u8], start: &str, end: &str) -> Vec<ScheduleWindow> {
        vec![ScheduleWindow { days: days.to_vec(), start: start.into(), end: end.into() }]
    }

    #[test]
    fn windows_use_local_time_and_cross_midnight() {
        // 2026-01-05 is a Monday; Warsaw is UTC+1 in winter.
        let work = w(&[1, 2, 3, 4, 5], "09:00", "17:00");
        assert!(in_windows(&work, "Europe/Warsaw", ms("2026-01-05T08:00:00Z")));
        assert!(!in_windows(&work, "UTC", ms("2026-01-05T08:00:00Z")));
        let night = w(&[7], "22:00", "06:00");
        assert!(in_windows(&night, "UTC", ms("2026-01-04T23:00:00Z")));
        assert!(in_windows(&night, "UTC", ms("2026-01-05T05:59:00Z")));
        assert!(!in_windows(&night, "UTC", ms("2026-01-05T06:00:00Z")));
        assert_eq!(windows_end(&night, "UTC", ms("2026-01-04T23:00:30Z")), ms("2026-01-05T06:00:00Z"));
        assert!(validate_windows(&w(&[0], "09:00", "10:00"), "UTC").is_err());
        assert!(validate_windows(&w(&[1], "9am", "10:00"), "UTC").is_err());
    }

    #[test]
    fn cron_respects_time_zone() {
        assert_eq!(
            next_cron("30 2 * * *", "UTC", ms("2026-03-01T02:30:00Z")).unwrap(),
            ms("2026-03-02T02:30:00Z")
        );
        assert_eq!(
            next_cron("0 9 * * *", "America/New_York", ms("2026-01-01T00:00:00Z")).unwrap(),
            ms("2026-01-01T14:00:00Z")
        );
        assert!(next_cron("nope", "UTC", 0).is_err());
        assert!(next_cron("* * * * *", "Mars/Base", 0).is_err());
    }

    #[test]
    fn cron_accepts_the_same_expressions_as_before() {
        for e in [
            "*/5 0 * * MON-FRI",
            "0 0 1,15 jan-mar *",
            "0 0 L * *",
            "0 0 15W * *",
            "0 0 * * FRI#2",
            "0 0 * * 5L",
            "0 0 ? * 7",
            "@daily",
            "@midnight",
            "30 0 0 * * *",
            "0 0 0 1 1 * 2030",
        ] {
            assert!(parse_cron(e).is_ok(), "{e}");
        }
        for e in
            ["", "* * * *", "60 * * * *", "0 24 * * *", "0 0 32 * *", "0 0 * * L", "5-1 * * * *", "@reboot"]
        {
            assert!(parse_cron(e).is_err(), "{e}");
        }
        assert!(next_cron("0 0 31 2 *", "UTC", 0).is_err());
        // A restricted day of month and day of week are alternatives: Friday the 2nd, then the 13th.
        let after = next_cron("0 0 13 * FRI", "UTC", ms("2026-01-01T00:00:00Z")).unwrap();
        assert_eq!(after, ms("2026-01-02T00:00:00Z"));
        assert_eq!(
            next_cron("0 0 13 * FRI", "UTC", ms("2026-01-09T00:00:00Z")).unwrap(),
            ms("2026-01-13T00:00:00Z")
        );
    }

    #[test]
    fn cron_handles_skipped_and_repeated_hours() {
        let next = |e: &str, tz: &str, after: &str| next_cron(e, tz, ms(after)).unwrap();
        // Warsaw skips 02:00 to 03:00 on 2026-03-29. A daily job runs right after, an interval goes on.
        let gap = "2026-03-29T01:59:00+01:00";
        assert_eq!(next("30 2 * * *", "Europe/Warsaw", gap), ms("2026-03-29T03:00:00+02:00"));
        assert_eq!(next("*/30 * * * *", "Europe/Warsaw", gap), ms("2026-03-29T03:00:00+02:00"));
        assert_eq!(next("*/30 2 * * *", "Europe/Warsaw", gap), ms("2026-03-30T02:00:00+02:00"));
        // It repeats 02:00 to 03:00 on 2026-10-25. A daily job runs once, an interval in both hours.
        let first = "2026-10-25T02:30:00+02:00";
        assert_eq!(next("30 2 * * *", "Europe/Warsaw", "2026-10-25T00:00:00+02:00"), ms(first));
        assert_eq!(next("30 2 * * *", "Europe/Warsaw", first), ms("2026-10-26T02:30:00+01:00"));
        assert_eq!(next("30 * * * *", "Europe/Warsaw", first), ms("2026-10-25T02:30:00+01:00"));
        // Lord Howe Island moves its clocks by half an hour.
        assert_eq!(
            next("15 2 * * *", "Australia/Lord_Howe", "2026-10-04T01:59:00+10:30"),
            ms("2026-10-04T02:30:00+11:00")
        );
    }

    #[test]
    fn days_start_at_the_first_moment_that_exists() {
        // Cairo skips midnight in spring and repeats 23:00 in autumn.
        assert_eq!(day_start(ms("2026-04-24T12:00:00Z"), "Africa/Cairo").0, ms("2026-04-24T01:00:00+03:00"));
        // Havana repeats midnight in autumn: the day starts at the first one.
        assert_eq!(
            day_start(ms("2025-11-02T12:00:00Z"), "America/Havana").0,
            ms("2025-11-02T00:00:00-04:00")
        );
        // Recurring maintenance in the skipped hour moves behind it; in the repeated one it takes the first.
        let next = |s: &str| next_occurrence(ms(s), "daily", "Europe/Warsaw", 1).unwrap();
        assert_eq!(next("2026-03-28T02:30:00+01:00"), ms("2026-03-29T03:30:00+02:00"));
        assert_eq!(next("2026-10-24T02:30:00+02:00"), ms("2026-10-25T02:30:00+02:00"));
    }

    #[test]
    fn bad_zones_and_extreme_timestamps_do_not_panic() {
        assert_eq!(timezone("").unwrap(), TimeZone::UTC);
        assert!(timezone("europe/warsaw").is_err());
        assert_eq!(day_start(0, "Mars/Base"), day_start(0, "UTC"));
        for ms in [i64::MIN, i64::MAX, 253_402_300_799_999, -62_135_596_800_000, -377_705_116_800_000] {
            for tz in ["UTC", "Pacific/Kiritimati", "America/Adak"] {
                _ = next_cron("0 0 * * *", tz, ms);
                _ = in_windows(&w(&[1], "09:00", "17:00"), tz, ms);
                last_days(3, ms, tz);
                for r in ["daily", "weekly", "monthly"] {
                    _ = next_occurrence(ms, r, tz, 31);
                }
            }
        }
    }

    #[test]
    fn recurrence_keeps_wall_time_across_dst() {
        // Clocks go forward in Warsaw on 2026-03-29.
        let next = next_occurrence(ms("2026-03-28T03:00:00+01:00"), "daily", "Europe/Warsaw", 1).unwrap();
        assert_eq!(next, ms("2026-03-29T03:00:00+02:00"));
        assert_eq!(
            next_occurrence(ms("2026-01-31T00:00:00Z"), "monthly", "UTC", 31),
            Some(ms("2026-02-28T00:00:00Z"))
        );
        // The shorter month does not move later occurrences.
        assert_eq!(
            next_occurrence(ms("2026-02-28T00:00:00Z"), "monthly", "UTC", 31),
            Some(ms("2026-03-31T00:00:00Z"))
        );
        assert_eq!(next_occurrence(0, "none", "UTC", 1), None);
    }

    #[test]
    fn days_are_contiguous_even_when_clocks_change() {
        let days = last_days(5, ms("2026-03-30T12:00:00Z"), "Europe/Warsaw");
        assert_eq!(days.last().unwrap().0, "2026-03-30");
        assert!(days.windows(2).all(|p| p[0].2 == p[1].1));
        assert_eq!(days[3].2 - days[3].1, 23 * 3_600_000);
    }
}
