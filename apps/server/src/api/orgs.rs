//! Organisations, members, invitations, API tokens and the audit log.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use monitorly_core::{
    Error, Result,
    model::{ApiToken, AuditEntry, Invitation, Member, OrgSettings, Organisation, Page},
    new_id, now_ms,
    permission::{Role, Scope},
};
use monitorly_db::{Tx, json, params};
use monitorly_notifications::email_templates;
use monitorly_security::token;
use serde::Deserialize;
use serde_json::{Value, json};

use super::account::normalise_email;
use crate::{
    auth::{Auth, Org},
    http::{ApiResult, Body, Paging, Query},
    services::mail,
    state::App,
};

pub fn valid_name(name: &str, max: usize) -> Result<String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > max || n.chars().any(char::is_control) {
        return Err(Error::field("name", format!("must have between 1 and {max} characters")));
    }
    Ok(n.to_owned())
}

pub async fn of_user(app: &App, user: &str) -> Result<Vec<Organisation>> {
    app.db
        .all(
            "SELECT o.id AS id, o.name AS name, o.slug AS slug, o.settings AS settings, o.created_at AS created_at, m.role AS role \
             FROM orgs o JOIN members m ON m.org_id = o.id WHERE m.user_id = ? ORDER BY o.created_at",
            params![user],
            |r| {
                Ok(Organisation {
                    id: r.text("id")?,
                    name: r.text("name")?,
                    slug: r.text("slug")?,
                    settings: r.json("settings")?,
                    created_at: r.int("created_at")?,
                    role: Role::parse(&r.text("role")?),
                })
            },
        )
        .await
}

pub fn slugify(name: &str) -> String {
    let mut s = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c);
        } else if !s.is_empty() && !s.ends_with('-') {
            s.push('-');
        }
    }
    let s: String = s.trim_end_matches('-').chars().take(40).collect();
    if s.is_empty() { "org".into() } else { s }
}

pub async fn create_org(app: &App, name: &str, owner: &str) -> Result<String> {
    let name = valid_name(name, 120)?;
    let id = new_id("org");
    let now = now_ms();
    let slug = format!("{}-{}", slugify(&name), &id[id.len() - 6..]);
    let mut tx = app.db.begin().await?;
    tx.exec(
        "INSERT INTO orgs (id, name, slug, settings, created_at) VALUES (?, ?, ?, ?, ?)",
        params![&id, name, slug, json(&OrgSettings::default()), now],
    )
    .await?;
    tx.exec(
        "INSERT INTO members (org_id, user_id, role, joined_at) VALUES (?, ?, 'owner', ?)",
        params![&id, owner, now],
    )
    .await?;
    tx.commit().await?;
    Ok(id)
}

pub async fn join(app: &App, org: &str, user: &str, role: Role) -> Result<()> {
    app.db
        .exec(
            "INSERT INTO members (org_id, user_id, role, joined_at) VALUES (?, ?, ?, ?)",
            params![org, user, role.as_str(), now_ms()],
        )
        .await
        .map(drop)
        .map_err(|e| match e {
            Error::Conflict(_) => Error::Conflict("you are already a member".into()),
            e => e,
        })
}

#[derive(Deserialize)]
pub struct NameOnly {
    name: String,
}

pub async fn create(
    State(app): State<App>,
    auth: Auth,
    Body(b): Body<NameOnly>,
) -> ApiResult<(StatusCode, Json<Organisation>)> {
    auth.session()?;
    if of_user(&app, &auth.user.id).await?.len() >= 100 {
        return Err(Error::Conflict("you are a member of too many organisations".into()).into());
    }
    let id = create_org(&app, &b.name, &auth.user.id).await?;
    Ok((StatusCode::CREATED, Json(find(&app, &auth.user.id, &id).await?)))
}

async fn find(app: &App, user: &str, id: &str) -> Result<Organisation> {
    of_user(app, user).await?.into_iter().find(|o| o.id == id).ok_or(Error::NotFound("organisation"))
}

pub async fn show(State(app): State<App>, org: Org) -> ApiResult<Json<Organisation>> {
    Ok(Json(find(&app, &org.auth.user.id, &org.id).await?))
}

#[derive(Deserialize)]
pub struct UpdateOrg {
    name: Option<String>,
    settings: Option<Value>,
}

