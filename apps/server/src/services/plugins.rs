//! Installed plugins: loading, host services and the calls the server makes into them.

use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, OnceLock, RwLock},
    time::Duration,
};

use async_trait::async_trait;
use monitorly_core::{
    Error, Result,
    check::{CheckOutcome, FailureKind, PluginCheck},
    event::Event,
    model::{Plugin, PluginLog, ProviderIncident},
    new_id, now_ms,
};
use monitorly_db::{Row, clip, json, params};
use monitorly_notifications::{Message, SendError};
use monitorly_plugins::{
    CallError, Capability, HostServices, HttpRequest, HttpResponse, Limits, LoadedPlugin, LogLevel, Manifest,
    Package, Runtime,
    package::sha256_hex,
    schema,
    wire::{ExternalIdentity, ProviderItem},
};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::state::App;

/// Faults in a row before a plugin is switched off.
const MAX_FAULTS: u32 = 10;
const MAX_KEYS: i64 = 1000;

struct Installed {
    plugin: Arc<LoadedPlugin>,
    /// With defaults applied and passwords decrypted.
    settings: Value,
}

#[derive(Default)]
pub struct Plugins {
    runtime: OnceLock<Runtime>,
    installed: RwLock<BTreeMap<String, Arc<Installed>>>,
}

struct Host {
    app: App,
    logs: mpsc::Sender<(String, PluginLog)>,
}

#[async_trait]
impl HostServices for Host {
    async fn http(&self, _: &str, request: HttpRequest, allow_private: bool) -> Result<HttpResponse, String> {
        self.app.clients().plugin_http.send(request, allow_private).await
    }

    async fn kv_get(&self, plugin: &str, key: &str) -> Result<Option<String>, String> {
        self.app
            .db
            .opt(
                "SELECT value FROM plugin_storage WHERE plugin_id = ? AND name = ?",
                params![plugin, key],
                |r| r.text("value"),
            )
            .await
            .map_err(|_| "storage is unavailable".into())
    }

    async fn kv_set(&self, plugin: &str, key: &str, value: String) -> Result<(), String> {
        let db = &self.app.db;
        let run = async {
            let n = db
                .count(
                    "SELECT COUNT(*) AS n FROM plugin_storage WHERE plugin_id = ? AND name <> ?",
                    params![plugin, key],
                )
                .await?;
            if n >= MAX_KEYS {
                return Err(Error::invalid(format!("a plugin can store at most {MAX_KEYS} keys")));
            }
            let sql = format!(
                "INSERT INTO plugin_storage (plugin_id, name, value) VALUES (?, ?, ?){}",
                db.dialect().upsert("plugin_storage", "plugin_id, name", &[("value", "{new}")])
            );
            db.exec(&sql, params![plugin, key, value]).await
        };
        run.await.map(drop).map_err(|e| match e {
            Error::Validation { message, .. } => message,
            _ => "storage is unavailable".into(),
        })
    }

    async fn kv_delete(&self, plugin: &str, key: &str) -> Result<(), String> {
        self.app
            .db
            .exec("DELETE FROM plugin_storage WHERE plugin_id = ? AND name = ?", params![plugin, key])
            .await
            .map(drop)
            .map_err(|_| "storage is unavailable".into())
    }

    /// A plugin's secrets are the password fields of its own settings.
    async fn secret(&self, plugin: &str, name: &str) -> Option<String> {
        let i = self.app.plugins.get(plugin)?;
        i.settings.get(name).and_then(Value::as_str).map(str::to_owned)
    }

    fn log(&self, plugin: &str, level: LogLevel, message: &str) {
        let entry = PluginLog { at: now_ms(), level: level.as_str().into(), message: clip(message, 2000) };
        // Logs are dropped rather than slowing a plugin down.
        let _ = self.logs.try_send((plugin.to_owned(), entry));
    }
}

fn secret_context(plugin: &str, field: &str) -> String {
    format!("plugin:{plugin}:{field}")
}

pub fn row(r: &Row) -> Result<Plugin> {
    let manifest: Value = r.json("manifest")?;
    let text = |k: &str| manifest[k].as_str().unwrap_or_default().to_owned();
    Ok(Plugin {
        id: r.text("id")?,
        name: text("name"),
        version: r.text("version")?,
        description: text("description"),
        author: text("author"),
        enabled: r.bool("enabled")?,
        trust: r.text("trust")?,
        granted: r.json("granted")?,
        settings: super::outbox::mask_config(r.json("settings")?),
        manifest,
        last_error: r.opt_text("last_error")?,
        installed_at: r.int("installed_at")?,
        updated_at: r.int("updated_at")?,
    })
}

pub const COLUMNS: &str =
    "id, version, enabled, trust, manifest, granted, settings, last_error, installed_at, updated_at";

