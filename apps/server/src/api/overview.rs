//! Overview, event feed, analytics and exports.

use std::collections::{BTreeMap, HashMap};

use axum::{
    Json,
    body::{Body as HttpBody, Bytes},
    extract::State,
    http::header,
    response::{IntoResponse, Response},
};
use futures_util::StreamExt;
use monitorly_core::{
    Error, Millis, Result,
    event::Event,
    model::{MonitorStatus, Page, ProviderIncident, UptimeStats},
    now_ms,
    permission::Scope,
};
use monitorly_db::params;
use monitorly_engine::time;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::{agents, incidents, monitors::result_row};
use crate::{
    auth::Org,
    http::{ApiResult, Paging, Query},
    repo,
    services::{providers, stats},
    state::App,
};

const HOUR: Millis = 3_600_000;
const DAY: Millis = 24 * HOUR;

pub async fn overview(State(app): State<App>, org: Org) -> ApiResult<Json<Value>> {
    org.require(Scope::MonitorsRead)?;
    let now = now_ms();
    let scope = stats::Scope::Org(&org.id);
    let list = app
        .db
        .all("SELECT * FROM monitors WHERE org_id = ? ORDER BY name", params![&org.id], repo::monitor_row)
        .await?;
    let mut counts: BTreeMap<&str, i64> =
        ["total", "up", "down", "degraded", "pending", "maintenance", "paused"]
            .into_iter()
            .map(|k| (k, 0))
            .collect();
    counts.insert("total", list.len() as i64);
    let periods = stats::periods(&app, scope, now - DAY, now).await?;
    // Aligned to full hours, the last bar being the current one.
    let start = now - now.rem_euclid(HOUR) - 23 * HOUR;
    let mut rows = Vec::with_capacity(list.len());
    for m in &list {
        let status = app.engine.status(&m.id).map_or(m.status, |s| s.0);
        *counts.entry(status.as_str()).or_default() += 1;
        let bars: Vec<Option<f64>> = match periods.get(&m.id) {
            Some(ps) => {
                let hours = (0..24).map(|i| (start + i * HOUR, (start + (i + 1) * HOUR).min(now)));
                stats::bars(ps, hours, now).iter().map(|u| u.percent()).collect()
            }
            None => vec![None; 24],
        };
        rows.push(json!({ "id": m.id, "name": m.name, "status": status, "latency_ms": m.last_latency_ms, "bars": bars }));
    }
    let day = stats::combined(&app, scope, now - DAY, now).await?;
    let month = stats::combined(&app, scope, now - 30 * DAY, now).await?;
    let (_, response) = stats::series(&app, scope, now - DAY, now, None).await?;
    // A token may be limited to monitors; it gets the rest of the page empty.
    let incidents =
        if org.allows(Scope::IncidentsRead) { incidents::active(&app, &org.id).await? } else { vec![] };
    let agents =
        if org.allows(Scope::AgentsRead) { agents::query(&app, &org.id, None).await? } else { vec![] };
    let announcements =
        if org.allows(Scope::ProvidersRead) { announcements(&app, &org.id).await? } else { vec![] };
    Ok(Json(json!({
        "counts": counts,
        "uptime_24h": day.uptime_pct,
        "uptime_30d": month.uptime_pct,
        "active_incidents": incidents,
        "events": events_page(&app, &org.id, None, None, &Paging { cursor: None, limit: Some(20) }).await?.data,
        "response": response,
        "agents": agents,
        "announcements": announcements,
        "monitors": rows,
    })))
}

/// Active and upcoming announcements of subscribed or linked providers.
async fn announcements(app: &App, org: &str) -> Result<Vec<ProviderIncident>> {
    let subscribed = app
        .db
        .all("SELECT provider_id FROM provider_subscriptions WHERE org_id = ?", params![org], |r| {
            r.text("provider_id")
        })
        .await?;
    if subscribed.is_empty() {
        return Ok(vec![]);
    }
    let (marks, mut args) = repo::in_list(&subscribed);
    args.push((now_ms() + 14 * DAY).into());
    app.db
        .all(
            &format!(
                "SELECT body FROM provider_incidents WHERE provider_id IN ({marks}) AND state <> 'resolved' AND starts_at < ? \
                 ORDER BY starts_at DESC LIMIT 20"
            ),
            args,
            providers::incident_row,
        )
        .await
}

