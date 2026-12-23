//! Published status pages: lookup, access and cached live data.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use monitorly_core::{Error, Result, model::StatusPage};
use monitorly_db::{Param, Row, params};
use monitorly_security::token;
use monitorly_status_pages::{data::PageData, schema::Layout};
use serde_json::Value;

use super::page_data;
use crate::state::App;

/// How stale a public page may be. One build serves all visitors in between.
const TTL: Duration = Duration::from_secs(15);

type Slot = Arc<tokio::sync::Mutex<Option<(Instant, i64, Arc<Published>)>>>;

#[derive(Default)]
pub struct PageCache {
    slots: Mutex<HashMap<String, (String, Slot)>>,
}

impl PageCache {
    pub fn invalidate_org(&self, org: &str) {
        self.slots.lock().unwrap_or_else(|e| e.into_inner()).retain(|_, (o, _)| o != org);
    }
}

pub struct Published {
    pub layout: Layout,
    pub data: PageData,
}

/// Columns needed to serve a page.
#[derive(Debug, Clone)]
pub struct Page {
    pub id: String,
    pub org_id: String,
    pub name: String,
    pub slug: String,
    pub custom_domain: Option<String>,
    pub domain_verified: bool,
    pub access: String,
    pub password_hash: Option<String>,
    pub indexable: bool,
    pub version: Option<i64>,
}

fn page_row(r: &Row) -> Result<Page> {
    Ok(Page {
        id: r.text("id")?,
        org_id: r.text("org_id")?,
        name: r.text("name")?,
        slug: r.text("slug")?,
        custom_domain: r.opt_text("custom_domain")?,
        domain_verified: r.bool("domain_verified")?,
        access: r.text("access")?,
        password_hash: r.opt_text("password_hash")?,
        indexable: r.bool("indexable")?,
        version: r.opt_int("published_version")?,
    })
}

async fn find(app: &App, filter: &str, value: &str) -> Result<Option<Page>> {
    app.db.opt(&format!("SELECT * FROM status_pages WHERE {filter}"), params![value], page_row).await
}

pub async fn by_slug(app: &App, slug: &str) -> Result<Option<Page>> {
    find(app, "slug = ?", slug).await
}

/// Only verified domains are served; otherwise anyone could claim a name that points here.
pub async fn by_domain(app: &App, host: &str) -> Result<Option<Page>> {
    find(app, "domain_verified = 1 AND custom_domain = ?", &host.to_ascii_lowercase()).await
}

impl Page {
    pub fn url(&self, app: &App) -> String {
        match &self.custom_domain {
            Some(d) if self.domain_verified => format!("https://{d}"),
            _ => app.link(&format!("/status/{}", self.slug)),
        }
    }
}

pub async fn published(app: &App, page: &Page) -> Result<Option<Arc<Published>>> {
    let Some(version) = page.version else { return Ok(None) };
    let slot = {
        let mut slots = app.pages.slots.lock().unwrap_or_else(|e| e.into_inner());
        slots.entry(page.id.clone()).or_insert_with(|| (page.org_id.clone(), Slot::default())).1.clone()
    };
    // The lock is held while building, so a burst of visitors triggers one build.
    let mut slot = slot.lock().await;
    if let Some((at, v, p)) = &*slot
        && at.elapsed() < TTL
        && *v == version
    {
        return Ok(Some(p.clone()));
    }
    let layout = app
        .db
        .opt(
            "SELECT layout FROM status_page_versions WHERE page_id = ? AND version = ?",
            params![&page.id, version],
            |r| r.json::<Value>("layout"),
        )
        .await?
        .ok_or(Error::NotFound("status page version"))?;
    let layout = monitorly_status_pages::normalise(layout)?;
    let data = page_data::build(app, &page.org_id, Some(&page.id), &layout).await?;
    let p = Arc::new(Published { layout, data });
    *slot = Some((Instant::now(), version, p.clone()));
    Ok(Some(p))
}

/// Pages whose published layout shows a monitor; automatic incidents appear there.
pub async fn showing_monitor(app: &App, org: &str, monitor: &str) -> Result<Vec<String>> {
    app.db
        .all(
            "SELECT p.id AS id FROM status_pages p JOIN status_page_versions v ON v.page_id = p.id AND v.version = p.published_version \
             WHERE p.org_id = ? AND v.layout LIKE ?",
            params![org, format!("%\"{monitor}\"%")],
            |r| r.text("id"),
        )
        .await
}

pub struct PublicInfo {
    pub id: String,
    pub name: String,
    pub url: String,
    base: String,
}

pub async fn public_info(app: &App, id: &str) -> Result<Option<PublicInfo>> {
    let page = find(app, "id = ?", id).await?;
    Ok(page.filter(|p| p.version.is_some()).map(|p| {
        let url = p.url(app);
        PublicInfo { base: url.clone(), id: p.id, name: p.name, url }
    }))
}

/// Unsubscribe links carry a signature instead of a stored token, so every mail can include one.
pub fn unsubscribe_token(app: &App, subscriber: &str) -> String {
    let s = token::sign(app.vault.signing_key(), 0, format!("unsubscribe:{subscriber}").as_bytes());
    format!("{subscriber}.{}", &s[3..])
}

pub fn verify_unsubscribe(app: &App, t: &str) -> Option<String> {
    let (id, _) = t.split_once('.')?;
    token::constant_time_eq(unsubscribe_token(app, id).as_bytes(), t.as_bytes()).then(|| id.to_owned())
}

pub fn unsubscribe_url(app: &App, page: &PublicInfo, subscriber: &str) -> String {
    format!("{}/unsubscribe?token={}", page.base, unsubscribe_token(app, subscriber))
}

/// Full resource for the management API.
pub async fn query(app: &App, tail: &str, args: Vec<Param>) -> Result<Vec<StatusPage>> {
    app.db
        .all(
            &format!(
                "SELECT p.*, (SELECT COUNT(*) FROM subscribers s WHERE s.page_id = p.id AND s.confirmed = 1) AS subscriber_count, \
                 (SELECT v.created_at FROM status_page_versions v WHERE v.page_id = p.id AND v.version = p.published_version) AS version_at \
                 FROM status_pages p {tail}"
            ),
            args,
            |r| {
                let draft_updated_at = r.int("draft_updated_at")?;
                Ok(StatusPage {
                    id: r.text("id")?,
                    name: r.text("name")?,
                    slug: r.text("slug")?,
                    custom_domain: r.opt_text("custom_domain")?,
                    domain_verified: r.bool("domain_verified")?,
                    domain_token: r.text("domain_token")?,
                    access: r.text("access")?,
                    indexable: r.bool("indexable")?,
                    draft: r.json("draft")?,
                    draft_updated_at,
                    published_version: r.opt_int("published_version")?,
                    published_at: r.opt_int("published_at")?,
                    has_unpublished_changes: r.opt_int("version_at")?.is_none_or(|v| draft_updated_at > v),
                    subscriber_count: r.int("subscriber_count")?,
                    created_at: r.int("created_at")?,
                })
            },
        )
        .await
}

pub async fn get(app: &App, org: &str, id: &str) -> Result<StatusPage> {
    query(app, "WHERE p.org_id = ? AND p.id = ?", params![org, id])
        .await?
        .pop()
        .ok_or(Error::NotFound("status page"))
}
