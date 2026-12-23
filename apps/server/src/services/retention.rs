//! Deletes expired history in small batches and records that the server is alive.

use std::time::Duration;

use monitorly_core::{Millis, Result, model::OrgSettings, now_ms};
use monitorly_db::params;
use monitorly_engine::time::DAY_MS;

use crate::{settings, state::App};

/// Read at startup to find out how long monitoring was interrupted.
pub const ALIVE: &str = "last_alive";

pub async fn run(app: App) {
    let mut minutes = 0u32;
    loop {
        if let Err(e) = settings::put(&app.db, ALIVE, &now_ms().to_string()).await {
            tracing::warn!(error = %e, "could not record the liveness timestamp");
        }
        // Not right at startup, when the database is busiest.
        if minutes % 60 == 5
            && let Err(e) = clean(&app).await
        {
            tracing::warn!(error = %e, "retention run failed");
        }
        minutes = minutes.wrapping_add(1);
        tokio::select! {
            () = tokio::time::sleep(Duration::from_secs(60)) => {}
            () = app.shutdown.cancelled() => return,
        }
    }
}

pub async fn clean(app: &App) -> Result<()> {
    let now = now_ms();
    let orgs = app
        .db
        .all("SELECT id, settings FROM orgs", vec![], |r| {
            Ok((r.text("id")?, r.json::<OrgSettings>("settings")?))
        })
        .await?;
    let before = |days: u32| now - Millis::from(days.max(1)) * DAY_MS;
    for (org, s) in orgs {
        let monitors =
            app.db.all("SELECT id FROM monitors WHERE org_id = ?", params![&org], |r| r.text("id")).await?;
        for m in monitors {
            app.db
                .exec(
                    "DELETE FROM check_results WHERE monitor_id = ? AND at < ?",
                    params![&m, before(s.raw_retention_days)],
                )
                .await?;
            for (secs, days) in [(3600i64, s.hourly_retention_days), (86_400, s.daily_retention_days)] {
                app.db
                    .exec(
                        "DELETE FROM rollups WHERE monitor_id = ? AND bucket_secs = ? AND at < ?",
                        params![&m, secs, before(days)],
                    )
                    .await?;
            }
            app.db
                .exec(
                    "DELETE FROM heartbeats WHERE monitor_id = ? AND at < ?",
                    params![&m, before(s.hourly_retention_days)],
                )
                .await?;
            app.db
                .exec(
                    "DELETE FROM status_periods WHERE monitor_id = ? AND ended_at < ?",
                    params![&m, before(s.daily_retention_days)],
                )
                .await?;
            // Lets checks and dashboard requests in between the deletions.
            tokio::task::yield_now().await;
        }
        app.db
            .exec(
                "DELETE FROM agent_metrics WHERE at < ? AND agent_id IN (SELECT id FROM agents WHERE org_id = ?)",
                params![before(s.raw_retention_days), &org],
            )
            .await?;
    }
    for (sql, days) in [
        ("DELETE FROM events WHERE at < ?", 180),
        ("DELETE FROM deliveries WHERE created_at < ? AND status <> 'pending'", 90),
        ("DELETE FROM audit_log WHERE at < ?", 730),
        ("DELETE FROM automation_runs WHERE at < ?", 90),
        ("DELETE FROM provider_incidents WHERE updated_at < ? AND state = 'resolved'", 400),
        ("DELETE FROM plugin_logs WHERE at < ?", 14),
        ("DELETE FROM sessions WHERE expires_at < ?", 0),
        ("DELETE FROM user_links WHERE expires_at < ?", 0),
        ("DELETE FROM invitations WHERE expires_at < ?", 30),
        ("DELETE FROM heartbeat_tokens WHERE expires_at < ?", 0),
        ("DELETE FROM subscribers WHERE confirmed = 0 AND created_at < ?", 7),
    ] {
        app.db.exec(sql, params![now - days * DAY_MS]).await?;
    }
    app.db.optimise().await
}
