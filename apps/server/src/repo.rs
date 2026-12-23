//! Queries shared by several services.

use std::collections::BTreeMap;

use monitorly_core::{
    Error, Result,
    model::{Monitor, MonitorStatus, OrgSettings, User},
    new_id, now_ms,
};
use monitorly_db::{Db, Param, Row, clip, json, params};
use serde_json::Value;

pub fn user_row(r: &Row) -> Result<User> {
    Ok(User {
        id: r.text("id")?,
        email: r.text("email")?,
        name: r.text("name")?,
        email_verified: r.bool("email_verified")?,
        totp_enabled: r.bool("totp_enabled")?,
        instance_admin: r.bool("instance_admin")?,
        disabled: r.bool("disabled")?,
        timezone: r.text("timezone")?,
        created_at: r.int("created_at")?,
        last_login_at: r.opt_int("last_login_at")?,
    })
}

pub async fn user(db: &Db, id: &str) -> Result<User> {
    db.opt("SELECT * FROM users WHERE id = ?", params![id], user_row).await?.ok_or(Error::Unauthenticated)
}

pub fn monitor_row(r: &Row) -> Result<Monitor> {
    Ok(Monitor {
        id: r.text("id")?,
        org_id: r.text("org_id")?,
        name: r.text("name")?,
        description: r.text("description")?,
        group_id: r.opt_text("group_id")?,
        tags: r.json("tags")?,
        spec: r.json("spec")?,
        settings: r.json("settings")?,
        enabled: r.bool("enabled")?,
        status: MonitorStatus::parse(&r.text("status")?).unwrap_or(MonitorStatus::Pending),
        status_since: r.int("status_since")?,
        last_check_at: r.opt_int("last_check_at")?,
        last_latency_ms: r.opt_float("last_latency_ms")?,
        last_message: r.text("last_message")?,
        last_details: r.json("last_details")?,
        created_at: r.int("created_at")?,
        updated_at: r.int("updated_at")?,
    })
}

pub async fn monitor(db: &Db, org: &str, id: &str) -> Result<Monitor> {
    db.opt("SELECT * FROM monitors WHERE org_id = ? AND id = ?", params![org, id], monitor_row)
        .await?
        .ok_or(Error::NotFound("monitor"))
}

/// `?, ?, ?` with the matching parameters, for `IN (...)`. An empty list matches nothing.
pub fn in_list(values: &[String]) -> (String, Vec<Param>) {
    if values.is_empty() {
        return ("NULL".into(), vec![]);
    }
    (vec!["?"; values.len()].join(", "), values.iter().map(Param::from).collect())
}

/// Rejects references to monitors of other organisations.
pub async fn own_monitors(db: &Db, org: &str, ids: &[String]) -> Result<()> {
    if ids.len() > 1000 {
        return Err(Error::field("monitor_ids", "has too many entries"));
    }
    let unique: std::collections::BTreeSet<_> = ids.iter().collect();
    let (marks, mut args) = in_list(ids);
    args.insert(0, org.into());
    let n = db
        .count(&format!("SELECT COUNT(*) AS n FROM monitors WHERE org_id = ? AND id IN ({marks})"), args)
        .await?;
    if n == unique.len() as i64 {
        Ok(())
    } else {
        Err(Error::field("monitor_ids", "contains an unknown monitor"))
    }
}

pub async fn monitor_names(db: &Db, org: &str) -> Result<BTreeMap<String, String>> {
    let rows = db
        .all("SELECT id, name FROM monitors WHERE org_id = ?", params![org], |r| {
            Ok((r.text("id")?, r.text("name")?))
        })
        .await?;
    Ok(rows.into_iter().collect())
}

pub async fn org_settings(db: &Db, org: &str) -> Result<OrgSettings> {
    db.opt("SELECT settings FROM orgs WHERE id = ?", params![org], |r| r.json("settings"))
        .await?
        .ok_or(Error::NotFound("organisation"))
}

pub struct Audit<'a> {
    pub org: Option<&'a str>,
    pub actor: &'a str,
    pub ip: &'a str,
    pub action: &'a str,
    pub target: &'a str,
    pub details: Value,
}

impl Audit<'_> {
    pub async fn write(self, db: &Db) -> Result<()> {
        db.exec(
            "INSERT INTO audit_log (id, org_id, at, actor, action, target, ip, details) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                new_id("aud"),
                self.org,
                now_ms(),
                clip(self.actor, 254),
                self.action,
                clip(self.target, 255),
                self.ip,
                json(&self.details),
            ],
        )
        .await
        .map(drop)
    }
}

impl crate::auth::Org {
    /// Records an action of the caller in this organisation.
    pub async fn audit(&self, db: &Db, action: &str, target: &str, details: Value) -> Result<()> {
        Audit {
            org: Some(&self.id),
            actor: &self.auth.user.email,
            ip: &self.auth.ip,
            action,
            target,
            details,
        }
        .write(db)
        .await
    }
}