/// Creates the runtime and loads every enabled plugin.
pub async fn start(app: &App) -> Result<()> {
    let (logs, mut rx) = mpsc::channel::<(String, PluginLog)>(2000);
    let host = Host { app: app.clone(), logs };
    let _ = app.plugins.runtime.set(Runtime::new(Arc::new(host), Limits::default()));
    let app2 = app.clone();
    tokio::spawn(async move {
        let mut buffer = Vec::new();
        while rx.recv_many(&mut buffer, 200).await > 0 {
            for (plugin, l) in buffer.drain(..) {
                let sql =
                    "INSERT INTO plugin_logs (id, plugin_id, at, level, message) VALUES (?, ?, ?, ?, ?)";
                let _ = app2.db.exec(sql, params![new_id("log"), plugin, l.at, l.level, l.message]).await;
            }
        }
    });
    let ids =
        app.db.all("SELECT id FROM plugins WHERE enabled = 1 ORDER BY id", vec![], |r| r.text("id")).await?;
    for id in ids {
        if let Err(e) = reload(app, &id).await {
            tracing::error!(plugin = id, error = %e, "plugin could not be loaded");
            app.db
                .exec(
                    "UPDATE plugins SET last_error = ? WHERE id = ?",
                    params![clip(&e.to_string(), 500), &id],
                )
                .await?;
        }
    }
    Ok(())
}

/// (Re)loads a plugin from the database, or unloads it when it is disabled or gone.
pub async fn reload(app: &App, id: &str) -> Result<()> {
    let found = app
        .db
        .opt(
            "SELECT package, granted, settings FROM plugins WHERE id = ? AND enabled = 1",
            params![id],
            |r| Ok((r.blob("package")?, r.json::<Vec<String>>("granted")?, r.json::<Value>("settings")?)),
        )
        .await?;
    let Some((bytes, granted, stored)) = found else {
        app.plugins.write().remove(id);
        return Ok(());
    };
    let app2 = app.clone();
    let plugin = tokio::task::spawn_blocking(move || {
        let runtime =
            app2.plugins.runtime.get().ok_or_else(|| Error::Unavailable("plugins are not ready".into()))?;
        runtime.load(&Package::parse(&bytes)?, &granted)
    })
    .await
    .map_err(|e| Error::Internal(e.to_string()))??;
    let mut settings = stored;
    for f in schema::password_fields(&plugin.manifest.settings_schema) {
        if let Some(c) = settings.get(&f).and_then(Value::as_str).and_then(|s| s.strip_prefix("sealed:")) {
            settings[&f] = app.vault.decrypt(c, &secret_context(id, &f))?.to_string().into();
        }
    }
    let settings = schema::with_defaults(&plugin.manifest.settings_schema, &settings);
    app.plugins.write().insert(id.to_owned(), Arc::new(Installed { plugin, settings }));
    Ok(())
}

/// Validates and encrypts settings for storage. The mask keeps the previous value.
pub fn seal_settings(
    app: &App,
    id: &str,
    manifest: &Manifest,
    mut settings: Value,
    previous: &Value,
) -> Result<Value> {
    let passwords = schema::password_fields(&manifest.settings_schema);
    let mut plain = settings.clone();
    for f in &passwords {
        if settings.get(f).and_then(Value::as_str) == Some(monitorly_core::MASK) {
            settings[f] = previous.get(f).cloned().unwrap_or(Value::Null);
            plain[f] = "unchanged".into();
        } else if let Some(v) = settings.get(f).and_then(Value::as_str).filter(|s| !s.is_empty()) {
            settings[f] = format!("sealed:{}", app.vault.encrypt(v, &secret_context(id, f))?).into();
        }
    }
    schema::validate_config(&manifest.settings_schema, &plain)
        .map_err(|fields| Error::Validation { message: "Some settings are not valid".into(), fields })?;
    Ok(settings)
}