async fn events_page(
    app: &App,
    org: &str,
    kind: Option<&str>,
    monitor: Option<&str>,
    paging: &Paging,
) -> Result<Page<Event>> {
    let (mut sql, mut args) = ("SELECT body FROM events WHERE org_id = ?".to_owned(), params![org]);
    for (clause, value) in
        [("kind = ?", kind), ("monitor_id = ?", monitor), ("id < ?", paging.cursor.as_deref())]
    {
        if let Some(v) = value.filter(|v| !v.is_empty()) {
            sql.push_str(&format!(" AND {clause}"));
            args.push(v.into());
        }
    }
    sql.push_str(" ORDER BY id DESC LIMIT ?");
    args.push((paging.limit() + 1).into());
    let rows = app.db.all(&sql, args, |r| r.json::<Event>("body")).await?;
    Ok(paging.page(rows, |e| e.id.clone()))
}

#[derive(Deserialize)]
pub struct EventFilter {
    kind: Option<String>,
    monitor: Option<String>,
    cursor: Option<String>,
    limit: Option<u32>,
}

pub async fn events(
    State(app): State<App>,
    org: Org,
    Query(f): Query<EventFilter>,
) -> ApiResult<Json<Page<Event>>> {
    org.require(Scope::MonitorsRead)?;
    let paging = Paging { cursor: f.cursor, limit: f.limit };
    Ok(Json(events_page(&app, &org.id, f.kind.as_deref(), f.monitor.as_deref(), &paging).await?))
}

#[derive(Deserialize)]
pub struct Range {
    from: Option<Millis>,
    to: Option<Millis>,
    monitor: Option<String>,
    group: Option<String>,
    format: Option<String>,
    dataset: Option<String>,
}

impl Range {
    fn bounds(&self) -> Result<(Millis, Millis)> {
        let to = self.to.unwrap_or_else(now_ms).clamp(0, now_ms());
        let from = self.from.unwrap_or(to - 30 * DAY);
        if from >= to || to.checked_sub(from).is_none_or(|span| span > 11 * 366 * DAY) {
            return Err(Error::field("from", "must be before `to` and at most ten years earlier"));
        }
        Ok((from, to))
    }

    /// `(id, name)` of the selected monitors.
    async fn monitors(&self, app: &App, org: &str) -> Result<Vec<(String, String)>> {
        let (mut sql, mut args) = ("SELECT id, name FROM monitors WHERE org_id = ?".to_owned(), params![org]);
        for (clause, value) in [("id = ?", &self.monitor), ("group_id = ?", &self.group)] {
            if let Some(v) = value.as_ref().filter(|v| !v.is_empty()) {
                sql.push_str(&format!(" AND {clause}"));
                args.push(v.into());
            }
        }
        sql.push_str(" ORDER BY name");
        app.db.all(&sql, args, |r| Ok((r.text("id")?, r.text("name")?))).await
    }
}

struct Outage {
    monitor: String,
    status: MonitorStatus,
    start: Millis,
    end: Option<Millis>,
    reason: String,
    failure: Option<String>,
    provider: Option<String>,
}

async fn outages(app: &App, ids: &[String], from: Millis, to: Millis) -> Result<Vec<Outage>> {
    let mut out = vec![];
    for chunk in ids.chunks(500) {
        let (marks, mut args) = repo::in_list(chunk);
        args.extend(params![to, from]);
        out.extend(
            app.db
                .all(
                    &format!(
                        "SELECT * FROM status_periods WHERE monitor_id IN ({marks}) AND status = 'down' AND started_at < ? \
                         AND (ended_at IS NULL OR ended_at > ?) ORDER BY started_at"
                    ),
                    args,
                    |r| {
                        Ok(Outage {
                            monitor: r.text("monitor_id")?,
                            status: MonitorStatus::Down,
                            start: r.int("started_at")?,
                            end: r.opt_int("ended_at")?,
                            reason: r.text("reason")?,
                            failure: r.opt_text("failure")?,
                            provider: r.opt_text("provider_incident_id")?,
                        })
                    },
                )
                .await?,
        );
    }
    Ok(out)
}