pub async fn update(
    State(app): State<App>,
    org: Org,
    Body(b): Body<UpdateOrg>,
) -> ApiResult<Json<Organisation>> {
    let current = find(&app, &org.auth.user.id, &org.id).await?;
    let mut settings = serde_json::to_value(&current.settings).map_err(|e| Error::Internal(e.to_string()))?;
    if let Some(Value::Object(patch)) = b.settings {
        // Editors may arrange the overview; everything else needs an administrator.
        let layout_only = b.name.is_none() && patch.keys().all(|k| k == "overview_layout");
        org.require(if layout_only { Scope::MonitorsWrite } else { Scope::OrgWrite })?;
        for (k, v) in patch {
            settings[k] = v;
        }
    } else {
        org.require(Scope::OrgWrite)?;
    }
    let settings: OrgSettings =
        serde_json::from_value(settings).map_err(|e| Error::field("settings", e.to_string()))?;
    if json(&settings.overview_layout).len() > 64 * 1024 {
        return Err(Error::field("settings", "the overview layout is too large").into());
    }
    for (field, days) in [
        ("raw_retention_days", settings.raw_retention_days),
        ("hourly_retention_days", settings.hourly_retention_days),
        ("daily_retention_days", settings.daily_retention_days),
    ] {
        if !(1..=3650).contains(&days) {
            return Err(Error::field(field, "must be between 1 and 3650").into());
        }
    }
    if settings.dashboard_theme != current.settings.dashboard_theme {
        super::themes::check_default(&app, &org.id, &settings.dashboard_theme).await?;
    }
    let name = valid_name(&b.name.unwrap_or(current.name), 120)?;
    app.db
        .exec("UPDATE orgs SET name = ?, settings = ? WHERE id = ?", params![&name, json(&settings), &org.id])
        .await?;
    org.audit(&app.db, "organisation.updated", &org.id, Value::Null).await?;
    app.changed(&org.id, "organisation", None);
    Ok(Json(find(&app, &org.auth.user.id, &org.id).await?))
}

/// Everything that belongs to an organisation: `(table, column)` pairs, children first.
const OWNED: &[(&str, &str)] = &[
    ("secrets", "org_id"),
    ("monitor_groups", "org_id"),
    ("agents", "org_id"),
    ("events", "org_id"),
    ("incidents", "org_id"),
    ("maintenance", "org_id"),
    ("channels", "org_id"),
    ("rules", "org_id"),
    ("deliveries", "org_id"),
    ("status_pages", "org_id"),
    ("assets", "org_id"),
    ("themes", "org_id"),
    ("custom_providers", "org_id"),
    ("provider_subscriptions", "org_id"),
    ("automations", "org_id"),
    ("invitations", "org_id"),
    ("api_tokens", "org_id"),
    ("members", "org_id"),
    ("orgs", "id"),
];

pub async fn delete(State(app): State<App>, org: Org) -> ApiResult<StatusCode> {
    org.auth.session()?;
    if org.role != Role::Owner {
        return Err(Error::Forbidden("only an owner can delete the organisation".into()).into());
    }
    let monitors =
        app.db.all("SELECT id FROM monitors WHERE org_id = ?", params![&org.id], |r| r.text("id")).await?;
    for m in &monitors {
        super::monitors::delete_monitor(&app, &org.id, m).await?;
    }
    let agents =
        app.db.all("SELECT id FROM agents WHERE org_id = ?", params![&org.id], |r| r.text("id")).await?;
    for a in &agents {
        app.agents.disconnect(a, "the organisation was deleted");
    }
    let mut tx = app.db.begin().await?;
    for sql in [
        "DELETE FROM agent_metrics WHERE agent_id IN (SELECT id FROM agents WHERE org_id = ?)",
        "DELETE FROM incident_updates WHERE incident_id IN (SELECT id FROM incidents WHERE org_id = ?)",
        "DELETE FROM status_page_versions WHERE page_id IN (SELECT id FROM status_pages WHERE org_id = ?)",
        "DELETE FROM subscribers WHERE page_id IN (SELECT id FROM status_pages WHERE org_id = ?)",
        "DELETE FROM automation_runs WHERE automation_id IN (SELECT id FROM automations WHERE org_id = ?)",
        "DELETE FROM provider_incidents WHERE provider_id IN (SELECT id FROM custom_providers WHERE org_id = ?)",
    ] {
        tx.exec(sql, params![&org.id]).await?;
    }
    for (table, column) in OWNED {
        tx.exec(&format!("DELETE FROM {table} WHERE {column} = ?"), params![&org.id]).await?;
    }
    tx.commit().await?;
    org.audit(&app.db, "organisation.deleted", &org.id, Value::Null).await?;
    app.pages.invalidate_org(&org.id);
    app.maintenance.notify_one();
    Ok(StatusCode::NO_CONTENT)
}

