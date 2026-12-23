//! Credential vault operations: storing monitor credentials, resolving references at check time.

use monitorly_core::{Error, Result, check::CheckSpec, model::Secret, new_id, now_ms};
use monitorly_db::{Row, Tx, params};
use monitorly_engine::template;
use monitorly_security::Redactor;
use serde_json::Value;

use crate::state::App;

pub fn row(r: &Row) -> Result<Secret> {
    Ok(Secret {
        id: r.text("id")?,
        name: r.text("name")?,
        description: r.text("description")?,
        source: r.text("source")?,
        monitor_id: r.opt_text("monitor_id")?,
        version: r.int("version")?,
        created_at: r.int("created_at")?,
        updated_at: r.int("updated_at")?,
        last_used_at: r.opt_int("last_used_at")?,
    })
}

/// Binds a ciphertext to its row.
pub fn context(secret_id: &str) -> String {
    format!("secret:{secret_id}")
}

/// Only variables with this prefix can be referenced, so the vault cannot read the server's own
/// configuration such as the master key.
pub const ENV_PREFIX: &str = "MONITORLY_SECRET_";

fn is_reference(value: &str) -> bool {
    value.contains("{{secret:") || value.contains("{{ secret:")
}

/// Fields of a spec that belong in the vault. A plugin declares its own in the configuration schema.
fn sensitive<'a>(app: &App, spec: &'a mut CheckSpec) -> Vec<(String, &'a mut String)> {
    let CheckSpec::Plugin(p) = spec else { return spec.sensitive_fields_mut() };
    let schema = app.plugins.config_schema(&p.plugin_id, "monitor.check", None).unwrap_or_default();
    let names = monitorly_plugins::schema::password_fields(&schema);
    let Some(config) = p.config.as_object_mut() else { return vec![] };
    config
        .iter_mut()
        .filter(|(k, _)| names.contains(k))
        .filter_map(|(k, v)| match v {
            Value::String(s) => Some((k.clone(), s)),
            _ => None,
        })
        .collect()
}

/// Moves plaintext credentials of a spec into the vault and replaces them with references.
pub async fn store_spec(
    app: &App,
    tx: &mut Tx,
    org: &str,
    monitor_id: &str,
    spec: &mut CheckSpec,
) -> Result<()> {
    let now = now_ms();
    for (label, value) in sensitive(app, spec) {
        if value.is_empty() || is_reference(value) {
            continue;
        }
        let name = format!("monitor.{monitor_id}.{label}");
        let existing = tx
            .opt("SELECT id FROM secrets WHERE org_id = ? AND name = ?", params![org, &name], |r| {
                r.text("id")
            })
            .await?;
        match existing {
            Some(id) => {
                let sealed = app.vault.encrypt(value, &context(&id))?;
                tx.exec(
                    "UPDATE secrets SET value = ?, version = version + 1, updated_at = ? WHERE id = ?",
                    params![sealed, now, id],
                )
                .await?;
            }
            None => {
                let id = new_id("sec");
                let sealed = app.vault.encrypt(value, &context(&id))?;
                tx.exec(
                    "INSERT INTO secrets (id, org_id, name, description, source, value, monitor_id, version, created_at, updated_at) \
                     VALUES (?, ?, ?, 'Stored with the monitor', 'value', ?, ?, 1, ?, ?)",
                    params![id, org, &name, sealed, monitor_id, now, now],
                )
                .await?;
            }
        }
        *value = format!("{{{{secret:{name}}}}}");
    }
    // Drop credentials the monitor no longer uses.
    let used = template::secret_names(&serde_json::to_value(&*spec).unwrap_or_default());
    let owned = tx
        .all("SELECT id, name FROM secrets WHERE monitor_id = ?", params![monitor_id], |r| {
            Ok((r.text("id")?, r.text("name")?))
        })
        .await?;
    for (id, _) in owned.into_iter().filter(|(_, n)| !used.contains(n)) {
        tx.exec("DELETE FROM secrets WHERE id = ?", params![id]).await?;
    }
    Ok(())
}

/// Replaces references in any JSON value. Returns a redactor that knows every inserted secret.
pub async fn resolve(app: &App, org: &str, value: &mut Value) -> Result<Redactor> {
    let mut redactor = Redactor::default();
    let names = template::secret_names(value);
    if names.is_empty() {
        return Ok(redactor);
    }
    let mut found = std::collections::BTreeMap::new();
    let now = now_ms();
    for name in names {
        let secret = app
            .db
            .opt(
                "SELECT id, source, value, last_used_at FROM secrets WHERE org_id = ? AND name = ?",
                params![org, &name],
                |r| Ok((r.text("id")?, r.text("source")?, r.text("value")?, r.opt_int("last_used_at")?)),
            )
            .await?;
        let Some((id, source, stored, used)) = secret else {
            return Err(Error::invalid(format!("The secret `{name}` does not exist")));
        };
        let stored = app.vault.decrypt(&stored, &context(&id))?;
        let plain = if source == "env" {
            crate::config::var(stored.as_str()).ok_or_else(|| {
                Error::invalid(format!("The environment variable for the secret `{name}` is not set"))
            })?
        } else {
            stored.to_string()
        };
        redactor.add(&plain);
        found.insert(name, plain);
        if used.is_none_or(|u| now - u > 3_600_000) {
            app.db.exec("UPDATE secrets SET last_used_at = ? WHERE id = ?", params![now, id]).await?;
        }
    }
    template::resolve_secrets(value, |n| found.get(n).cloned())
        .map_err(|n| Error::invalid(format!("The secret `{n}` does not exist")))?;
    Ok(redactor)
}

pub async fn resolve_spec(app: &App, org: &str, spec: &CheckSpec) -> Result<(CheckSpec, Redactor)> {
    let mut v = serde_json::to_value(spec).map_err(|e| Error::Internal(e.to_string()))?;
    let mut redactor = resolve(app, org, &mut v).await?;
    let mut spec: CheckSpec = serde_json::from_value(v).map_err(|e| Error::Internal(e.to_string()))?;
    // Unsaved specs may carry plaintext credentials.
    for (_, value) in sensitive(app, &mut spec) {
        redactor.add(value);
    }
    Ok((spec, redactor))
}
