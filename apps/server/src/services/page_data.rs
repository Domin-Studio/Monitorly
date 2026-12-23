//! Collects the live data a status page layout asks for.

use std::{collections::BTreeMap, time::Duration};

use monitorly_core::{Millis, Result, model::MaintenanceStatus, now_ms};
use monitorly_db::params;
use monitorly_engine::{time, uptime};
use monitorly_status_pages::{
    data::{
        DayUptime, LatencyPoint, PageData, PublicAnnouncement, PublicIncident, PublicMaintenance,
        PublicMonitor, PublicUpdate,
    },
    data_needs, referenced_monitors, referenced_providers,
    schema::{BlockKind, Layout},
};
use serde_json::json;

use super::{incidents, maintenance, providers, stats};
use crate::{repo, state::App};

const DAY: Millis = 86_400_000;

/// `page_id` selects incidents and maintenance assigned to the page; the editor preview passes it too.
pub async fn build(app: &App, org: &str, page_id: Option<&str>, layout: &Layout) -> Result<PageData> {
    let now = now_ms();
    let needs = data_needs(layout);
    // Only monitors of this organisation: a layout with a foreign ID simply shows nothing for it.
    let ids: Vec<String> = referenced_monitors(layout).into_iter().collect();
    let (marks, mut args) = repo::in_list(&ids);
    args.insert(0, org.into());
    let monitors = app
        .db
        .all(&format!("SELECT * FROM monitors WHERE org_id = ? AND id IN ({marks})"), args, repo::monitor_row)
        .await?;
    let ids: Vec<String> = monitors.iter().map(|m| m.id.clone()).collect();
    let scope = stats::Scope::Monitors(&ids);
    let longest = needs.uptime_periods.iter().copied().max().unwrap_or(0).max(needs.max_days);
    let periods = if longest > 0 {
        stats::periods(app, scope, now - (Millis::from(longest) + 1) * DAY, now).await?
    } else {
        Default::default()
    };
    let days = time::last_days(needs.max_days.into(), now, &layout.settings.timezone);
    let mut out = PageData { generated_at: now, ..Default::default() };
    for m in monitors {
        let empty = vec![];
        let ps = periods.get(&m.id).unwrap_or(&empty);
        let latency = if needs.latency_hours > 0 && charted(layout, &m.id) {
            let from = now - Millis::from(needs.latency_hours) * 3_600_000;
            let (_, points) =
                stats::series(app, stats::Scope::Monitors(std::slice::from_ref(&m.id)), from, now, None)
                    .await?;
            points.into_iter().map(|p| LatencyPoint { at: p.at, avg_ms: p.avg_ms }).collect()
        } else {
            vec![]
        };
        let bars = stats::bars(ps, days.iter().map(|d| (d.1, d.2)), now);
        out.monitors.insert(
            m.id.clone(),
            PublicMonitor {
                status: app.engine.status(&m.id).await.map_or(m.status, |s| s.0),
                latency_ms: m.last_latency_ms,
                days: days
                    .iter()
                    .zip(bars)
                    .map(|(d, u)| DayUptime {
                        date: d.0.clone(),
                        uptime_pct: u.percent(),
                        downtime_ms: u.downtime_ms,
                    })
                    .collect(),
                uptime: needs
                    .uptime_periods
                    .iter()
                    .map(|p| (*p, uptime::measure(ps, now - Millis::from(*p) * DAY, now, now).percent()))
                    .collect::<BTreeMap<_, _>>(),
                latency,
                name: m.name,
                id: m.id,
            },
        );
    }
    let since = now - Millis::from(needs.history_days.max(1)) * DAY;
    if let Some(page) = page_id {
        let mark = format!("%\"{page}\"%");
        let list = incidents::query(
            app,
            "WHERE org_id = ? AND page_ids LIKE ? AND (resolved_at IS NULL OR resolved_at > ?) ORDER BY started_at DESC LIMIT 200",
            params![org, &mark, since],
        )
        .await?;
        out.incidents = list
            .into_iter()
            .map(|i| PublicIncident {
                id: i.id,
                title: i.title,
                status: i.status.as_str().into(),
                severity: i.severity.as_str().into(),
                started_at: i.started_at,
                resolved_at: i.resolved_at,
                monitors: i.monitor_ids,
                updates: i
                    .updates
                    .into_iter()
                    .filter(|u| u.public)
                    .map(|u| PublicUpdate { status: u.status.as_str().into(), message: u.message, at: u.at })
                    .collect(),
            })
            .collect();
        let list = maintenance::query(
            app,
            "WHERE org_id = ? AND page_ids LIKE ? AND ends_at > ? ORDER BY starts_at LIMIT 100",
            params![org, &mark, since],
        )
        .await?;
        out.maintenance = list
            .into_iter()
            .filter(|m| m.status != MaintenanceStatus::Cancelled)
            .map(|m| PublicMaintenance {
                id: m.id,
                title: m.title,
                description: m.description,
                status: m.status.as_str().into(),
                starts_at: m.starts_at,
                ends_at: m.ends_at,
                monitors: m.monitor_ids,
            })
            .collect();
    }
    let wanted: Vec<String> = referenced_providers(layout).into_iter().collect();
    if !wanted.is_empty() {
        let sources = providers::sources(app, Some(org)).await?;
        // Restricts custom feeds to the organisation that owns them.
        let visible: Vec<String> = wanted.into_iter().filter(|p| sources.contains_key(p)).collect();
        let (marks, mut args) = repo::in_list(&visible);
        args.push(since.into());
        out.announcements = app
            .db
            .all(
                &format!(
                    "SELECT body FROM provider_incidents WHERE provider_id IN ({marks}) AND (state <> 'resolved' OR updated_at > ?) \
                     ORDER BY starts_at DESC LIMIT 100"
                ),
                args,
                providers::incident_row,
            )
            .await?
            .into_iter()
            .map(|i| PublicAnnouncement {
                provider: sources.get(&i.provider_id).map(|s| s.name.clone()).unwrap_or_default(),
                provider_id: i.provider_id,
                kind: i.kind,
                title: i.title,
                state: i.state,
                url: i.url,
                starts_at: i.starts_at,
                ends_at: i.ends_at,
            })
            .collect();
    }
    let blocks = layout.sections.iter().flat_map(|s| &s.columns).flat_map(|c| &c.blocks);
    let plugins = blocks.filter_map(|b| match &b.kind {
        BlockKind::Plugin { plugin_id, component, config } => {
            Some((b.id.clone(), plugin_id, component, config))
        }
        _ => None,
    });
    let calls = plugins.map(|(id, plugin, component, config)| async move {
        let input = json!({ "component": component, "org_id": org, "config": config });
        let v = app.plugins.call(plugin, "status.render", input, Duration::from_secs(5)).await.ok()?;
        Some((id, v))
    });
    out.plugin_blocks = futures_util::future::join_all(calls).await.into_iter().flatten().collect();
    Ok(out)
}

fn charted(layout: &Layout, monitor: &str) -> bool {
    layout
        .sections
        .iter()
        .flat_map(|s| &s.columns)
        .flat_map(|c| &c.blocks)
        .any(|b| matches!(&b.kind, BlockKind::ResponseChart { monitors, .. } if monitors.iter().any(|m| m == monitor)))
}
