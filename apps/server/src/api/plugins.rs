//! Plugin manager and marketplace. Installing always happens in two steps, so an administrator sees
//! the requested permissions before any code runs.

use std::{
    collections::{HashMap, HashSet},
    sync::Mutex,
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{FromRequest, Multipart, Path, Request, State},
    http::{StatusCode, header},
};
use futures_util::StreamExt;
use monitorly_core::{
    Error, Result,
    model::{Page, Plugin, PluginLog},
    new_id, now_ms,
    permission::Scope,
};
use monitorly_db::{json, params};
use monitorly_plugins::{Capability, Manifest, Package, marketplace::Index, package::MAX_TOTAL};
use serde::Deserialize;
use serde_json::{Value, json};

use super::pages::read_file;
use crate::{
    auth::{Auth, Org},
    http::{ApiResult, Body, Paging, Query},
    repo::Audit,
    services::plugins,
    state::App,
};

const UPLOAD_TTL: Duration = Duration::from_secs(15 * 60);
const INDEX_TTL: Duration = Duration::from_secs(10 * 60);
const MAX_INDEX: usize = 8 * 1024 * 1024;

fn version() -> semver::Version {
    env!("CARGO_PKG_VERSION").parse().unwrap_or(semver::Version::new(0, 0, 0))
}

/// Inspected packages waiting for consent.
struct Upload {
    at: Instant,
    user: String,
    bytes: Vec<u8>,
}

static UPLOADS: Mutex<Option<HashMap<String, Upload>>> = Mutex::new(None);

fn uploads<T>(f: impl FnOnce(&mut HashMap<String, Upload>) -> T) -> T {
    let mut guard = UPLOADS.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_default();
    map.retain(|_, u| u.at.elapsed() < UPLOAD_TTL);
    f(map)
}

pub async fn list(State(app): State<App>, auth: Auth) -> ApiResult<Json<Page<Plugin>>> {
    auth.session()?;
    let list = app
        .db
        .all(&format!("SELECT {} FROM plugins ORDER BY id", plugins::COLUMNS), vec![], plugins::row)
        .await?;
    Ok(Json(list.into()))
}

async fn get(app: &App, id: &str) -> Result<Plugin> {
    app.db
        .opt(&format!("SELECT {} FROM plugins WHERE id = ?", plugins::COLUMNS), params![id], plugins::row)
        .await?
        .ok_or(Error::NotFound("plugin"))
}

pub async fn show(State(app): State<App>, auth: Auth, Path(id): Path<String>) -> ApiResult<Json<Plugin>> {
    auth.session()?;
    Ok(Json(get(&app, &id).await?))
}

async fn download(app: &App, url: &str, limit: usize) -> Result<Vec<u8>> {
    let failed = |m: String| Error::Unavailable(format!("the download failed: {m}"));
    let url: url::Url = url.parse().map_err(|_| failed("the address is not valid".into()))?;
    if url.scheme() != "https" && !app.settings().allow_private_targets {
        return Err(failed("only https addresses are accepted".into()));
    }
    let policy = app.settings().policy(true);
    policy.check_url(&url).map_err(|e| failed(e.to_string()))?;
    let client = policy
        .http_client(5)
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| Error::Internal(e.to_string()))?;
    let r = client.get(url).send().await.and_then(reqwest::Response::error_for_status);
    let mut stream = r.map_err(|e| failed(e.without_url().to_string()))?.bytes_stream();
    let mut out = Vec::new();
    while let Some(c) = stream.next().await {
        let c = c.map_err(|e| failed(e.without_url().to_string()))?;
        if out.len() + c.len() > limit {
            return Err(failed("the file is too large".into()));
        }
        out.extend_from_slice(&c);
    }
    Ok(out)
}

type Cached = Option<(Instant, String, i64, Index)>;

async fn index(app: &App) -> Result<(i64, Index)> {
    static CACHE: tokio::sync::Mutex<Cached> = tokio::sync::Mutex::const_new(None);
    let url = app.settings().marketplace_url.clone();
    if url.is_empty() {
        return Err(Error::Unavailable("no marketplace is configured".into()));
    }
    let mut cache = CACHE.lock().await;
    if let Some((at, from, fetched, i)) = &*cache
        && at.elapsed() < INDEX_TTL
        && *from == url
    {
        return Ok((*fetched, i.clone()));
    }
    let i = Index::parse(&download(app, &url, MAX_INDEX).await?)?;
    let now = now_ms();
    *cache = Some((Instant::now(), url, now, i.clone()));
    Ok((now, i))
}

pub async fn marketplace(State(app): State<App>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.session()?;
    let (fetched_at, i) = index(&app).await?;
    Ok(Json(json!({ "plugins": i.plugins, "fetched_at": fetched_at })))
}

#[derive(Deserialize)]
struct FromMarketplace {
    marketplace_id: String,
    version: Option<String>,
}