impl Plugins {
    fn write(&self) -> std::sync::RwLockWriteGuard<'_, BTreeMap<String, Arc<Installed>>> {
        self.installed.write().unwrap_or_else(|e| e.into_inner())
    }

    fn get(&self, id: &str) -> Option<Arc<Installed>> {
        self.installed.read().unwrap_or_else(|e| e.into_inner()).get(id).cloned()
    }

    /// Capabilities of all enabled plugins.
    pub fn capabilities(&self) -> Vec<(String, Capability)> {
        let i = self.installed.read().unwrap_or_else(|e| e.into_inner());
        i.iter()
            .flat_map(|(id, p)| p.plugin.manifest.capabilities.iter().map(|c| (id.clone(), c.clone())))
            .collect()
    }

    pub async fn call(
        &self,
        id: &str,
        method: &str,
        input: Value,
        deadline: Duration,
    ) -> Result<Value, CallError> {
        let missing = || CallError::Failed {
            message: format!("the plugin {id} is not installed or not enabled"),
            retryable: false,
        };
        let installed = self.get(id).ok_or_else(missing)?;
        let runtime = self.runtime.get().ok_or_else(missing)?;
        runtime.call(&installed.plugin, method, input, &installed.settings, deadline).await
    }

    pub async fn check(&self, c: &PluginCheck, timeout: Duration) -> CheckOutcome {
        let input = json!({ "config": c.config, "timeout_ms": timeout.as_millis() as u64 });
        match self.call(&c.plugin_id, "monitor.check", input, timeout).await {
            Ok(v) => serde_json::from_value(v).map(CheckOutcome::bounded).unwrap_or_else(|_| {
                CheckOutcome::down(FailureKind::Internal, "The plugin returned an invalid result")
            }),
            Err(CallError::Timeout) => CheckOutcome::down(FailureKind::Timeout, "The plugin check timed out"),
            Err(e) => CheckOutcome::down(FailureKind::Internal, format!("Plugin check failed: {e}")),
        }
    }

    pub async fn notify(&self, id: &str, config: &Value, m: &Message) -> Result<(), SendError> {
        let mut body = m.event.message.clone();
        for e in &m.grouped {
            body.push_str(&format!("\n{}: {}", e.title, e.message));
        }
        let single = m.grouped.is_empty().then_some(&m.event);
        let input = json!({
            "config": config,
            "message": {
                "title": if m.reminder { format!("Reminder: {}", m.event.title) } else { m.event.title.clone() },
                "body": body,
                "severity": m.event.severity,
                "recovery": m.event.kind.is_recovery(),
                "url": m.event.url,
                "id": m.event.id,
                "event": single,
            },
        });
        self.call(id, "notifier.send", input, Duration::from_secs(20))
            .await
            .map(drop)
            .map_err(|e| SendError { retryable: e.is_retryable(), message: e.to_string(), retry_after: None })
    }

    pub async fn action(&self, id: &str, action: &str, input: &Value, event: &Value) -> Result<String> {
        let mut input = input.clone();
        fill(&mut input, event);
        let request = json!({ "action": action, "org_id": event["org_id"], "input": input });
        let v = self
            .call(id, "action.run", request, Duration::from_secs(30))
            .await
            .map_err(|e| Error::invalid(e.to_string()))?;
        Ok(if v.is_null() { "Done".into() } else { clip(&v.to_string(), 500) })
    }

    pub async fn authenticate(
        &self,
        id: &str,
        username: &str,
        password: &str,
    ) -> Result<Option<ExternalIdentity>> {
        let v = self
            .call(
                id,
                "auth.authenticate",
                json!({ "username": username, "password": password }),
                Duration::from_secs(15),
            )
            .await
            .map_err(|e| Error::Unavailable(format!("the sign-in service failed: {e}")))?;
        serde_json::from_value(v).map_err(|e| Error::Internal(e.to_string()))
    }

    pub async fn provider(&self, id: &str, capability: &str) -> Result<Vec<ProviderIncident>, String> {
        let v = self
            .call(id, "provider.fetch", json!({ "provider": capability }), Duration::from_secs(30))
            .await
            .map_err(|e| e.to_string())?;
        let items: Vec<ProviderItem> = serde_json::from_value(v).map_err(|e| e.to_string())?;
        let provider_id = provider_id(id, capability);
        Ok(items
            .into_iter()
            .map(|i| ProviderIncident {
                id: format!(
                    "pvi_{}",
                    &sha256_hex(format!("{provider_id}\n{}", i.external_id).as_bytes())[..32]
                ),
                provider_id: provider_id.clone(),
                external_id: i.external_id,
                kind: i.kind,
                title: i.title,
                body: i.body,
                state: i.state,
                impact: i.impact,
                components: i.components,
                regions: i.regions,
                url: i.url,
                starts_at: i.starts_at,
                ends_at: i.ends_at,
                updated_at: i.updated_at,
            })
            .collect())
    }

    /// Password fields of a plugin's channel configuration.
    pub fn notifier_password_fields(&self, id: &str) -> Vec<String> {
        self.get(id)
            .and_then(|p| {
                p.plugin.manifest.capabilities.iter().find_map(|c| match c {
                    Capability::Notifier { config_schema, .. } => {
                        Some(schema::password_fields(config_schema))
                    }
                    _ => None,
                })
            })
            .unwrap_or_default()
    }

    /// Schema of the plugin's only capability of a kind, or of one with an ID.
    pub fn config_schema(&self, plugin: &str, method: &str, id: Option<&str>) -> Option<Value> {
        let p = self.get(plugin)?;
        p.plugin.manifest.capability(method, id).map(|c| c.schema().cloned().unwrap_or(Value::Null))
    }
}