pub async fn members(State(app): State<App>, org: Org) -> ApiResult<Json<Page<Member>>> {
    // Members see each other; tokens need the scope.
    if org.auth.session().is_err() {
        org.require(Scope::MembersRead)?;
    }
    let list = app
        .db
        .all(
            "SELECT u.id AS user_id, u.email AS email, u.name AS name, m.role AS role, m.joined_at AS joined_at \
             FROM members m JOIN users u ON u.id = m.user_id WHERE m.org_id = ? ORDER BY m.joined_at",
            params![&org.id],
            |r| {
                Ok(Member {
                    user_id: r.text("user_id")?,
                    email: r.text("email")?,
                    name: r.text("name")?,
                    role: Role::parse(&r.text("role")?).unwrap_or(Role::Viewer),
                    joined_at: r.int("joined_at")?,
                })
            },
        )
        .await?;
    Ok(Json(list.into()))
}

#[derive(Deserialize)]
pub struct RoleOnly {
    role: Role,
}

async fn target_role(tx: &mut Tx, org: &str, user: &str) -> Result<Role> {
    tx.opt("SELECT role FROM members WHERE org_id = ? AND user_id = ?", params![org, user], |r| {
        r.text("role")
    })
    .await?
    .and_then(|r| Role::parse(&r))
    .ok_or(Error::NotFound("member"))
}

/// Starts a change to the members of an organisation. Changes run one after another, so two owners
/// cannot remove each other at the same moment.
async fn lock_members(app: &App, org: &str) -> Result<Tx> {
    let mut tx = app.db.begin().await?;
    tx.exec("UPDATE orgs SET name = name WHERE id = ?", params![org]).await?;
    Ok(tx)
}

/// An organisation always keeps at least one owner. Call after the change and before the commit.
async fn keep_an_owner(tx: &mut Tx, org: &str) -> Result<()> {
    let owner = tx
        .opt("SELECT user_id FROM members WHERE org_id = ? AND role = 'owner' LIMIT 1", params![org], |r| {
            r.text("user_id")
        })
        .await?;
    if owner.is_some() {
        Ok(())
    } else {
        Err(Error::Conflict("the organisation needs at least one owner".into()))
    }
}

