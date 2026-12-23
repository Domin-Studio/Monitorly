//! Provider status: catalogue, subscriptions, custom feeds and announcements.

use std::{collections::HashMap, time::Duration};

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use monitorly_core::{
    Error, Result,
    model::{Page, Provider, ProviderIncident},
    new_id, now_ms,
    permission::Scope,
};
use monitorly_db::{json, params};
use monitorly_providers::{self as feeds, FetchError, Fetcher, JsonMapping};
use monitorly_security::token;
use serde::Deserialize;
use serde_json::{Value, json};

use super::orgs::valid_name;
use crate::{
    auth::Org,
    http::{ApiResult, Body, ClientIp, Paging, Query},
    repo,
    services::providers,
    state::App,
};

async fn load(app: &App, org: &str) -> Result<Vec<Provider>> {
    let sources = providers::sources(app, Some(org)).await?;
    let mut subscriptions: HashMap<String, (bool, Vec<String>)> = app
        .db
        .all("SELECT * FROM provider_subscriptions WHERE org_id = ?", params![org], |r| {
            Ok((r.text("provider_id")?, (r.bool("notify")?, r.json("filters")?)))
        })
        .await?
        .into_iter()
        .collect();
    let states: HashMap<String, (Option<i64>, Option<String>)> = app
        .db
        .all("SELECT * FROM provider_state", vec![], |r| {
            Ok((r.text("provider_id")?, (r.opt_int("last_fetched_at")?, r.opt_text("last_error")?)))
        })
        .await?
        .into_iter()
        .collect();
    let mut open: HashMap<String, (i64, i64)> = HashMap::new();
    let counts = app
        .db
        .all(
            "SELECT provider_id, kind, state, COUNT(*) AS n FROM provider_incidents WHERE state <> 'resolved' GROUP BY provider_id, kind, state",
            vec![],
            |r| Ok((r.text("provider_id")?, r.text("kind")?, r.text("state")?, r.int("n")?)),
        )
        .await?;
    for (id, kind, state, n) in counts {
        let e = open.entry(id).or_default();
        match (kind.as_str(), state.as_str()) {
            ("maintenance", "scheduled") => e.1 += n,
            (_, "active") => e.0 += n,
            _ => {}
        }
    }
    Ok(sources
        .into_values()
        .map(|s| {
            let sub = subscriptions.remove(&s.id);
            let (last_fetched_at, last_error) = states.get(&s.id).cloned().unwrap_or_default();
            let (active_incidents, upcoming_maintenance) = open.get(&s.id).copied().unwrap_or_default();
            Provider {
                custom: s.id.starts_with("prv_"),
                subscribed: sub.is_some(),
                notify: sub.as_ref().is_some_and(|x| x.0),
                filters: sub.map(|x| x.1).unwrap_or_default(),
                // For plugins these are internal identifiers.
                urls: if s.format == "plugin" { vec![] } else { s.urls },
                id: s.id,
                name: s.name,
                website: s.website,
                format: s.format,
                last_fetched_at,
                last_error,
                active_incidents,
                upcoming_maintenance,
            }
        })
        .collect())
}

pub async fn list(State(app): State<App>, org: Org) -> ApiResult<Json<Page<Provider>>> {
    org.require(Scope::ProvidersRead)?;
    let mut list = load(&app, &org.id).await?;
    list.sort_by_key(|p| p.name.to_lowercase());
    Ok(Json(list.into()))
}

#[derive(Deserialize)]
pub struct NewProvider {
    name: String,
    #[serde(default)]
    website: String,
    format: String,
    #[serde(default)]
    url: String,
    mapping: Option<JsonMapping>,
}

fn check_feed(app: &App, format: &str, url: &str, mapping: Option<&JsonMapping>) -> Result<()> {
    if format != "webhook" && !feeds::FETCHED_FORMATS.contains(&format) {
        return Err(Error::field("format", "is not supported"));
    }
    if let Some(m) = mapping {
        m.validate()?;
    }
    if format == "webhook" {
        return Ok(());
    }
    let u = url::Url::parse(url).map_err(|_| Error::field("url", "is not a valid URL"))?;
    if url.len() > 2000 || !u.username().is_empty() || u.password().is_some() {
        return Err(Error::field("url", "must not be longer than 2000 characters or contain credentials"));
    }
    app.settings().policy(false).check_url(&u).map_err(|e| Error::field("url", e.to_string()))
}