pub fn provider_id(plugin: &str, capability: &str) -> String {
    clip(&format!("plugin:{plugin}:{capability}"), 80)
}

fn fill(v: &mut Value, event: &Value) {
    match v {
        Value::String(s) => *s = monitorly_engine::template::render_event(s, event, false),
        Value::Array(a) => a.iter_mut().for_each(|v| fill(v, event)),
        Value::Object(o) => o.values_mut().for_each(|v| fill(v, event)),
        _ => {}
    }
}

/// Forwards events to plugins that asked for them.
pub fn broadcast(app: &App, event: &Event) {
    let targets: Vec<String> = {
        let i = app.plugins.installed.read().unwrap_or_else(|e| e.into_inner());
        i.iter().filter(|(_, p)| p.plugin.permissions().events).map(|(id, _)| id.clone()).collect()
    };
    for id in targets {
        let (app2, body) = (app.clone(), json!({ "event": event }));
        app.spawn(async move { drop(app2.plugins.call(&id, "event", body, Duration::from_secs(10)).await) });
    }
}

/// Switches off plugins that keep crashing.
pub async fn supervise(app: App) {
    loop {
        tokio::select! {
            () = tokio::time::sleep(Duration::from_secs(15)) => {}
            () = app.shutdown.cancelled() => return,
        }
        let faulty: Vec<(String, u32)> = {
            let i = app.plugins.installed.read().unwrap_or_else(|e| e.into_inner());
            i.iter()
                .map(|(id, p)| (id.clone(), p.plugin.consecutive_failures()))
                .filter(|(_, n)| *n >= MAX_FAULTS)
                .collect()
        };
        for (id, n) in faulty {
            tracing::error!(plugin = id, faults = n, "plugin disabled after repeated faults");
            let sql = "UPDATE plugins SET enabled = 0, last_error = ? WHERE id = ?";
            let message = format!("Disabled automatically after {n} faults in a row. See the plugin log.");
            if app.db.exec(sql, params![message, &id]).await.is_ok() {
                app.plugins.write().remove(&id);
            }
        }
    }
}

/// Output of every dashboard widget for one organisation.
pub async fn widgets(app: &App, org: &str) -> Vec<Value> {
    let calls = app.plugins.capabilities().into_iter().filter_map(|(plugin, c)| match c {
        Capability::Widget { id, title } => Some((plugin, id, title)),
        _ => None,
    });
    let calls = calls.map(|(plugin, id, title)| async move {
        let input = json!({ "widget": id, "org_id": org });
        let result = app.plugins.call(&plugin, "widget.render", input, Duration::from_secs(8)).await;
        let (output, error) = match result {
            Ok(v) => (v, None),
            Err(e) => (Value::Null, Some(e.to_string())),
        };
        json!({ "plugin_id": plugin, "widget": id, "title": title, "output": output, "error": error })
    });
    futures_util::future::join_all(calls).await
}

/// Versions of installed plugins, for dependency checks.
pub async fn versions(app: &App) -> Result<BTreeMap<String, semver::Version>> {
    let rows: HashMap<String, String> = app
        .db
        .all("SELECT id, version FROM plugins", vec![], |r| Ok((r.text("id")?, r.text("version")?)))
        .await?
        .into_iter()
        .collect();
    Ok(rows.into_iter().filter_map(|(id, v)| Some((id, v.parse().ok()?))).collect())
}

pub async fn store(
    app: &App,
    package: &Package,
    bytes: &[u8],
    granted: &[String],
    trust: &str,
) -> Result<()> {
    let m = &package.manifest;
    let now = now_ms();
    let previous = app
        .db
        .opt("SELECT settings FROM plugins WHERE id = ?", params![&m.id], |r| r.json::<Value>("settings"))
        .await?;
    if previous.is_some() {
        app.db
            .exec(
                "UPDATE plugins SET version = ?, trust = ?, manifest = ?, granted = ?, package = ?, last_error = NULL, updated_at = ? WHERE id = ?",
                params![m.version.to_string(), trust, json(m), json(granted), bytes.to_vec(), now, &m.id],
            )
            .await?;
    } else {
        app.db
            .exec(
                "INSERT INTO plugins (id, version, enabled, trust, manifest, granted, settings, package, installed_at, updated_at) \
                 VALUES (?, ?, 1, ?, ?, ?, '{}', ?, ?, ?)",
                params![&m.id, m.version.to_string(), trust, json(m), json(granted), bytes.to_vec(), now, now],
            )
            .await?;
    }
    reload(app, &m.id).await
}