pub async fn inspect(State(app): State<App>, auth: Auth, req: Request) -> ApiResult<Json<Value>> {
    auth.instance_admin()?;
    let multipart = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("multipart/"));
    let bytes = if multipart {
        let mut form =
            Multipart::from_request(req, &app).await.map_err(|e| Error::field("file", e.body_text()))?;
        read_file(&mut form, MAX_TOTAL).await?.1
    } else {
        let Body(b) = Body::<FromMarketplace>::from_request(req, &app)
            .await
            .map_err(|_| Error::invalid("send a file, or JSON with a marketplace_id"))?;
        let (_, i) = index(&app).await?;
        let entry = i.find(&b.marketplace_id).ok_or(Error::NotFound("marketplace plugin"))?;
        let v = match &b.version {
            Some(v) => {
                entry.version(&v.parse().map_err(|_| Error::field("version", "is not a valid version"))?)
            }
            None => entry.newest_compatible(&version()),
        };
        let v = v.ok_or_else(|| Error::field("version", "no compatible version is available"))?;
        let bytes = download(&app, &v.url, MAX_TOTAL).await?;
        // Checks the size and checksum from the index, and that the package is what it claims to be.
        entry.open(v, &bytes)?;
        bytes
    };
    let p = Package::parse(&bytes)?;
    let problems = problems(&app, &p).await?;
    let id = new_id("upl");
    let answer = json!({
        "upload_id": id,
        "manifest": p.manifest,
        "trust": p.trust(&app.settings().trusted_plugin_keys).as_str(),
        "permissions": p.permission_prompts(),
        "compatible": problems.is_empty(),
        "problems": problems,
    });
    uploads(|u| {
        // One waiting package per administrator keeps memory bounded.
        u.retain(|_, x| x.user != auth.user.id);
        u.insert(id, Upload { at: Instant::now(), user: auth.user.id.clone(), bytes });
    });
    Ok(Json(answer))
}

async fn problems(app: &App, p: &Package) -> Result<Vec<String>> {
    let installed = plugins::versions(app).await?;
    let mut problems = p.compatibility(&version(), &installed);
    if let Some(current) = installed.get(&p.manifest.id).filter(|v| **v > p.manifest.version) {
        problems.push(format!("version {current} is already installed, which is newer"));
    }
    Ok(problems)
}

#[derive(Deserialize)]
pub struct Install {
    upload_id: String,
    #[serde(default)]
    granted: Vec<String>,
}

fn check_granted(granted: &[String], available: impl Iterator<Item = String>) -> Result<()> {
    let known: HashSet<String> = available.collect();
    match granted.iter().find(|g| !known.contains(*g)) {
        Some(g) => Err(Error::field("granted", format!("`{g}` is not requested by this plugin"))),
        None => Ok(()),
    }
}

async fn audit(app: &App, auth: &Auth, action: &str, target: &str, details: Value) -> Result<()> {
    Audit { org: None, actor: &auth.user.email, ip: &auth.ip, action, target, details }.write(&app.db).await
}

pub async fn install(
    State(app): State<App>,
    auth: Auth,
    Body(b): Body<Install>,
) -> ApiResult<(StatusCode, Json<Plugin>)> {
    auth.instance_admin()?;
    let bytes = uploads(|u| u.get(&b.upload_id).filter(|x| x.user == auth.user.id).map(|x| x.bytes.clone()))
        .ok_or_else(|| Error::field("upload_id", "has expired; upload the plugin again"))?;
    let p = Package::parse(&bytes)?;
    let problems = problems(&app, &p).await?;
    if !problems.is_empty() {
        return Err(Error::Conflict(problems.join("; ")).into());
    }
    check_granted(&b.granted, p.permission_prompts().into_iter().map(|x| x.id))?;
    let trust = p.trust(&app.settings().trusted_plugin_keys).as_str();
    plugins::store(&app, &p, &bytes, &b.granted, trust).await?;
    uploads(|u| u.remove(&b.upload_id));
    let id = &p.manifest.id;
    audit(
        &app,
        &auth,
        "plugin.installed",
        id,
        json!({ "version": p.manifest.version, "trust": trust, "granted": b.granted }),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(get(&app, id).await?)))
}

#[derive(Deserialize)]
pub struct UpdatePlugin {
    enabled: Option<bool>,
    settings: Option<Value>,
    granted: Option<Vec<String>>,
}