pub async fn update_member(
    State(app): State<App>,
    org: Org,
    Path((_, user)): Path<(String, String)>,
    Body(b): Body<RoleOnly>,
) -> ApiResult<StatusCode> {
    org.require(Scope::MembersWrite)?;
    let mut tx = lock_members(&app, &org.id).await?;
    let old = target_role(&mut tx, &org.id, &user).await?;
    // Nobody can hand out or take away more power than they hold.
    if old > org.role || b.role > org.role {
        return Err(Error::Forbidden("this role is above your own".into()).into());
    }
    tx.exec(
        "UPDATE members SET role = ? WHERE org_id = ? AND user_id = ?",
        params![b.role.as_str(), &org.id, &user],
    )
    .await?;
    keep_an_owner(&mut tx, &org.id).await?;
    tx.commit().await?;
    org.audit(&app.db, "member.role_changed", &user, json!({ "from": old, "to": b.role })).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn remove_member(
    State(app): State<App>,
    org: Org,
    Path((_, user)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    let leaving = user == org.auth.user.id && org.auth.session().is_ok();
    if !leaving {
        org.require(Scope::MembersWrite)?;
    }
    let mut tx = lock_members(&app, &org.id).await?;
    let old = target_role(&mut tx, &org.id, &user).await?;
    if old > org.role {
        return Err(Error::Forbidden("this role is above your own".into()).into());
    }
    tx.exec("DELETE FROM members WHERE org_id = ? AND user_id = ?", params![&org.id, &user]).await?;
    tx.exec("DELETE FROM api_tokens WHERE org_id = ? AND user_id = ?", params![&org.id, &user]).await?;
    keep_an_owner(&mut tx, &org.id).await?;
    tx.commit().await?;
    org.audit(&app.db, "member.removed", &user, Value::Null).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn invitations(State(app): State<App>, org: Org) -> ApiResult<Json<Page<Invitation>>> {
    org.require(Scope::MembersRead)?;
    let list = app
        .db
        .all(
            "SELECT * FROM invitations WHERE org_id = ? AND expires_at > ? ORDER BY created_at DESC",
            params![&org.id, now_ms()],
            |r| {
                Ok(Invitation {
                    id: r.text("id")?,
                    email: r.text("email")?,
                    role: Role::parse(&r.text("role")?).unwrap_or(Role::Viewer),
                    invited_by: r.text("invited_by")?,
                    created_at: r.int("created_at")?,
                    expires_at: r.int("expires_at")?,
                })
            },
        )
        .await?;
    Ok(Json(list.into()))
}

#[derive(Deserialize)]
pub struct NewInvitation {
    email: String,
    role: Role,
}

pub async fn invite(
    State(app): State<App>,
    org: Org,
    Body(b): Body<NewInvitation>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    org.require(Scope::MembersWrite)?;
    app.limiter.check(&format!("invite:{}", org.id), 50, std::time::Duration::from_secs(3600))?;
    if b.role > org.role {
        return Err(Error::Forbidden("this role is above your own".into()).into());
    }
    let email = normalise_email(&b.email)?;
    let member = app
        .db
        .count(
            "SELECT COUNT(*) AS n FROM members m JOIN users u ON u.id = m.user_id WHERE m.org_id = ? AND u.email = ?",
            params![&org.id, &email],
        )
        .await?;
    if member > 0 {
        return Err(Error::Conflict("this person is already a member".into()).into());
    }
    let t = token::generate("miv");
    let now = now_ms();
    let i = Invitation {
        id: new_id("inv"),
        email,
        role: b.role,
        invited_by: org.auth.user.name.clone(),
        created_at: now,
        expires_at: now + 7 * 86_400_000,
    };
    app.db.exec("DELETE FROM invitations WHERE org_id = ? AND email = ?", params![&org.id, &i.email]).await?;
    app.db
        .exec(
            "INSERT INTO invitations (id, org_id, email, role, token_hash, invited_by, created_at, expires_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            params![&i.id, &org.id, &i.email, i.role.as_str(), t.hash, &i.invited_by, i.created_at, i.expires_at],
        )
        .await?;
    let url = app.link(&format!("/invite?token={}", t.plain));
    let name = find(&app, &org.auth.user.id, &org.id).await?.name;
    let content = email_templates::organisation_invitation(
        "Monitorly",
        &name,
        &i.invited_by,
        i.role.as_str(),
        &url,
        i.expires_at,
    );
    mail::queue(&app, &i.email, content, None).await?;
    org.audit(&app.db, "member.invited", &i.email, json!({ "role": i.role })).await?;
    Ok((StatusCode::CREATED, Json(json!({ "invitation": i, "url": url }))))
}

pub async fn revoke_invitation(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    org.require(Scope::MembersWrite)?;
    app.db.exec("DELETE FROM invitations WHERE org_id = ? AND id = ?", params![&org.id, id]).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn token_row(r: &monitorly_db::Row) -> Result<ApiToken> {
    Ok(ApiToken {
        id: r.text("id")?,
        name: r.text("name")?,
        prefix: r.text("prefix")?,
        scopes: r.json("scopes")?,
        created_by: r.text("email")?,
        created_at: r.int("created_at")?,
        expires_at: r.opt_int("expires_at")?,
        last_used_at: r.opt_int("last_used_at")?,
    })
}

const TOKEN_SQL: &str = "SELECT t.id AS id, t.name AS name, t.prefix AS prefix, t.scopes AS scopes, u.email AS email, t.created_at AS created_at, \
     t.expires_at AS expires_at, t.last_used_at AS last_used_at FROM api_tokens t JOIN users u ON u.id = t.user_id";

/// Members manage their own tokens; administrators see all of them.
pub async fn tokens(State(app): State<App>, org: Org) -> ApiResult<Json<Page<ApiToken>>> {
    org.auth.session()?;
    let list = if org.role >= Role::Admin {
        app.db
            .all(
                &format!("{TOKEN_SQL} WHERE t.org_id = ? ORDER BY t.created_at DESC"),
                params![&org.id],
                token_row,
            )
            .await?
    } else {
        app.db
            .all(
                &format!("{TOKEN_SQL} WHERE t.org_id = ? AND t.user_id = ? ORDER BY t.created_at DESC"),
                params![&org.id, &org.auth.user.id],
                token_row,
            )
            .await?
    };
    Ok(Json(list.into()))
}

#[derive(Deserialize)]
pub struct NewToken {
    name: String,
    scopes: Vec<String>,
    expires_at: Option<i64>,
}

pub async fn create_token(
    State(app): State<App>,
    org: Org,
    Body(b): Body<NewToken>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    org.auth.session()?;
    let name = valid_name(&b.name, 120)?;
    if b.scopes.is_empty() {
        return Err(Error::field("scopes", "select at least one permission").into());
    }
    for s in &b.scopes {
        let scope = Scope::parse(s)
            .ok_or_else(|| Error::field("scopes", format!("`{s}` is not a known permission")))?;
        if !org.role.allows(scope) {
            return Err(Error::field("scopes", format!("your role does not include `{s}`")).into());
        }
    }
    if b.expires_at.is_some_and(|e| e <= now_ms()) {
        return Err(Error::field("expires_at", "must be in the future").into());
    }
    let t = token::generate("mly");
    let id = new_id("tok");
    app.db
        .exec(
            "INSERT INTO api_tokens (id, org_id, user_id, name, prefix, token_hash, scopes, created_at, expires_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![&id, &org.id, &org.auth.user.id, name, t.prefix, t.hash, json(&b.scopes), now_ms(), b.expires_at],
        )
        .await?;
    org.audit(&app.db, "api_token.created", &id, json!({ "scopes": b.scopes })).await?;
    let api_token = app.db.opt(&format!("{TOKEN_SQL} WHERE t.id = ?"), params![&id], token_row).await?;
    Ok((StatusCode::CREATED, Json(json!({ "token": t.plain, "api_token": api_token }))))
}

pub async fn delete_token(
    State(app): State<App>,
    org: Org,
    Path((_, id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    org.auth.session()?;
    let (sql, mut args) = ("DELETE FROM api_tokens WHERE org_id = ? AND id = ?", params![&org.id, &id]);
    let n = if org.role >= Role::Admin {
        app.db.exec(sql, args).await?
    } else {
        args.push((&org.auth.user.id).into());
        app.db.exec(&format!("{sql} AND user_id = ?"), args).await?
    };
    if n == 0 {
        return Err(Error::NotFound("token").into());
    }
    org.audit(&app.db, "api_token.deleted", &id, Value::Null).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct AuditFilter {
    action: Option<String>,
    actor: Option<String>,
    cursor: Option<String>,
    limit: Option<u32>,
}

pub async fn audit_log(
    State(app): State<App>,
    org: Org,
    Query(f): Query<AuditFilter>,
) -> ApiResult<Json<Page<AuditEntry>>> {
    org.require(Scope::AuditRead)?;
    let paging = Paging { cursor: f.cursor, limit: f.limit };
    let (mut sql, mut args) = ("SELECT * FROM audit_log WHERE org_id = ?".to_owned(), params![&org.id]);
    for (column, value) in [("action", f.action), ("actor", f.actor)] {
        if let Some(v) = value.filter(|v| !v.is_empty()) {
            sql.push_str(&format!(" AND {column} LIKE ?"));
            args.push(format!("%{v}%").into());
        }
    }
    if let Some(c) = &paging.cursor {
        sql.push_str(" AND id < ?");
        args.push(c.into());
    }
    sql.push_str(" ORDER BY id DESC LIMIT ?");
    args.push((paging.limit() + 1).into());
    let rows = app
        .db
        .all(&sql, args, |r| {
            Ok(AuditEntry {
                id: r.text("id")?,
                at: r.int("at")?,
                actor: r.text("actor")?,
                action: r.text("action")?,
                target: r.text("target")?,
                ip: r.text("ip")?,
                details: r.json("details")?,
            })
        })
        .await?;
    Ok(Json(paging.page(rows, |e| e.id.clone())))
}

#[cfg(test)]
mod tests {
    #[test]
    fn slugs() {
        assert_eq!(super::slugify("Domin Studio!"), "domin-studio");
        assert_eq!(super::slugify("日本"), "org");
    }
}
