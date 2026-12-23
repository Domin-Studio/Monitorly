//! Managing status pages: drafts, versions, domains, subscribers and uploaded images.

use axum::{
    Json,
    extract::{Multipart, Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use monitorly_core::{
    Error, Millis, Result,
    model::{Asset, Page, StatusPage, StatusPageVersion, Subscriber},
    new_id, now_ms,
    permission::Scope,
};
use monitorly_db::{Row, clip, json, params};
use monitorly_security::{password, token};
use monitorly_status_pages::{
    self as render, RenderOptions,
    schema::{Layout, MonitorRef},
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::orgs::valid_name;
use crate::{
    auth::Org,
    http::{ApiResult, Body, bad_request, nullable},
    repo,
    services::{page_data, pages},
    state::App,
};

const MAX_LAYOUT: usize = 2 * 1024 * 1024;
const MAX_ASSET: usize = 2 * 1024 * 1024;
/// Per organisation.
const MAX_ASSETS_TOTAL: i64 = 200 * 1024 * 1024;

pub async fn list(State(app): State<App>, org: Org) -> ApiResult<Json<Page<StatusPage>>> {
    org.require(Scope::StatusPagesRead)?;
    Ok(Json(pages::query(&app, "WHERE p.org_id = ? ORDER BY p.id", params![&org.id]).await?.into()))
}

pub async fn show(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<Json<StatusPage>> {
    org.require(Scope::StatusPagesRead)?;
    Ok(Json(pages::get(&app, &org.id, &id).await?))
}

fn valid_slug(s: &str) -> Result<String> {
    let s = s.trim().to_lowercase();
    let ok = (2..=60).contains(&s.len())
        && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !s.starts_with('-')
        && !s.ends_with('-');
    if ok { Ok(s) } else { Err(Error::field("slug", "use 2 to 60 letters, digits and hyphens")) }
}

fn slug_taken(e: Error) -> Error {
    match e {
        Error::Conflict(_) => Error::field("slug", "is already in use"),
        e => e,
    }
}

#[derive(Deserialize)]
pub struct NewPage {
    name: String,
    slug: String,
    template: Option<String>,
    #[serde(default)]
    monitor_ids: Vec<String>,
}

pub async fn create(
    State(app): State<App>,
    org: Org,
    Body(b): Body<NewPage>,
) -> ApiResult<(StatusCode, Json<StatusPage>)> {
    org.require(Scope::StatusPagesWrite)?;
    let (name, slug) = (valid_name(&b.name, 120)?, valid_slug(&b.slug)?);
    repo::own_monitors(&app.db, &org.id, &b.monitor_ids)
        .await
        .map_err(|_| Error::field("monitor_ids", "contains an unknown monitor"))?;
    let refs: Vec<MonitorRef> = b
        .monitor_ids
        .into_iter()
        .map(|id| MonitorRef { id, label: String::new(), description: String::new() })
        .collect();
    let layout = render::templates::by_name(b.template.as_deref().unwrap_or("classic"), &name, &refs);
    let id = new_id("pag");
    let now = now_ms();
    app.db
        .exec(
            "INSERT INTO status_pages (id, org_id, name, slug, domain_verified, domain_token, access, indexable, draft, draft_updated_at, created_at) \
             VALUES (?, ?, ?, ?, 0, ?, 'public', 1, ?, ?, ?)",
            params![&id, &org.id, &name, slug, token::generate("mdv").plain, json(&layout), now, now],
        )
        .await
        .map_err(slug_taken)?;
    org.audit(&app.db, "status_page.created", &id, json!({ "name": name })).await?;
    app.changed(&org.id, "status-pages", Some(&id));
    Ok((StatusCode::CREATED, Json(pages::get(&app, &org.id, &id).await?)))
}

#[derive(Deserialize)]
pub struct UpdatePage {
    name: Option<String>,
    slug: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    custom_domain: Option<Option<String>>,
    access: Option<String>,
    password: Option<String>,
    indexable: Option<bool>,
}

fn valid_domain(app: &App, d: &str) -> Result<String> {
    let d = d.trim().trim_end_matches('.').to_lowercase();
    let label = |l: &str| {
        (1..=63).contains(&l.len())
            && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            && !l.starts_with('-')
            && !l.ends_with('-')
    };
    let own = url::Url::parse(&app.settings().public_url).ok().and_then(|u| u.host_str().map(str::to_owned));
    if d.len() > 253 || !d.contains('.') || !d.split('.').all(label) || d.parse::<std::net::IpAddr>().is_ok()
    {
        return Err(Error::field("custom_domain", "is not a valid domain name"));
    }
    if own.as_deref() == Some(&d) {
        return Err(Error::field("custom_domain", "is the address of the dashboard"));
    }
    Ok(d)
}

pub async fn update(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Body(b): Body<UpdatePage>,
) -> ApiResult<Json<StatusPage>> {
    org.require(Scope::StatusPagesWrite)?;
    let p = pages::get(&app, &org.id, &id).await?;
    let name = valid_name(&b.name.unwrap_or(p.name), 120)?;
    let slug = valid_slug(&b.slug.unwrap_or(p.slug))?;
    let access = b.access.unwrap_or(p.access);
    if !["public", "password", "private"].contains(&access.as_str()) {
        return Err(Error::field("access", "must be public, password or private").into());
    }
    let new_password = b.password.filter(|p| !p.is_empty() && p != monitorly_core::MASK);
    if let Some(pw) = new_password {
        if pw.chars().count() < 6 || pw.len() > 512 {
            return Err(Error::field("password", "must have at least 6 characters").into());
        }
        let hash = tokio::task::spawn_blocking(move || password::hash(&pw))
            .await
            .map_err(|e| Error::Internal(e.to_string()))??;
        app.db.exec("UPDATE status_pages SET password_hash = ? WHERE id = ?", params![hash, &id]).await?;
    }
    if access == "password" {
        let set = app
            .db
            .count(
                "SELECT COUNT(*) AS n FROM status_pages WHERE id = ? AND password_hash IS NOT NULL",
                params![&id],
            )
            .await?;
        if set == 0 {
            return Err(Error::field("password", "is required for a protected page").into());
        }
    }
    app.db
        .exec(
            "UPDATE status_pages SET name = ?, slug = ?, access = ?, indexable = ? WHERE id = ?",
            params![name, slug, &access, b.indexable.unwrap_or(p.indexable), &id],
        )
        .await
        .map_err(slug_taken)?;
    if let Some(domain) = b.custom_domain {
        let domain = domain.filter(|d| !d.trim().is_empty()).map(|d| valid_domain(&app, &d)).transpose()?;
        if domain != p.custom_domain {
            if let Some(d) = &domain {
                // An unproven claim must not keep the real owner from using the domain.
                app.db
                    .exec("UPDATE status_pages SET custom_domain = NULL WHERE custom_domain = ? AND domain_verified = 0", params![d])
                    .await?;
            }
            app.db
                .exec(
                    "UPDATE status_pages SET custom_domain = ?, domain_verified = 0 WHERE id = ?",
                    params![domain, &id],
                )
                .await
                .map_err(|e| match e {
                    Error::Conflict(_) => {
                        Error::field("custom_domain", "is already used by another status page")
                    }
                    e => e,
                })?;
        }
    }
    org.audit(&app.db, "status_page.updated", &id, json!({ "access": access })).await?;
    app.pages.invalidate_org(&org.id);
    app.changed(&org.id, "status-pages", Some(&id));
    Ok(Json(pages::get(&app, &org.id, &id).await?))
}

pub async fn delete(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    org.require(Scope::StatusPagesWrite)?;
    let p = pages::get(&app, &org.id, &id).await?;
    let mut tx = app.db.begin().await?;
    for sql in [
        "DELETE FROM status_page_versions WHERE page_id = ?",
        "DELETE FROM subscribers WHERE page_id = ?",
        "DELETE FROM status_pages WHERE id = ?",
    ] {
        tx.exec(sql, params![&id]).await?;
    }
    tx.commit().await?;
    org.audit(&app.db, "status_page.deleted", &id, json!({ "name": p.name })).await?;
    app.pages.invalidate_org(&org.id);
    app.changed(&org.id, "status-pages", Some(&id));
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct Draft {
    layout: Value,
    base_updated_at: Millis,
}

pub async fn save_draft(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Body(b): Body<Draft>,
) -> ApiResult<Json<Value>> {
    org.require(Scope::StatusPagesWrite)?;
    // Drafts may be incomplete, e.g. a half-typed URL. Publishing validates strictly.
    let layout = render::normalise(b.layout)?;
    let body = json(&layout);
    if body.len() > MAX_LAYOUT {
        return Err(Error::field("layout", "is too large").into());
    }
    let now = now_ms().max(b.base_updated_at.saturating_add(1));
    let n = app
        .db
        .exec(
            "UPDATE status_pages SET draft = ?, draft_updated_at = ? WHERE org_id = ? AND id = ? AND draft_updated_at = ?",
            params![body, now, &org.id, &id, b.base_updated_at],
        )
        .await?;
    if n == 0 {
        pages::get(&app, &org.id, &id).await?;
        return Err(Error::Conflict("someone else has changed this page since you opened it".into()).into());
    }
    app.changed(&org.id, "status-pages", Some(&id));
    Ok(Json(json!({ "draft_updated_at": now })))
}

#[derive(Deserialize)]
pub struct Preview {
    layout: Value,
}

pub async fn preview(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Body(b): Body<Preview>,
) -> ApiResult<Response> {
    org.require(Scope::StatusPagesRead)?;
    let p = pages::get(&app, &org.id, &id).await?;
    let layout = render::normalise(b.layout)?;
    render::check_size(&layout)?;
    let data = page_data::build(&app, &org.id, Some(&id), &layout).await?;
    let html = render::render(
        &layout,
        &data,
        &RenderOptions {
            base_path: &format!("/status/{}", p.slug),
            editor: true,
            nonce: "preview",
            notice: None,
            subscriptions_enabled: app.settings().smtp.is_some(),
            canonical_url: None,
            indexable: false,
        },
    );
    Ok((
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; style-src 'nonce-preview'; img-src 'self' data:; frame-ancestors 'self'; sandbox allow-same-origin",
            ),
        ],
        html,
    )
        .into_response())
}

#[derive(Deserialize)]
pub struct Publish {
    #[serde(default)]
    note: String,
}

pub async fn publish(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
    Body(b): Body<Publish>,
) -> ApiResult<(StatusCode, Json<StatusPageVersion>)> {
    org.require(Scope::StatusPagesWrite)?;
    let p = pages::get(&app, &org.id, &id).await?;
    let layout: Layout = render::normalise(p.draft)?;
    render::validate(&layout)?;
    let now = now_ms().max(p.draft_updated_at);
    let mut tx = app.db.begin().await?;
    let last = tx
        .opt("SELECT MAX(version) AS v FROM status_page_versions WHERE page_id = ?", params![&id], |r| {
            r.opt_int("v")
        })
        .await?
        .flatten()
        .unwrap_or(0);
    let v = StatusPageVersion {
        version: last + 1,
        note: clip(b.note.trim(), 500),
        author: org.auth.user.name.clone(),
        created_at: now,
        layout: Value::Null,
    };
    tx.exec(
        "INSERT INTO status_page_versions (page_id, version, layout, note, author, created_at) VALUES (?, ?, ?, ?, ?, ?)",
        params![&id, v.version, json(&layout), &v.note, &v.author, v.created_at],
    )
    .await?;
    tx.exec(
        "UPDATE status_pages SET published_version = ?, published_at = ? WHERE id = ?",
        params![v.version, now, &id],
    )
    .await?;
    tx.commit().await?;
    org.audit(&app.db, "status_page.published", &id, json!({ "version": v.version })).await?;
    app.pages.invalidate_org(&org.id);
    app.changed(&org.id, "status-pages", Some(&id));
    Ok((StatusCode::CREATED, Json(v)))
}

pub async fn unpublish(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<Json<StatusPage>> {
    org.require(Scope::StatusPagesWrite)?;
    pages::get(&app, &org.id, &id).await?;
    app.db
        .exec(
            "UPDATE status_pages SET published_version = NULL, published_at = NULL WHERE id = ?",
            params![&id],
        )
        .await?;
    org.audit(&app.db, "status_page.unpublished", &id, Value::Null).await?;
    app.pages.invalidate_org(&org.id);
    app.changed(&org.id, "status-pages", Some(&id));
    Ok(Json(pages::get(&app, &org.id, &id).await?))
}

fn version_row(r: &Row) -> Result<StatusPageVersion> {
    Ok(StatusPageVersion {
        version: r.int("version")?,
        note: r.text("note")?,
        author: r.text("author")?,
        created_at: r.int("created_at")?,
        layout: Value::Null,
    })
}

pub async fn versions(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<Json<Page<StatusPageVersion>>> {
    org.require(Scope::StatusPagesRead)?;
    pages::get(&app, &org.id, &id).await?;
    let list = app
        .db
        .all(
            "SELECT version, note, author, created_at FROM status_page_versions WHERE page_id = ? ORDER BY version DESC LIMIT 500",
            params![&id],
            version_row,
        )
        .await?;
    Ok(Json(list.into()))
}

async fn find_version(app: &App, page: &str, n: i64) -> Result<StatusPageVersion> {
    app.db
        .opt("SELECT * FROM status_page_versions WHERE page_id = ? AND version = ?", params![page, n], |r| {
            Ok(StatusPageVersion { layout: r.json("layout")?, ..version_row(r)? })
        })
        .await?
        .ok_or(Error::NotFound("version"))
}

pub async fn version(
    State(app): State<App>,
    org: Org,
    Path((_, id, n)): Path<(String, String, i64)>,
) -> ApiResult<Json<StatusPageVersion>> {
    org.require(Scope::StatusPagesRead)?;
    pages::get(&app, &org.id, &id).await?;
    Ok(Json(find_version(&app, &id, n).await?))
}

pub async fn restore(
    State(app): State<App>,
    org: Org,
    Path((_, id, n)): Path<(String, String, i64)>,
) -> ApiResult<Json<StatusPage>> {
    org.require(Scope::StatusPagesWrite)?;
    let p = pages::get(&app, &org.id, &id).await?;
    let v = find_version(&app, &id, n).await?;
    app.db
        .exec(
            "UPDATE status_pages SET draft = ?, draft_updated_at = ? WHERE id = ?",
            params![json(&v.layout), now_ms().max(p.draft_updated_at + 1), &id],
        )
        .await?;
    org.audit(&app.db, "status_page.restored", &id, json!({ "version": n })).await?;
    app.changed(&org.id, "status-pages", Some(&id));
    Ok(Json(pages::get(&app, &org.id, &id).await?))
}

/// Proves control of the domain through a TXT record.
pub async fn verify_domain(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    org.require(Scope::StatusPagesWrite)?;
    app.limiter.check(&format!("domain:{}", org.id), 20, std::time::Duration::from_secs(60))?;
    let p = pages::get(&app, &org.id, &id).await?;
    let domain = p.custom_domain.ok_or_else(|| Error::field("custom_domain", "is not set"))?;
    let name = format!("_monitorly.{domain}");
    let (verified, message) = match txt_records(&name).await {
        Ok(found) if found.contains(&p.domain_token) => (true, "The domain is verified.".to_owned()),
        Ok(found) if found.is_empty() => {
            (false, format!("No TXT record was found for {name}. New records can take a while to appear."))
        }
        Ok(_) => (false, format!("The TXT record for {name} has a different value.")),
        Err(e) => (false, format!("The lookup of {name} failed: {e}")),
    };
    if verified {
        app.db.exec("UPDATE status_pages SET domain_verified = 1 WHERE id = ?", params![&id]).await?;
        org.audit(&app.db, "status_page.domain_verified", &id, json!({ "domain": domain })).await?;
        app.changed(&org.id, "status-pages", Some(&id));
    }
    Ok(Json(json!({ "verified": verified, "message": message })))
}

async fn txt_records(name: &str) -> std::result::Result<Vec<String>, String> {
    use hickory_resolver::proto::rr::RData;
    let resolver = hickory_resolver::TokioResolver::builder_tokio()
        .and_then(|b| b.build())
        .map_err(|e| e.to_string())?;
    match resolver.txt_lookup(format!("{name}.")).await {
        Ok(l) => Ok(l
            .answers()
            .iter()
            .filter_map(|r| match &r.data {
                RData::TXT(t) => {
                    Some(t.txt_data.iter().map(|b| String::from_utf8_lossy(b)).collect::<String>())
                }
                _ => None,
            })
            .collect()),
        Err(e) if e.is_no_records_found() => Ok(vec![]),
        Err(e) => Err(e.to_string()),
    }
}

pub async fn subscribers(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<Json<Page<Subscriber>>> {
    // Addresses of visitors are personal data; viewers do not need them.
    org.require(Scope::StatusPagesWrite)?;
    pages::get(&app, &org.id, &id).await?;
    let list = app
        .db
        .all(
            "SELECT * FROM subscribers WHERE page_id = ? ORDER BY created_at DESC LIMIT 10000",
            params![&id],
            |r| {
                Ok(Subscriber {
                    id: r.text("id")?,
                    email: r.text("email")?,
                    confirmed: r.bool("confirmed")?,
                    created_at: r.int("created_at")?,
                })
            },
        )
        .await?;
    Ok(Json(list.into()))
}

pub async fn delete_subscriber(
    State(app): State<App>,
    org: Org,
    Path((_, id, sid)): Path<(String, String, String)>,
) -> ApiResult<StatusCode> {
    org.require(Scope::StatusPagesWrite)?;
    pages::get(&app, &org.id, &id).await?;
    app.db.exec("DELETE FROM subscribers WHERE page_id = ? AND id = ?", params![&id, sid]).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn asset_row(r: &Row) -> Result<Asset> {
    let id = r.text("id")?;
    Ok(Asset {
        url: format!("/assets/{id}"),
        id,
        name: r.text("name")?,
        content_type: r.text("content_type")?,
        size: r.int("size")?,
        created_at: r.int("created_at")?,
    })
}

const ASSET_COLUMNS: &str = "id, name, content_type, size, created_at";

pub async fn assets(State(app): State<App>, org: Org) -> ApiResult<Json<Page<Asset>>> {
    org.require(Scope::StatusPagesRead)?;
    let list = app
        .db
        .all(
            &format!("SELECT {ASSET_COLUMNS} FROM assets WHERE org_id = ? ORDER BY id DESC"),
            params![&org.id],
            asset_row,
        )
        .await?;
    Ok(Json(list.into()))
}

/// The type follows from the content; the browser's claim is ignored.
fn sniff(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("image/png");
    }
    if b.starts_with(b"\xff\xd8\xff") {
        return Some("image/jpeg");
    }
    if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if b.len() > 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    let head = std::str::from_utf8(b).ok()?.trim_start_matches('\u{feff}').trim_start();
    ((head.starts_with("<svg") || head.starts_with("<?xml") || head.starts_with("<!--"))
        && head.contains("<svg"))
    .then_some("image/svg+xml")
}

/// First file field of a multipart form.
pub async fn read_file(form: &mut Multipart, limit: usize) -> Result<(String, Vec<u8>)> {
    let bad = |e: axum::extract::multipart::MultipartError| Error::field("file", e.body_text());
    while let Some(mut f) = form.next_field().await.map_err(bad)? {
        if f.name() != Some("file") {
            continue;
        }
        let name = clip(f.file_name().unwrap_or("file"), 200);
        let mut data = Vec::new();
        while let Some(c) = f.chunk().await.map_err(bad)? {
            if data.len() + c.len() > limit {
                return Err(Error::field("file", format!("must be at most {} MiB", limit / 1024 / 1024)));
            }
            data.extend_from_slice(&c);
        }
        return Ok((name, data));
    }
    Err(Error::field("file", "is missing"))
}

pub async fn upload_asset(
    State(app): State<App>,
    org: Org,
    mut form: Multipart,
) -> ApiResult<(StatusCode, Json<Asset>)> {
    org.require(Scope::StatusPagesWrite)?;
    let (name, data) = read_file(&mut form, MAX_ASSET).await?;
    let kind =
        sniff(&data).ok_or_else(|| Error::field("file", "must be a PNG, JPEG, WebP, GIF or SVG image"))?;
    let used = app
        .db
        .opt(
            &format!(
                "SELECT {} AS n FROM assets WHERE org_id = ?",
                app.db.dialect().int("COALESCE(SUM(size), 0)")
            ),
            params![&org.id],
            |r| r.int("n"),
        )
        .await?
        .unwrap_or(0);
    if used + data.len() as i64 > MAX_ASSETS_TOTAL {
        return Err(Error::field("file", "the image storage of this organisation is full").into());
    }
    let id = new_id("ast");
    app.db
        .exec(
            "INSERT INTO assets (id, org_id, name, content_type, size, data, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
            params![&id, &org.id, name, kind, data.len() as i64, data, now_ms()],
        )
        .await?;
    org.audit(&app.db, "asset.uploaded", &id, Value::Null).await?;
    let a = app
        .db
        .opt(&format!("SELECT {ASSET_COLUMNS} FROM assets WHERE id = ?"), params![&id], asset_row)
        .await?
        .ok_or(Error::NotFound("image"))?;
    Ok((StatusCode::CREATED, Json(a)))
}

pub async fn delete_asset(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    org.require(Scope::StatusPagesWrite)?;
    let used = app
        .db
        .count(
            "SELECT COUNT(*) AS n FROM status_pages p JOIN status_page_versions v ON v.page_id = p.id AND v.version = p.published_version \
             WHERE p.org_id = ? AND v.layout LIKE ?",
            params![&org.id, format!("%/assets/{id}%")],
        )
        .await?;
    if used > 0 {
        return Err(Error::Conflict("this image is shown on a published status page".into()).into());
    }
    app.db.exec("DELETE FROM assets WHERE org_id = ? AND id = ?", params![&org.id, &id]).await?;
    org.audit(&app.db, "asset.deleted", &id, Value::Null).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Public. IDs are random and images are meant for public pages.
pub async fn serve_asset(State(app): State<App>, Path(id): Path<String>) -> ApiResult<Response> {
    let found = app
        .db
        .opt("SELECT content_type, data FROM assets WHERE id = ?", params![id], |r| {
            Ok((r.text("content_type")?, r.blob("data")?))
        })
        .await?;
    let Some((kind, data)) = found else { return Err(Error::NotFound("image").into()) };
    if data.is_empty() {
        return Ok(bad_request("the image is empty"));
    }
    Ok((
        [
            (header::CONTENT_TYPE, kind),
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable".into()),
            // An SVG opened directly must not run scripts on this origin.
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; style-src 'unsafe-inline'; sandbox".into(),
            ),
        ],
        data,
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_are_recognised_by_content() {
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\nrest"), Some("image/png"));
        assert_eq!(sniff(b"<?xml version=\"1.0\"?>\n<svg xmlns=\"x\"/>"), Some("image/svg+xml"));
        assert_eq!(sniff(b"<html><svg></svg></html>"), None);
        assert_eq!(sniff(b"MZ\x90"), None);
    }

    #[test]
    fn slugs() {
        assert_eq!(valid_slug(" Acme-1 ").unwrap(), "acme-1");
        for bad in ["a", "-ab", "a b", "ä1", "a/b"] {
            assert!(valid_slug(bad).is_err(), "{bad}");
        }
    }
}