pub async fn analytics(State(app): State<App>, org: Org, Query(q): Query<Range>) -> ApiResult<Json<Value>> {
    org.require(Scope::AnalyticsRead)?;
    let (from, to) = q.bounds()?;
    let monitors = q.monitors(&app, &org.id).await?;
    let ids: Vec<String> = monitors.iter().map(|m| m.0.clone()).collect();
    let whole = q.monitor.is_none() && q.group.is_none();
    let scope = if whole { stats::Scope::Org(&org.id) } else { stats::Scope::Monitors(&ids) };
    let now = now_ms();
    let down = outages(&app, &ids, from, to).await?;
    let repaired: Vec<Millis> = down
        .iter()
        .filter(|o| o.start >= from)
        .filter_map(|o| o.end.filter(|e| *e <= to).map(|e| e - o.start))
        .collect();
    let mttr = (!repaired.is_empty()).then(|| repaired.iter().sum::<i64>() / repaired.len() as i64);
    let mut provider_downtime: HashMap<&str, Millis> = HashMap::new();
    let mut kinds: BTreeMap<&str, i64> = BTreeMap::new();
    for o in &down {
        if o.provider.is_some() {
            let span = o.end.unwrap_or(now).min(to) - o.start.max(from);
            *provider_downtime.entry(&o.monitor).or_default() += span.max(0);
        }
        *kinds.entry(o.failure.as_deref().unwrap_or("internal")).or_default() += 1;
    }
    let mut per = stats::per_monitor(&app, scope, from, to).await?;
    let rows: Vec<Value> = monitors
        .iter()
        .map(|(id, name)| {
            let s = per.remove(id).unwrap_or(UptimeStats { from, to, ..Default::default() });
            json!({ "monitor_id": id, "name": name, "stats": s, "provider_downtime_ms": provider_downtime.get(id.as_str()).unwrap_or(&0) })
        })
        .collect();
    let mut locations: Vec<Value> = stats::totals(&app, scope, from, to, "location")
        .await?
        .into_iter()
        .map(|(l, mut s)| {
            // Status periods exist per monitor only, so a location's figure is its share of good checks.
            s.uptime_pct = (s.checks > 0).then(|| 100.0 * (s.checks - s.failures) as f64 / s.checks as f64);
            json!({ "location": l, "name": app.agents.name(&l), "stats": s })
        })
        .collect();
    locations.sort_by_key(|l| l["name"].as_str().unwrap_or_default().to_owned());
    let tz = &org.auth.user.timezone;
    let mut by_day: BTreeMap<String, i64> = BTreeMap::new();
    let span = ((to - from) / DAY + 1).clamp(1, 400) as u32;
    if span < 400 {
        by_day.extend(time::last_days(span, to, tz).into_iter().map(|d| (d.0, 0)));
    }
    let started = app
        .db
        .all(
            "SELECT started_at, monitor_ids FROM incidents WHERE org_id = ? AND started_at >= ? AND started_at < ?",
            params![&org.id, from, to],
            |r| Ok((r.int("started_at")?, r.json::<Vec<String>>("monitor_ids")?)),
        )
        .await?;
    for (at, about) in started {
        if whole || about.iter().any(|m| ids.contains(m)) {
            *by_day.entry(time::day_start(at, tz).1.to_string()).or_default() += 1;
        }
    }
    let (_, series) = stats::series(&app, scope, from, to, None).await?;
    let mut kinds: Vec<_> = kinds.into_iter().collect();
    kinds.sort_by_key(|k| std::cmp::Reverse(k.1));
    Ok(Json(json!({
        "total": stats::combined(&app, scope, from, to).await?,
        "previous": stats::combined(&app, scope, from - (to - from), from).await?,
        "mttr_ms": mttr,
        "series": series,
        "monitors": rows,
        "locations": locations,
        "incidents_by_day": by_day.iter().map(|(d, n)| json!({ "date": d, "count": n })).collect::<Vec<_>>(),
        "failures_by_kind": kinds.iter().map(|(k, n)| json!({ "kind": k, "count": n })).collect::<Vec<_>>(),
    })))
}

/// Writes rows to the response while they are read, so an export of any size needs little memory.
struct Export {
    csv: bool,
    first: bool,
    tx: mpsc::Sender<Result<Bytes, std::io::Error>>,
}

