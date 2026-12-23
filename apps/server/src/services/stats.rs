//! Uptime and response-time queries. Everything is aggregated in SQL or from the few status periods
//! in range; raw history is never loaded as a whole.

use std::collections::HashMap;

use monitorly_core::{
    Millis, Result,
    model::{MonitorStatus, SeriesPoint, UptimeStats},
    now_ms,
};
use monitorly_db::{Param, params};
use monitorly_engine::uptime::{self, Period, Uptime};

use crate::{repo, state::App};

const HOUR: Millis = 3_600_000;
const DAY: Millis = 24 * HOUR;

/// Which monitors a query covers.
#[derive(Clone, Copy)]
pub enum Scope<'a> {
    Org(&'a str),
    /// The caller has checked that these belong to the organisation.
    Monitors(&'a [String]),
}

impl Scope<'_> {
    /// Covers so many monitors that single results are too many to read for a whole day.
    fn is_wide(self) -> bool {
        match self {
            Self::Org(_) => true,
            Self::Monitors(ids) => ids.len() > 20,
        }
    }

    fn filter(self, column: &str) -> (String, Vec<Param>) {
        match self {
            Self::Org(o) => (format!("{column} IN (SELECT id FROM monitors WHERE org_id = ?)"), params![o]),
            Self::Monitors(ids) => {
                let (marks, args) = repo::in_list(ids);
                (format!("{column} IN ({marks})"), args)
            }
        }
    }
}

pub async fn periods(
    app: &App,
    scope: Scope<'_>,
    from: Millis,
    to: Millis,
) -> Result<HashMap<String, Vec<Period>>> {
    let (filter, mut args) = scope.filter("monitor_id");
    args.extend(params![to, from]);
    let rows = app
        .db
        .all(
            &format!(
                "SELECT monitor_id, status, started_at, ended_at FROM status_periods WHERE {filter} AND started_at < ? \
                 AND (ended_at IS NULL OR ended_at > ?) ORDER BY started_at"
            ),
            args,
            |r| {
                Ok((
                    r.text("monitor_id")?,
                    Period {
                        status: MonitorStatus::parse(&r.text("status")?).unwrap_or(MonitorStatus::Pending),
                        start: r.int("started_at")?,
                        end: r.opt_int("ended_at")?,
                    },
                ))
            },
        )
        .await?;
    let mut map: HashMap<String, Vec<Period>> = HashMap::new();
    for (m, p) in rows {
        map.entry(m).or_default().push(p);
    }
    Ok(map)
}

/// Where a time range is read from, and how finely.
struct Source {
    raw: bool,
    bucket_secs: i64,
    bucket_ms: Millis,
}

fn source(from: Millis, to: Millis, wide: bool) -> Source {
    let span = (to - from).max(1);
    const STEPS: &[Millis] = &[
        60_000,
        120_000,
        300_000,
        600_000,
        900_000,
        1_800_000,
        HOUR,
        2 * HOUR,
        3 * HOUR,
        6 * HOUR,
        12 * HOUR,
        DAY,
        2 * DAY,
        7 * DAY,
        14 * DAY,
        30 * DAY,
    ];
    let bucket_ms = *STEPS.iter().find(|s| span / **s <= 400).unwrap_or(&(30 * DAY));
    // Hourly rollups may be missing for old data, daily ones for the finest view.
    if span <= if wide { 6 * HOUR } else { 2 * DAY } {
        Source { raw: true, bucket_secs: 0, bucket_ms: bucket_ms.max(60_000) }
    } else if span <= 100 * DAY {
        Source { raw: false, bucket_secs: 3600, bucket_ms: bucket_ms.max(HOUR) }
    } else {
        Source { raw: false, bucket_secs: 86_400, bucket_ms: bucket_ms.max(DAY) }
    }
}

fn select(app: &App, s: &Source, group: Option<&str>) -> String {
    let d = app.db.dialect();
    let (checks, failures, avg, min, max, table) = if s.raw {
        (
            d.int("COUNT(*)"),
            d.int("SUM(CASE WHEN status = 2 THEN 1 ELSE 0 END)"),
            "AVG(latency_ms)",
            "MIN(latency_ms)",
            "MAX(latency_ms)",
            "check_results",
        )
    } else {
        (
            d.int("SUM(checks)"),
            d.int("SUM(failures)"),
            "SUM(sum_ms) / NULLIF(SUM(measured), 0)",
            "MIN(min_ms)",
            "MAX(max_ms)",
            "rollups",
        )
    };
    let key = group.map(|g| format!("{g} AS bucket_key, ")).unwrap_or_default();
    format!(
        "SELECT {key}{checks} AS checks, {failures} AS failures, {avg} AS avg_ms, {min} AS min_ms, {max} AS max_ms FROM {table}"
    )
}

