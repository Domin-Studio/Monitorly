//! Re-encrypts everything with the newest master key, so an old key can be retired.

use monitorly_core::Result;
use monitorly_db::{Db, json, params};
use monitorly_security::Vault;
use serde_json::Value;

use crate::settings::InstanceSettings;

/// Returns how many values were re-encrypted.
pub async fn run(db: &Db, vault: &Vault) -> Result<u64> {
    let mut n = 0;
    let fresh = |stored: &str, context: &str| -> Result<Option<String>> {
        if !vault.is_stale(stored) {
            return Ok(None);
        }
        vault.encrypt(&vault.decrypt(stored, context)?, context).map(Some)
    };
    type Context = fn(&str) -> String;
    let columns: [(&str, &str, &str, Context); 3] = [
        ("secrets", "value", "1 = 1", |id| super::secrets::context(id)),
        ("monitors", "signing_secret", "signing_secret IS NOT NULL", |id| {
            crate::api::monitors::signing_context(id)
        }),
        ("users", "totp_secret", "totp_secret IS NOT NULL", |id| crate::api::account::totp_context(id)),
    ];
    for (table, column, filter, context) in columns {
        let rows = db
            .all(&format!("SELECT id, {column} AS sealed FROM {table} WHERE {filter}"), vec![], |r| {
                Ok((r.text("id")?, r.text("sealed")?))
            })
            .await?;
        for (id, sealed) in rows {
            if let Some(new) = fresh(&sealed, &context(&id))? {
                n += db
                    .exec(&format!("UPDATE {table} SET {column} = ? WHERE id = ?"), params![new, id])
                    .await?;
            }
        }
    }
    // Unsent mail, which is stored encrypted as a whole.
    let mails = db
        .all(
            "SELECT id, body FROM deliveries WHERE channel_id = 'mail' AND status = 'pending'",
            vec![],
            |r| Ok((r.text("id")?, r.text("body")?)),
        )
        .await?;
    for (id, body) in mails {
        if let Some(new) = fresh(&body, super::mail::CONTEXT)? {
            n += db.exec("UPDATE deliveries SET body = ? WHERE id = ?", params![new, id]).await?;
        }
    }
    for (table, column, prefix) in [("channels", "config", "channel"), ("plugins", "settings", "plugin")] {
        let rows = db
            .all(&format!("SELECT id, {column} AS body FROM {table}"), vec![], |r| {
                Ok((r.text("id")?, r.json::<Value>("body")?))
            })
            .await?;
        for (id, mut body) in rows {
            let mut changed = false;
            for (field, v) in body.as_object_mut().into_iter().flatten() {
                let Some(sealed) = v.as_str().and_then(|s| s.strip_prefix("sealed:")) else { continue };
                if let Some(new) = fresh(sealed, &format!("{prefix}:{id}:{field}"))? {
                    *v = format!("sealed:{new}").into();
                    changed = true;
                    n += 1;
                }
            }
            if changed {
                db.exec(&format!("UPDATE {table} SET {column} = ? WHERE id = ?"), params![json(&body), id])
                    .await?;
            }
        }
    }
    let s = InstanceSettings::load(db, vault).await?;
    if s.smtp.as_ref().is_some_and(|m| !m.password.is_empty()) {
        s.save(db, vault).await?;
        n += 1;
    }
    Ok(n)
}
