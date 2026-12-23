//! Calendars: weekly windows, cron expressions and recurring maintenance.

use chrono::{DateTime, Datelike, Days, Months, NaiveTime, TimeZone, Timelike, Utc};
use chrono_tz::Tz;
use monitorly_core::{Error, Millis, Result, model::ScheduleWindow};

pub const DAY_MS: Millis = 86_400_000;

pub fn timezone(name: &str) -> Result<Tz> {
    if name.is_empty() {
        return Ok(Tz::UTC);
    }
    name.parse().map_err(|_| Error::field("timezone", format!("`{name}` is not an IANA time zone")))
}

fn at(ms: Millis) -> DateTime<Utc> {
    DateTime::from_timestamp_millis(ms).unwrap_or_default()
}

fn minutes(hhmm: &str) -> Option<u32> {
    let t = NaiveTime::parse_from_str(hhmm, "%H:%M").ok()?;
    Some(t.hour() * 60 + t.minute())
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
    let local = at(now).with_timezone(&tz);
    let day = local.weekday().number_from_monday() as u8;
    let yesterday = if day == 1 { 7 } else { day - 1 };
    let minute = local.hour() * 60 + local.minute();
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
        .find_next_occurrence(&at(after).with_timezone(&tz), false)
        .map(|t| t.timestamp_millis())
        .map_err(|_| Error::field("cron", "never matches"))
}

/// Start of the occurrence that follows `starts_at`, or `None` for one-off maintenance. Local wall
/// time is kept across daylight-saving changes.
pub fn next_occurrence(starts_at: Millis, recurrence: &str, tz: &str) -> Option<Millis> {
    let tz = timezone(tz).ok()?;
    let local = at(starts_at).with_timezone(&tz);
    let next = match recurrence {
        "daily" => local.naive_local().checked_add_days(Days::new(1)),
        "weekly" => local.naive_local().checked_add_days(Days::new(7)),
        "monthly" => local.naive_local().checked_add_months(Months::new(1)),
        _ => None,
    }?;
    tz.from_local_datetime(&next)
        .earliest()
        // The time does not exist on the day clocks go forward.
        .or_else(|| tz.from_local_datetime(&(next + chrono::Duration::hours(1))).earliest())
        .map(|t| t.timestamp_millis())
}

/// Midnight in `tz` on the day containing `ms`, and the date itself.
pub fn day_start(ms: Millis, tz: &str) -> (Millis, chrono::NaiveDate) {
    let tz = timezone(tz).unwrap_or(Tz::UTC);
    let date = at(ms).with_timezone(&tz).date_naive();
    (midnight(date, tz), date)
}

fn midnight(date: chrono::NaiveDate, tz: Tz) -> Millis {
    (0..4)
        .find_map(|h| tz.from_local_datetime(&date.and_hms_opt(h, 0, 0)?).earliest())
        .map_or(0, |t| t.timestamp_millis())
}

/// The last `n` calendar days including today: `(date, start, end)`, oldest first.
pub fn last_days(n: u32, now: Millis, tz: &str) -> Vec<(String, Millis, Millis)> {
    let zone = timezone(tz).unwrap_or(Tz::UTC);
    let (_, today) = day_start(now, tz);
    (0..n)
        .rev()
        .filter_map(|i| {
            let d = today.checked_sub_days(Days::new(i.into()))?;
            let end = midnight(d.checked_add_days(Days::new(1))?, zone);
            Some((d.to_string(), midnight(d, zone), end))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(s: &str) -> Millis {
        DateTime::parse_from_rfc3339(s).unwrap().timestamp_millis()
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
    fn recurrence_keeps_wall_time_across_dst() {
        // Clocks go forward in Warsaw on 2026-03-29.
        let next = next_occurrence(ms("2026-03-28T03:00:00+01:00"), "daily", "Europe/Warsaw").unwrap();
        assert_eq!(next, ms("2026-03-29T03:00:00+02:00"));
        assert_eq!(
            next_occurrence(ms("2026-01-31T00:00:00Z"), "monthly", "UTC"),
            Some(ms("2026-02-28T00:00:00Z"))
        );
        assert_eq!(next_occurrence(0, "none", "UTC"), None);
    }

    #[test]
    fn days_are_contiguous_even_when_clocks_change() {
        let days = last_days(5, ms("2026-03-30T12:00:00Z"), "Europe/Warsaw");
        assert_eq!(days.last().unwrap().0, "2026-03-30");
        assert!(days.windows(2).all(|p| p[0].2 == p[1].1));
        assert_eq!(days[3].2 - days[3].1, 23 * 3_600_000);
    }
}