pub async fn create(
    State(app): State<App>,
    org: Org,
    Body(b): Body<NewProvider>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    org.require(Scope::ProvidersWrite)?;
    let name = valid_name(&b.name, 120)?;
    let website = b.website.trim();
    if !website.is_empty() && !url::Url::parse(website).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
        || website.len() > 500
    {
        return Err(Error::field("website", "is not a valid URL").into());
    }
    check_feed(&app, &b.format, &b.url, b.mapping.as_ref())?;
    let count =
        app.db.count("SELECT COUNT(*) AS n FROM custom_providers WHERE org_id = ?", params![&org.id]).await?;
    if count >= 100 {
        return Err(Error::Conflict("an organisation can have at most 100 custom providers".into()).into());
    }
    let id = new_id("prv");
    let hook = (b.format == "webhook").then(|| token::generate("mph"));
    let mut tx = app.db.begin().await?;
    tx.exec(
        "INSERT INTO custom_providers (id, org_id, name, website, format, url, mapping, hook_hash, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        params![&id, &org.id, &name, website, &b.format, &b.url, json(&b.mapping), hook.as_ref().map(|h| h.hash.clone()), now_ms()],
    )
    .await?;
    tx.exec(
        "INSERT INTO provider_subscriptions (org_id, provider_id, notify, filters) VALUES (?, ?, 1, '[]')",
        params![&org.id, &id],
    )
    .await?;
    tx.commit().await?;
    org.audit(&app.db, "provider.created", &id, json!({ "name": name, "format": b.format })).await?;
    app.providers.notify_one();
    app.changed(&org.id, "providers", Some(&id));
    let mut body =
        serde_json::to_value(find(&app, &org.id, &id).await?).map_err(|e| Error::Internal(e.to_string()))?;
    if let Some(h) = hook {
        body["webhook_url"] = app.link(&format!("/api/v1/provider-hooks/{}", h.plain)).into();
    }
    Ok((StatusCode::CREATED, Json(body)))
}

async fn find(app: &App, org: &str, id: &str) -> Result<Provider> {
    load(app, org).await?.into_iter().find(|p| p.id == id).ok_or(Error::NotFound("provider"))
}

#[derive(Deserialize)]
pub struct Subscription {
    subscribed: Option<bool>,
    notify: Option<bool>,
    filters: Option<Vec<String>>,
}

pub async fn update(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Body(b): Body<Subscription>,
) -> ApiResult<Json<Provider>> {
    org.require(Scope::ProvidersWrite)?;
    let p = find(&app, &org.id, &id).await?;
    let filters: Vec<String> = b
        .filters
        .unwrap_or(p.filters)
        .iter()
        .map(|f| f.trim().to_owned())
        .filter(|f| !f.is_empty())
        .collect();
    if filters.len() > 50 || filters.iter().any(|f| f.chars().count() > 100) {
        return Err(Error::field("filters", "at most 50 terms of 100 characters are allowed").into());
    }
    if b.subscribed.unwrap_or(p.subscribed || b.notify == Some(true)) {
        let sql = format!(
            "INSERT INTO provider_subscriptions (org_id, provider_id, notify, filters) VALUES (?, ?, ?, ?){}",
            app.db.dialect().upsert(
                "provider_subscriptions",
                "org_id, provider_id",
                &[("notify", "{new}"), ("filters", "{new}")]
            )
        );
        // A new subscription notifies unless told otherwise.
        let notify = b.notify.unwrap_or(if p.subscribed { p.notify } else { true });
        app.db.exec(&sql, params![&org.id, &id, notify, json(&filters)]).await?;
        app.providers.notify_one();
    } else {
        app.db
            .exec(
                "DELETE FROM provider_subscriptions WHERE org_id = ? AND provider_id = ?",
                params![&org.id, &id],
            )
            .await?;
    }
    app.changed(&org.id, "providers", Some(&id));
    Ok(Json(find(&app, &org.id, &id).await?))
}

