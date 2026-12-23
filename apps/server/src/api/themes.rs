//! Themes that an organisation uses for its dashboard and its status pages.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use monitorly_core::{Error, Millis, Result, model::Page, new_id, now_ms, permission::Scope};
use monitorly_db::{Row, json, params};
use monitorly_status_pages::{schema, validate_theme};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::orgs::valid_name;
use crate::{
    auth::Org,
    http::{ApiResult, Body},
    repo,
    state::App,
};

const MOST: i64 = 100;

#[derive(Debug, Serialize)]
pub struct Theme {
    pub id: String,
    pub name: String,
    pub theme: schema::Theme,
    pub created_at: Millis,
    pub updated_at: Millis,
}

fn row(r: &Row) -> Result<Theme> {
    Ok(Theme {
        id: r.text("id")?,
        name: r.text("name")?,
        theme: r.json("body")?,
        created_at: r.int("created_at")?,
        updated_at: r.int("updated_at")?,
    })
}

pub async fn list(State(app): State<App>, org: Org) -> ApiResult<Json<Page<Theme>>> {
    org.require(Scope::StatusPagesRead)?;
    let list =
        app.db.all("SELECT * FROM themes WHERE org_id = ? ORDER BY name, id", params![&org.id], row).await?;
    Ok(Json(list.into()))
}

async fn find(app: &App, org: &str, id: &str) -> Result<Theme> {
    app.db
        .opt("SELECT * FROM themes WHERE org_id = ? AND id = ?", params![org, id], row)
        .await?
        .ok_or(Error::NotFound("theme"))
}

pub async fn show(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<Json<Theme>> {
    org.require(Scope::StatusPagesRead)?;
    Ok(Json(find(&app, &org.id, &id).await?))
}

#[derive(Deserialize)]
pub struct ThemeBody {
    name: Option<String>,
    /// Missing entries get their default, so files made by hand can be short.
    theme: Option<schema::Theme>,
}

pub async fn create(
    State(app): State<App>,
    org: Org,
    Body(b): Body<ThemeBody>,
) -> ApiResult<(StatusCode, Json<Theme>)> {
    org.require(Scope::StatusPagesWrite)?;
    let now = now_ms();
    let t = Theme {
        id: new_id("thm"),
        name: valid_name(&b.name.unwrap_or_default(), 80)?,
        theme: b.theme.ok_or_else(|| Error::field("theme", "is required"))?,
        created_at: now,
        updated_at: now,
    };
    validate_theme(&t.theme)?;
    if app.db.count("SELECT COUNT(*) AS n FROM themes WHERE org_id = ?", params![&org.id]).await? >= MOST {
        return Err(Error::Conflict(format!("an organisation can have up to {MOST} themes")).into());
    }
    app.db
        .exec(
            "INSERT INTO themes (id, org_id, name, body, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?)",
            params![&t.id, &org.id, &t.name, json(&t.theme), now, now],
        )
        .await?;
    org.audit(&app.db, "theme.created", &t.id, json!({ "name": t.name })).await?;
    app.changed(&org.id, "themes", Some(&t.id));
    Ok((StatusCode::CREATED, Json(t)))
}

/// Status pages keep the colours they were given; the dashboard follows the change.
pub async fn update(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Body(b): Body<ThemeBody>,
) -> ApiResult<Json<Theme>> {
    org.require(Scope::StatusPagesWrite)?;
    let mut t = find(&app, &org.id, &id).await?;
    if let Some(n) = b.name {
        t.name = valid_name(&n, 80)?;
    }
    if let Some(theme) = b.theme {
        validate_theme(&theme)?;
        t.theme = theme;
    }
    t.updated_at = now_ms();
    app.db
        .exec(
            "UPDATE themes SET name = ?, body = ?, updated_at = ? WHERE id = ?",
            params![&t.name, json(&t.theme), t.updated_at, &id],
        )
        .await?;
    org.audit(&app.db, "theme.updated", &id, json!({ "name": t.name })).await?;
    app.changed(&org.id, "themes", Some(&id));
    Ok(Json(t))
}

pub async fn delete(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    org.require(Scope::StatusPagesWrite)?;
    let t = find(&app, &org.id, &id).await?;
    if repo::org_settings(&app.db, &org.id).await?.dashboard_theme == id {
        return Err(Error::Conflict(
            "this theme is the default of the dashboard; choose another default first".into(),
        )
        .into());
    }
    app.db.exec("DELETE FROM themes WHERE id = ?", params![&id]).await?;
    org.audit(&app.db, "theme.deleted", &id, json!({ "name": t.name })).await?;
    app.changed(&org.id, "themes", Some(&id));
    Ok(StatusCode::NO_CONTENT)
}

/// Accepts nothing, the name of a palette that ships with the dashboard, or a theme of the organisation.
pub async fn check_default(app: &App, org: &str, choice: &str) -> Result<()> {
    let preset =
        |p: &str| (1..=40).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_lowercase() || b == b'-');
    if choice.is_empty() || choice.strip_prefix("preset:").is_some_and(preset) {
        return Ok(());
    }
    find(app, org, choice).await.map(drop).map_err(|e| match e {
        Error::NotFound(_) => Error::field("dashboard_theme", "is not a theme of this organisation"),
        e => e,
    })
}
