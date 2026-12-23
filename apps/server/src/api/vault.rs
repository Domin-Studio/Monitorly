//! The credential vault. Values can be written and used, but only administrators can read them back.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use monitorly_core::{
    Error, Result,
    model::{Page, Secret},
    new_id, now_ms,
    permission::Scope,
};
use monitorly_db::{clip, params};
use monitorly_engine::template;
use serde::Deserialize;
use serde_json::{Value, json};

use super::account::confirm_password;
use crate::{
    auth::Org,
    http::{ApiResult, Body},
    services::secrets::{ENV_PREFIX, context, row},
    state::App,
};

const MAX_VALUE: usize = 64 * 1024;

pub async fn list(State(app): State<App>, org: Org) -> ApiResult<Json<Page<Secret>>> {
    org.require(Scope::SecretsRead)?;
    let list =
        app.db.all("SELECT * FROM secrets WHERE org_id = ? ORDER BY name", params![&org.id], row).await?;
    Ok(Json(list.into()))
}

async fn get(app: &App, org: &str, id: &str) -> Result<Secret> {
    app.db
        .opt("SELECT * FROM secrets WHERE org_id = ? AND id = ?", params![org, id], row)
        .await?
        .ok_or(Error::NotFound("secret"))
}

fn valid_name(name: &str) -> Result<String> {
    let n = name.trim();
    let ok = (1..=80).contains(&n.len()) && n.chars().all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c));
    if !ok {
        return Err(Error::field("name", "use up to 80 letters, digits, dots, hyphens and underscores"));
    }
    if n.starts_with("monitor.") {
        return Err(Error::field("name", "names starting with `monitor.` are reserved"));
    }
    Ok(n.to_owned())
}

fn check_value(org: &Org, source: &str, value: &str) -> Result<()> {
    if source == "env" {
        // The environment belongs to whoever runs the server, not to an organisation on it.
        org.auth.instance_admin()?;
    }
    if value.is_empty() || value.len() > MAX_VALUE {
        return Err(Error::field("value", "must have between 1 byte and 64 KiB"));
    }
    match source {
        "value" => Ok(()),
        "env"
            if value.starts_with(ENV_PREFIX)
                && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') =>
        {
            Ok(())
        }
        "env" => Err(Error::field(
            "value",
            format!("must name an environment variable starting with {ENV_PREFIX}"),
        )),
        _ => Err(Error::field("source", "must be value or env")),
    }
}

#[derive(Deserialize)]
pub struct SecretBody {
    name: Option<String>,
    description: Option<String>,
    source: Option<String>,
    value: Option<String>,
}

fn duplicate(e: Error) -> Error {
    match e {
        Error::Conflict(_) => Error::field("name", "is already in use"),
        e => e,
    }
}

pub async fn create(
    State(app): State<App>,
    org: Org,
    Body(b): Body<SecretBody>,
) -> ApiResult<(StatusCode, Json<Secret>)> {
    org.require(Scope::SecretsWrite)?;
    let name = valid_name(&b.name.unwrap_or_default())?;
    let source = b.source.unwrap_or_else(|| "value".into());
    let value = b.value.unwrap_or_default();
    check_value(&org, &source, &value)?;
    let id = new_id("sec");
    let now = now_ms();
    app.db
        .exec(
            "INSERT INTO secrets (id, org_id, name, description, source, value, version, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, 1, ?, ?)",
            params![
                &id,
                &org.id,
                &name,
                clip(&b.description.unwrap_or_default(), 500),
                source,
                app.vault.encrypt(&value, &context(&id))?,
                now,
                now
            ],
        )
        .await
        .map_err(duplicate)?;
    org.audit(&app.db, "secret.created", &id, json!({ "name": name })).await?;
    Ok((StatusCode::CREATED, Json(get(&app, &org.id, &id).await?)))
}

/// Names of everything that refers to a secret.
async fn users(app: &App, org: &str, name: &str) -> Result<Vec<String>> {
    let mut used = vec![];
    for (table, column) in [("monitors", "spec"), ("automations", "config")] {
        let rows = app
            .db
            .all(
                &format!("SELECT name, {column} AS body FROM {table} WHERE org_id = ? AND {column} LIKE ?"),
                params![org, format!("%secret:{name}%")],
                |r| Ok((r.text("name")?, r.json::<Value>("body")?)),
            )
            .await?;
        // `LIKE` treats `_` as a wildcard, so confirm.
        used.extend(rows.into_iter().filter(|(_, b)| template::secret_names(b).contains(name)).map(|r| r.0));
    }
    Ok(used)
}

async fn unused(app: &App, org: &str, name: &str, action: &str) -> Result<()> {
    let used = users(app, org, name).await?;
    if used.is_empty() {
        return Ok(());
    }
    let list = used.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
    Err(Error::Conflict(format!("cannot {action} this secret while it is used by {list}")))
}

pub async fn update(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Body(b): Body<SecretBody>,
) -> ApiResult<Json<Secret>> {
    org.require(Scope::SecretsWrite)?;
    let s = get(&app, &org.id, &id).await?;
    let name = match b.name {
        Some(n) if n != s.name => {
            if s.monitor_id.is_some() {
                return Err(
                    Error::Conflict("this secret belongs to a monitor and cannot be renamed".into()).into()
                );
            }
            unused(&app, &org.id, &s.name, "rename").await?;
            valid_name(&n)?
        }
        _ => s.name,
    };
    let source = b.source.unwrap_or_else(|| s.source.clone());
    if source != s.source && b.value.is_none() {
        return Err(Error::field("value", "is required when the source changes").into());
    }
    let rotated = b.value.is_some();
    if let Some(v) = b.value {
        check_value(&org, &source, &v)?;
        app.db
            .exec(
                "UPDATE secrets SET source = ?, value = ?, version = version + 1, updated_at = ? WHERE id = ?",
                params![source, app.vault.encrypt(&v, &context(&id))?, now_ms(), &id],
            )
            .await?;
    }
    app.db
        .exec(
            "UPDATE secrets SET name = ?, description = ? WHERE id = ?",
            params![name, clip(&b.description.unwrap_or(s.description), 500), &id],
        )
        .await
        .map_err(duplicate)?;
    org.audit(&app.db, if rotated { "secret.rotated" } else { "secret.updated" }, &id, Value::Null).await?;
    Ok(Json(get(&app, &org.id, &id).await?))
}

pub async fn delete(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    org.require(Scope::SecretsWrite)?;
    let s = get(&app, &org.id, &id).await?;
    unused(&app, &org.id, &s.name, "delete").await?;
    app.db.exec("DELETE FROM secrets WHERE id = ?", params![&id]).await?;
    org.audit(&app.db, "secret.deleted", &id, json!({ "name": s.name })).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct Reveal {
    password: String,
}

pub async fn reveal(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Body(b): Body<Reveal>,
) -> ApiResult<Json<Value>> {
    org.require(Scope::SecretsRead)?;
    confirm_password(&app, &org.auth, &b.password).await?;
    let s = get(&app, &org.id, &id).await?;
    // Written first: a secret is never shown without a trace.
    org.audit(&app.db, "secret.revealed", &id, json!({ "name": s.name })).await?;
    let stored = app
        .db
        .opt("SELECT value FROM secrets WHERE id = ?", params![&id], |r| r.text("value"))
        .await?
        .ok_or(Error::NotFound("secret"))?;
    Ok(Json(json!({ "value": app.vault.decrypt(&stored, &context(&id))?.as_str() })))
}
