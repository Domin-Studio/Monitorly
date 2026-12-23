//! Instance settings stored in the database and editable by instance administrators.

use monitorly_core::{Error, MASK, Result};
use monitorly_db::{Db, json, params};
use monitorly_notifications::SmtpConfig;
use monitorly_security::{NetPolicy, Vault};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const SMTP_CONTEXT: &str = "settings:smtp";
pub const DEFAULT_MARKETPLACE: &str =
    "https://raw.githubusercontent.com/Domin-Studio/Monitorly/main/marketplace/index.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct InstanceSettings {
    pub public_url: String,
    /// `closed`, `invite` or `open`.
    pub registration: String,
    pub require_email_verification: bool,
    /// Lets organisation admins create monitors for private addresses from the main server.
    pub allow_private_targets: bool,
    /// Private networks every monitor may reach.
    pub allowed_networks: Vec<String>,
    pub smtp: Option<SmtpConfig>,
    pub marketplace_url: String,
    pub trusted_plugin_keys: Vec<String>,
    pub provider_poll_secs: u32,
}

impl Default for InstanceSettings {
    fn default() -> Self {
        Self {
            public_url: "http://localhost:8080".into(),
            registration: "invite".into(),
            require_email_verification: false,
            allow_private_targets: false,
            allowed_networks: vec![],
            smtp: None,
            marketplace_url: DEFAULT_MARKETPLACE.into(),
            trusted_plugin_keys: vec![include_str!("../plugin-key.pub").trim().to_owned()],
            provider_poll_secs: 180,
        }
    }
}

impl InstanceSettings {
    pub async fn load(db: &Db, vault: &Vault) -> Result<Self> {
        let mut s: Self = db
            .opt("SELECT value FROM settings WHERE name = 'instance'", vec![], |r| r.json("value"))
            .await?
            .unwrap_or_default();
        if let Some(smtp) = s.smtp.as_mut().filter(|m| !m.password.is_empty()) {
            smtp.password = vault.decrypt(&smtp.password, SMTP_CONTEXT)?.to_string();
        }
        Ok(s)
    }

    pub async fn save(&self, db: &Db, vault: &Vault) -> Result<()> {
        let mut s = self.clone();
        if let Some(smtp) = s.smtp.as_mut().filter(|m| !m.password.is_empty()) {
            smtp.password = vault.encrypt(&smtp.password, SMTP_CONTEXT)?;
        }
        put(db, "instance", &json(&s)).await
    }

    pub fn validate(&self) -> Result<()> {
        let url = url::Url::parse(&self.public_url)
            .map_err(|_| Error::field("public_url", "is not a valid URL"))?;
        if !matches!(url.scheme(), "http" | "https") || url.path() != "/" {
            return Err(Error::field(
                "public_url",
                "must be like https://monitor.example.com, without a path",
            ));
        }
        if !["closed", "invite", "open"].contains(&self.registration.as_str()) {
            return Err(Error::field("registration", "must be closed, invite or open"));
        }
        if self.provider_poll_secs < 60 {
            return Err(Error::field("provider_poll_secs", "must be at least 60"));
        }
        if self.require_email_verification && self.smtp.is_none() {
            return Err(Error::field("require_email_verification", "needs e-mail settings"));
        }
        for n in &self.allowed_networks {
            n.parse::<ipnet::IpNet>().map_err(|_| {
                Error::field("allowed_networks", format!("`{n}` is not a network such as 10.0.0.0/8"))
            })?;
        }
        Ok(())
    }

    /// Copy that is safe to return from the API.
    pub fn masked(&self) -> Value {
        let mut s = self.clone();
        if let Some(smtp) = s.smtp.as_mut().filter(|m| !m.password.is_empty()) {
            smtp.password = MASK.into();
        }
        serde_json::to_value(s).unwrap_or_default()
    }

    /// Network policy for connections made by the main server.
    pub fn policy(&self, allow_private: bool) -> NetPolicy {
        NetPolicy {
            allow_private: allow_private && self.allow_private_targets,
            allowed: self.allowed_networks.iter().filter_map(|n| n.parse().ok()).collect(),
            denied: vec![],
        }
    }

    pub fn secure_cookies(&self) -> bool {
        self.public_url.starts_with("https://")
    }
}

/// Stores one named value.
pub async fn put(db: &Db, name: &str, value: &str) -> Result<()> {
    let sql = format!(
        "INSERT INTO settings (name, value) VALUES (?, ?){}",
        db.dialect().upsert("settings", "name", &[("value", "{new}")])
    );
    db.exec(&sql, params![name, value]).await.map(drop)
}

pub async fn get(db: &Db, name: &str) -> Result<Option<String>> {
    db.opt("SELECT value FROM settings WHERE name = ?", params![name], |r| r.text("value")).await
}