/// Spreadsheet programs run cells that start with these characters as formulas.
fn cell(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) if s.starts_with(['=', '+', '-', '@', '\t', '\r']) => format!("'{s}"),
        Value::String(s) => s.clone(),
        v => v.to_string(),
    }
}

impl Export {
    async fn row(&mut self, row: &[(&str, Value)]) -> Result<()> {
        let mut out = Vec::new();
        if self.csv {
            let mut w = csv::Writer::from_writer(&mut out);
            let written = (|| {
                if self.first {
                    w.write_record(row.iter().map(|c| c.0))?;
                }
                w.write_record(row.iter().map(|c| cell(&c.1)))?;
                w.flush()
            })();
            drop(w);
            written.map_err(|e: std::io::Error| Error::Internal(e.to_string()))?;
        } else {
            out.extend_from_slice(if self.first { b"[\n" } else { b",\n" });
            let object: serde_json::Map<String, Value> =
                row.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect();
            out.extend_from_slice(Value::Object(object).to_string().as_bytes());
        }
        self.first = false;
        self.send(out).await
    }

    async fn finish(mut self) -> Result<()> {
        if self.csv {
            return Ok(());
        }
        let end: &[u8] = if self.first { b"[]\n" } else { b"\n]\n" };
        self.first = false;
        self.send(end.to_vec()).await
    }

    async fn send(&self, bytes: Vec<u8>) -> Result<()> {
        self.tx
            .send(Ok(bytes.into()))
            .await
            .map_err(|_| Error::Unavailable("the download was cancelled".into()))
    }
}

pub async fn export(State(app): State<App>, org: Org, Query(q): Query<Range>) -> ApiResult<Response> {
    org.require(Scope::AnalyticsRead)?;
    app.limiter.check(&format!("export:{}", org.id), 20, std::time::Duration::from_secs(300))?;
    let (from, to) = q.bounds()?;
    let csv = match q.format.as_deref() {
        None | Some("csv") => true,
        Some("json") => false,
        _ => return Err(Error::field("format", "must be csv or json").into()),
    };
    let dataset = q.dataset.clone().unwrap_or_else(|| "summary".into());
    if !["summary", "series", "outages", "results"].contains(&dataset.as_str()) {
        return Err(Error::field("dataset", "must be summary, series, outages or results").into());
    }
    let monitors = q.monitors(&app, &org.id).await?;
    org.audit(&app.db, "analytics.exported", &dataset, json!({ "from": from, "to": to })).await?;
    let (tx, rx) = mpsc::channel(32);
    let failed = tx.clone();
    let name = format!("monitorly-{dataset}.{}", if csv { "csv" } else { "json" });
    tokio::spawn(async move {
        let out = Export { csv, first: true, tx };
        if let Err(e) = write_export(&app, &monitors, &dataset, from, to, out).await {
            // Aborts the transfer, so a truncated file is not mistaken for a complete one.
            let _ = failed.send(Err(std::io::Error::other(e.to_string()))).await;
        }
    });
    let stream = futures_util::stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|i| (i, rx)) })
        // The compression layer polls once more after the end.
        .fuse();
    Ok((
        [
            (
                header::CONTENT_TYPE,
                if csv { "text/csv; charset=utf-8" } else { "application/json" }.to_owned(),
            ),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\"")),
        ],
        HttpBody::from_stream(stream),
    )
        .into_response())
}

