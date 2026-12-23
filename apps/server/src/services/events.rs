//! The event pipeline: one consumer, so events about a subject are handled in order.

use std::time::Duration;

use monitorly_core::{
    Error, Result,
    event::{Event, LiveMessage},
};
use monitorly_db::{json, params};
use tokio::sync::mpsc;

use super::{automations, incidents, outbox, plugins};
use crate::state::App;

pub async fn run(app: App, mut rx: mpsc::Receiver<Event>) {
    loop {
        let event = tokio::select! {
            e = rx.recv() => e,
            () = app.shutdown.cancelled() => rx.try_recv().ok(),
        };
        let Some(event) = event else { return };
        let mut delay = Duration::from_millis(500);
        // Every step is idempotent, so an event can be replayed after a database outage.
        while let Err(e) = handle(&app, &event).await {
            if !matches!(e, Error::Unavailable(_)) || app.shutdown.is_cancelled() {
                tracing::error!(error = %e, event = %event.id, "event could not be processed");
                break;
            }
            tokio::time::sleep(delay).await;
            delay = (delay * 2).min(Duration::from_secs(15));
        }
    }
}

async fn handle(app: &App, event: &Event) -> Result<()> {
    let sql = format!(
        "INSERT INTO events (id, org_id, kind, monitor_id, at, body) VALUES (?, ?, ?, ?, ?, ?){}",
        app.db.dialect().or_ignore("id")
    );
    app.db
        .exec(
            &sql,
            params![
                &event.id,
                &event.org_id,
                event.kind.as_str(),
                event.monitor.as_ref().map(|m| m.id.clone()),
                event.at,
                json(event)
            ],
        )
        .await?;
    outbox::plan(app, event).await?;
    incidents::on_event(app, event).await?;
    app.push(&event.org_id, LiveMessage::Event { event: event.clone() });
    plugins::broadcast(app, event);
    automations::on_event(app, event).await
}