pub async fn series(
    app: &App,
    scope: Scope<'_>,
    from: Millis,
    to: Millis,
    location: Option<&str>,
) -> Result<(Millis, Vec<SeriesPoint>)> {
    let s = source(from, to, scope.is_wide());
    let bucket = app.db.dialect().bucket("at", s.bucket_ms);
    let (filter, mut args) = scope.filter("monitor_id");
    let mut sql = format!("{} WHERE {filter} AND at >= ? AND at < ?", select(app, &s, Some(&bucket)));
    args.extend(params![from - from.rem_euclid(if s.raw { 1 } else { s.bucket_secs * 1000 }), to]);
    if !s.raw {
        sql.push_str(" AND bucket_secs = ?");
        args.push(s.bucket_secs.into());
    }
    if let Some(l) = location {
        sql.push_str(" AND location = ?");
        args.push(l.into());
    }
    sql.push_str(" GROUP BY bucket_key ORDER BY bucket_key");
    let points = app
        .db
        .all(&sql, args, |r| {
            Ok(SeriesPoint {
                at: r.int("bucket_key")?,
                checks: r.int("checks")?,
                failures: r.int("failures")?,
                avg_ms: r.opt_float("avg_ms")?,
                min_ms: r.opt_float("min_ms")?,
                max_ms: r.opt_float("max_ms")?,
            })
        })
        .await?;
    Ok((s.bucket_ms, points))
}

/// Totals grouped by a column (`monitor_id` or `location`).
pub async fn totals(
    app: &App,
    scope: Scope<'_>,
    from: Millis,
    to: Millis,
    group: &'static str,
) -> Result<HashMap<String, UptimeStats>> {
    let s = source(from, to, scope.is_wide());
    let (filter, mut args) = scope.filter("monitor_id");
    let mut sql = format!("{} WHERE {filter} AND at >= ? AND at < ?", select(app, &s, Some(group)));
    args.extend(params![from - from.rem_euclid(if s.raw { 1 } else { s.bucket_secs * 1000 }), to]);
    if !s.raw {
        sql.push_str(" AND bucket_secs = ?");
        args.push(s.bucket_secs.into());
    }
    sql.push_str(" GROUP BY bucket_key");
    let rows = app
        .db
        .all(&sql, args, |r| {
            Ok((
                r.text("bucket_key")?,
                UptimeStats {
                    from,
                    to,
                    checks: r.int("checks")?,
                    failures: r.int("failures")?,
                    avg_ms: r.opt_float("avg_ms")?,
                    min_ms: r.opt_float("min_ms")?,
                    max_ms: r.opt_float("max_ms")?,
                    ..Default::default()
                },
            ))
        })
        .await?;
    Ok(rows.into_iter().collect())
}

fn fill(stats: &mut UptimeStats, u: &Uptime) {
    stats.uptime_pct = u.percent();
    stats.downtime_ms = u.downtime_ms;
    stats.outages = u.outages;
}

/// Uptime and latency per monitor.
pub async fn per_monitor(
    app: &App,
    scope: Scope<'_>,
    from: Millis,
    to: Millis,
) -> Result<HashMap<String, UptimeStats>> {
    let now = now_ms();
    let mut map = totals(app, scope, from, to, "monitor_id").await?;
    for (id, ps) in periods(app, scope, from, to).await? {
        let s = map.entry(id).or_insert_with(|| UptimeStats { from, to, ..Default::default() });
        fill(s, &uptime::measure(&ps, from, to, now));
    }
    Ok(map)
}

/// Combines monitors: uptime is weighted by observed time, latency by number of checks.
pub async fn combined(app: &App, scope: Scope<'_>, from: Millis, to: Millis) -> Result<UptimeStats> {
    let now = now_ms();
    let mut total = Uptime::default();
    for ps in periods(app, scope, from, to).await?.values() {
        total.add(&uptime::measure(ps, from, to, now));
    }
    let mut out = UptimeStats { from, to, ..Default::default() };
    let (mut weighted, mut weight) = (0.0, 0.0);
    for s in totals(app, scope, from, to, "monitor_id").await?.values() {
        out.checks += s.checks;
        out.failures += s.failures;
        if let Some(a) = s.avg_ms {
            let n = (s.checks - s.failures).max(1) as f64;
            weighted += a * n;
            weight += n;
        }
        out.min_ms = [out.min_ms, s.min_ms].into_iter().flatten().reduce(f64::min);
        out.max_ms = [out.max_ms, s.max_ms].into_iter().flatten().reduce(f64::max);
    }
    out.avg_ms = (weight > 0.0).then(|| weighted / weight);
    fill(&mut out, &total);
    Ok(out)
}

/// Uptime percentage per slice of time, oldest first.
pub fn bars(periods: &[Period], slices: impl Iterator<Item = (Millis, Millis)>, now: Millis) -> Vec<Uptime> {
    slices.map(|(from, to)| uptime::measure(periods, from, to, now)).collect()
}