pub async fn delete(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    org.require(Scope::ProvidersWrite)?;
    let mut tx = app.db.begin().await?;
    let n =
        tx.exec("DELETE FROM custom_providers WHERE org_id = ? AND id = ?", params![&org.id, &id]).await?;
    if n == 0 {
        return Err(Error::NotFound("custom provider").into());
    }
    for table in ["provider_subscriptions", "provider_state", "provider_incidents"] {
        tx.exec(&format!("DELETE FROM {table} WHERE provider_id = ?"), params![&id]).await?;
    }
    tx.commit().await?;
    org.audit(&app.db, "provider.deleted", &id, Value::Null).await?;
    app.changed(&org.id, "providers", Some(&id));
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct TestFeed {
    format: String,
    #[serde(default)]
    url: String,
    mapping: Option<JsonMapping>,
}

pub async fn test(State(app): State<App>, org: Org, Body(b): Body<TestFeed>) -> ApiResult<Json<Value>> {
    org.require(Scope::ProvidersWrite)?;
    app.limiter.check(&format!("feed-test:{}", org.id), 20, Duration::from_secs(60))?;
    if b.format == "webhook" {
        return Err(Error::field("format", "a webhook receives data and cannot be fetched").into());
    }
    check_feed(&app, &b.format, &b.url, b.mapping.as_ref())?;
    // A fresh client: the shared one could answer "not modified".
    let fetched = Fetcher::new(app.settings().policy(false))
        .fetch("test", &b.format, &[b.url], b.mapping.as_ref())
        .await;
    let answer = |ok: bool, message: String, items: Vec<ProviderIncident>| json!({ "ok": ok, "message": message, "items": items });
    Ok(Json(match fetched {
        Ok(items) if items.is_empty() => {
            answer(true, "The feed works. It has no announcements at the moment.".into(), items)
        }
        Ok(mut items) => {
            let n = items.len();
            items.truncate(20);
            answer(true, format!("Found {n} announcements."), items)
        }
        Err(FetchError::Partial { items, message }) => answer(false, message, items),
        Err(FetchError::Failed { message, .. }) => answer(false, message, vec![]),
        Err(FetchError::NotModified) => answer(true, "The feed has not changed.".into(), vec![]),
    }))
}

#[derive(Deserialize)]
pub struct Filter {
    provider: Option<String>,
    state: Option<String>,
    kind: Option<String>,
    subscribed: Option<bool>,
    cursor: Option<String>,
    limit: Option<u32>,
}

pub async fn incidents(
    State(app): State<App>,
    org: Org,
    Query(f): Query<Filter>,
) -> ApiResult<Json<Page<ProviderIncident>>> {
    org.require(Scope::ProvidersRead)?;
    let paging = Paging { cursor: f.cursor, limit: f.limit };
    // Only sources this organisation can see; custom feeds of others stay hidden.
    let mut visible: Vec<String> = providers::sources(&app, Some(&org.id)).await?.into_keys().collect();
    if let Some(p) = f.provider.filter(|p| !p.is_empty()) {
        visible.retain(|v| *v == p);
    }
    if f.subscribed == Some(true) {
        let mine = app
            .db
            .all("SELECT provider_id FROM provider_subscriptions WHERE org_id = ?", params![&org.id], |r| {
                r.text("provider_id")
            })
            .await?;
        visible.retain(|v| mine.contains(v));
    }
    if visible.is_empty() {
        return Ok(Json(vec![].into()));
    }
    let (marks, mut args) = repo::in_list(&visible);
    let mut sql =
        format!("SELECT id, starts_at, body FROM provider_incidents WHERE provider_id IN ({marks})");
    for (clause, value) in [("state = ?", f.state), ("kind = ?", f.kind)] {
        if let Some(v) = value.filter(|v| !v.is_empty()) {
            sql.push_str(&format!(" AND {clause}"));
            args.push(v.into());
        }
    }
    if let Some((at, id)) = paging.cursor.as_deref().and_then(|c| c.split_once(':')) {
        let at: i64 = at.parse().map_err(|_| Error::field("cursor", "is not valid"))?;
        sql.push_str(" AND (starts_at < ? OR (starts_at = ? AND id < ?))");
        args.extend(params![at, at, id]);
    }
    sql.push_str(" ORDER BY starts_at DESC, id DESC LIMIT ?");
    args.push((paging.limit() + 1).into());
    let rows = app.db.all(&sql, args, providers::incident_row).await?;
    Ok(Json(paging.page(rows, |i| format!("{}:{}", i.starts_at, i.id))))
}

/// Inbound webhook of a custom provider.
pub async fn hook(
    State(app): State<App>,
    Path(t): Path<String>,
    ip: ClientIp,
    Body(body): Body<Value>,
) -> ApiResult<StatusCode> {
    app.limiter.check(&format!("provider-hook:{ip}"), 60, Duration::from_secs(60))?;
    let (id, name, mapping) = app
        .db
        .opt(
            "SELECT id, name, mapping FROM custom_providers WHERE hook_hash = ?",
            params![token::hash(&t)],
            |r| Ok((r.text("id")?, r.text("name")?, r.json::<Option<JsonMapping>>("mapping")?)),
        )
        .await?
        .ok_or(Error::NotFound("webhook"))?;
    let items = feeds::parse_webhook(&id, &body, mapping.as_ref())?;
    providers::receive(&app, &id, &name, items).await?;
    Ok(StatusCode::NO_CONTENT)
}