fn iso(ms: Millis) -> Value {
    monitorly_core::time::utc(ms).map(|d| d.strftime("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()).into()
}

async fn write_export(
    app: &App,
    monitors: &[(String, String)],
    dataset: &str,
    from: Millis,
    to: Millis,
    mut out: Export,
) -> Result<()> {
    let ids: Vec<String> = monitors.iter().map(|m| m.0.clone()).collect();
    match dataset {
        "summary" => {
            let mut per = stats::per_monitor(app, stats::Scope::Monitors(&ids), from, to).await?;
            for (id, name) in monitors {
                let s = per.remove(id).unwrap_or_default();
                out.row(&[
                    ("monitor_id", json!(id)),
                    ("monitor", json!(name)),
                    ("from", iso(from)),
                    ("to", iso(to)),
                    ("uptime_pct", json!(s.uptime_pct)),
                    ("downtime_ms", json!(s.downtime_ms)),
                    ("outages", json!(s.outages)),
                    ("checks", json!(s.checks)),
                    ("failures", json!(s.failures)),
                    ("avg_ms", json!(s.avg_ms)),
                    ("min_ms", json!(s.min_ms)),
                    ("max_ms", json!(s.max_ms)),
                ])
                .await?;
            }
        }
        "series" => {
            for (id, name) in monitors {
                let (bucket, points) =
                    stats::series(app, stats::Scope::Monitors(std::slice::from_ref(id)), from, to, None)
                        .await?;
                for p in points {
                    out.row(&[
                        ("monitor_id", json!(id)),
                        ("monitor", json!(name)),
                        ("at", iso(p.at)),
                        ("bucket_ms", json!(bucket)),
                        ("checks", json!(p.checks)),
                        ("failures", json!(p.failures)),
                        ("avg_ms", json!(p.avg_ms)),
                        ("min_ms", json!(p.min_ms)),
                        ("max_ms", json!(p.max_ms)),
                    ])
                    .await?;
                }
            }
        }
        "outages" => {
            let names: HashMap<&str, &str> = monitors.iter().map(|m| (m.0.as_str(), m.1.as_str())).collect();
            for o in outages(app, &ids, from, to).await? {
                out.row(&[
                    ("monitor_id", json!(o.monitor)),
                    ("monitor", json!(names.get(o.monitor.as_str()))),
                    ("status", json!(o.status)),
                    ("started_at", iso(o.start)),
                    ("ended_at", o.end.map_or(Value::Null, iso)),
                    ("duration_ms", json!(o.end.map(|e| e - o.start))),
                    ("failure", json!(o.failure)),
                    ("reason", json!(o.reason)),
                    ("provider_incident_id", json!(o.provider)),
                ])
                .await?;
            }
        }
        _ => {
            for (id, name) in monitors {
                let (mut at, mut location) = (from, String::new());
                loop {
                    let rows = app
                        .db
                        .all(
                            "SELECT * FROM check_results WHERE monitor_id = ? AND at < ? AND (at > ? OR (at = ? AND location > ?)) \
                             ORDER BY at, location LIMIT 1000",
                            params![id, to, at, at, &location],
                            result_row,
                        )
                        .await?;
                    let Some(last) = rows.last() else { break };
                    (at, location) = (last.at, last.location.clone());
                    let full = rows.len() == 1000;
                    for r in &rows {
                        out.row(&[
                            ("monitor_id", json!(id)),
                            ("monitor", json!(name)),
                            ("location", json!(app.agents.name(&r.location))),
                            ("at", iso(r.at)),
                            ("status", json!(r.status)),
                            ("latency_ms", json!(r.latency_ms)),
                            ("failure", json!(r.failure)),
                            ("message", json!(r.message)),
                        ])
                        .await?;
                    }
                    if !full {
                        break;
                    }
                }
            }
        }
    }
    out.finish().await
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn collect(csv: bool, rows: &[Vec<(&str, Value)>]) -> String {
        let (tx, mut rx) = mpsc::channel(100);
        let mut e = Export { csv, first: true, tx };
        for r in rows {
            e.row(r).await.unwrap();
        }
        e.finish().await.unwrap();
        let mut out = String::new();
        while let Some(b) = rx.recv().await {
            out.push_str(std::str::from_utf8(&b.unwrap()).unwrap());
        }
        out
    }

    #[tokio::test]
    async fn exports_are_valid_and_free_of_formulas() {
        let rows = vec![
            vec![("a", json!("=HYPERLINK(1)")), ("n", json!(-1))],
            vec![("a", json!("x,\"y\"")), ("n", Value::Null)],
        ];
        assert_eq!(collect(true, &rows).await, "a,n\n'=HYPERLINK(1),-1\n\"x,\"\"y\"\"\",\n");
        let parsed: Value = serde_json::from_str(&collect(false, &rows).await).unwrap();
        assert_eq!(parsed[1]["a"], "x,\"y\"");
        assert_eq!(collect(false, &[]).await.trim(), "[]");
    }
}