pub async fn update(
    State(app): State<App>,
    auth: Auth,
    Path(id): Path<String>,
    Body(b): Body<UpdatePlugin>,
) -> ApiResult<Json<Plugin>> {
    auth.instance_admin()?;
    let p = get(&app, &id).await?;
    let manifest: Manifest =
        serde_json::from_value(p.manifest).map_err(|e| Error::Internal(e.to_string()))?;
    if let Some(s) = b.settings {
        let stored = app
            .db
            .opt("SELECT settings FROM plugins WHERE id = ?", params![&id], |r| r.json::<Value>("settings"))
            .await?
            .unwrap_or_default();
        let sealed = plugins::seal_settings(&app, &id, &manifest, s, &stored)?;
        app.db.exec("UPDATE plugins SET settings = ? WHERE id = ?", params![json(&sealed), &id]).await?;
    }
    if let Some(g) = &b.granted {
        check_granted(g, manifest.permissions.prompts().into_iter().map(|x| x.id))?;
        app.db.exec("UPDATE plugins SET granted = ? WHERE id = ?", params![json(g), &id]).await?;
    }
    if let Some(on) = b.enabled {
        app.db
            .exec("UPDATE plugins SET enabled = ?, last_error = NULL WHERE id = ?", params![on, &id])
            .await?;
    }
    app.db.exec("UPDATE plugins SET updated_at = ? WHERE id = ?", params![now_ms(), &id]).await?;
    plugins::reload(&app, &id).await?;
    audit(&app, &auth, "plugin.updated", &id, json!({ "enabled": b.enabled, "granted": b.granted })).await?;
    Ok(Json(get(&app, &id).await?))
}

pub async fn delete(State(app): State<App>, auth: Auth, Path(id): Path<String>) -> ApiResult<StatusCode> {
    auth.instance_admin()?;
    get(&app, &id).await?;
    let mut tx = app.db.begin().await?;
    for sql in [
        "DELETE FROM plugin_storage WHERE plugin_id = ?",
        "DELETE FROM plugin_logs WHERE plugin_id = ?",
        "DELETE FROM plugins WHERE id = ?",
    ] {
        tx.exec(sql, params![&id]).await?;
    }
    tx.commit().await?;
    plugins::reload(&app, &id).await?;
    audit(&app, &auth, "plugin.removed", &id, Value::Null).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn logs(
    State(app): State<App>,
    auth: Auth,
    Path(id): Path<String>,
    Query(paging): Query<Paging>,
) -> ApiResult<Json<Page<PluginLog>>> {
    auth.instance_admin()?;
    let (mut sql, mut args) = ("SELECT * FROM plugin_logs WHERE plugin_id = ?".to_owned(), params![&id]);
    if let Some(c) = &paging.cursor {
        sql.push_str(" AND id < ?");
        args.push(c.into());
    }
    sql.push_str(" ORDER BY id DESC LIMIT ?");
    args.push((paging.limit() + 1).into());
    let rows = app
        .db
        .all(&sql, args, |r| {
            Ok((
                r.text("id")?,
                PluginLog { at: r.int("at")?, level: r.text("level")?, message: r.text("message")? },
            ))
        })
        .await?;
    let page = paging.page(rows, |r| r.0.clone());
    Ok(Json(Page { data: page.data.into_iter().map(|r| r.1).collect(), next_cursor: page.next_cursor }))
}

pub async fn widgets(State(app): State<App>, org: Org) -> ApiResult<Json<Vec<Value>>> {
    org.require(Scope::PluginsRead)?;
    app.limiter.check(&format!("widgets:{}", org.id), 60, Duration::from_secs(60))?;
    Ok(Json(plugins::widgets(&app, &org.id).await))
}

pub async fn monitor_kinds(State(app): State<App>, org: Org) -> ApiResult<Json<Vec<Value>>> {
    org.require(Scope::PluginsRead)?;
    Ok(Json(
        app.plugins
            .capabilities()
            .into_iter()
            .filter_map(|(id, c)| match c {
                Capability::Monitor { name, description, config_schema } => {
                    Some(json!({ "plugin_id": id, "name": name, "description": description, "config_schema": config_schema }))
                }
                _ => None,
            })
            .collect(),
    ))
}

#[derive(Deserialize)]
pub struct SourceBody {
    #[serde(default)]
    config: Value,
}

/// Reads a plugin data source.
pub async fn data_source(
    State(app): State<App>,
    org: Org,
    Path((_, plugin, source)): Path<(String, String, String)>,
    Body(b): Body<SourceBody>,
) -> ApiResult<Json<Value>> {
    org.require(Scope::PluginsRead)?;
    app.limiter.check(&format!("source:{}", org.id), 60, Duration::from_secs(60))?;
    let schema = app
        .plugins
        .config_schema(&plugin, "source.fetch", Some(&source))
        .ok_or(Error::NotFound("data source"))?;
    if !schema.is_null() {
        monitorly_plugins::validate_config(&schema, &b.config)
            .map_err(|fields| Error::Validation { message: "Some settings are not valid".into(), fields })?;
    }
    let input = json!({ "source": source, "org_id": org.id, "config": b.config });
    let v = app
        .plugins
        .call(&plugin, "source.fetch", input, Duration::from_secs(20))
        .await
        .map_err(|e| Error::Unavailable(format!("the plugin failed: {e}")))?;
    Ok(Json(v))
}
