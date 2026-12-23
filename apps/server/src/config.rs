//! Process configuration: environment first, then `monitorly.toml` in the data directory (written by
//! the setup wizard), then defaults. Settings that can change at runtime live in the database.

use std::{collections::HashMap, net::SocketAddr, path::PathBuf, sync::OnceLock};

use anyhow::{Context, Result, bail};
use ipnet::IpNet;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone)]
pub struct Config {
    pub bind: SocketAddr,
    pub data_dir: PathBuf,
    /// `None` until the setup wizard has stored one.
    pub database_url: Option<String>,
    pub database_connections: u32,
    pub master_key: Option<String>,
    /// Fixed setup token for unattended installations. Normally a random one is printed in the log.
    pub setup_token: Option<String>,
    pub public_url: Option<String>,
    pub metrics_token: Option<String>,
    /// Peers whose `X-Forwarded-For` and `X-Forwarded-Proto` headers are believed.
    pub trusted_proxies: Vec<IpNet>,
    pub tls: Option<(PathBuf, PathBuf)>,
    pub max_concurrent_checks: usize,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct FileConfig {
    database_url: Option<String>,
}

static ENV_FILE: OnceLock<HashMap<String, String>> = OnceLock::new();

/// Reads `NAME=value` lines, the format that Docker and systemd use as well.
fn parse_env(text: &str) -> Result<HashMap<String, String>> {
    let mut map = HashMap::new();
    for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        // Never quote the line: it may hold a password.
        let (name, value) = line.split_once('=').with_context(|| format!("line {} has no `=`", i + 1))?;
        let value = value.trim();
        let quoted = ['"', '\''].iter().find_map(|q| value.strip_prefix(*q)?.strip_suffix(*q));
        map.insert(name.trim().to_owned(), quoted.unwrap_or(value).to_owned());
    }
    Ok(map)
}

/// Makes the settings in a file available. Real environment variables take precedence.
pub fn use_env_file(path: &std::path::Path) -> Result<()> {
    let text = std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    let map = parse_env(&text).with_context(|| path.display().to_string())?;
    ENV_FILE.set(map).map_err(|_| anyhow::anyhow!("only one settings file can be used"))
}

pub fn var(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .or_else(|| ENV_FILE.get()?.get(name).cloned())
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

/// Reads `NAME`, or the file named by `NAME_FILE` for Docker and Kubernetes secrets.
fn secret_var(name: &str) -> Result<Option<String>> {
    if let Some(v) = var(name) {
        return Ok(Some(v));
    }
    var(&format!("{name}_FILE"))
        .map(|p| {
            std::fs::read_to_string(&p)
                .map(|s| s.trim().to_owned())
                .with_context(|| format!("{name}_FILE {p}"))
        })
        .transpose()
}

impl Config {
    pub fn load() -> Result<Self> {
        let data_dir = PathBuf::from(var("MONITORLY_DATA_DIR").unwrap_or_else(|| "./data".into()));
        let file = Self::read_file(&data_dir)?;
        let database_url = secret_var("DATABASE_URL")?.or(file.database_url);
        if let (Some(kind), Some(url)) = (var("DATABASE_TYPE"), &database_url) {
            let actual = monitorly_db::Dialect::from_url(url)?;
            let named = monitorly_db::Dialect::from_url(&format!("{}:", kind.to_lowercase()))
                .context("DATABASE_TYPE must be sqlite, postgres, mysql or mariadb")?;
            if named != actual {
                bail!("DATABASE_TYPE is {kind}, but DATABASE_URL is a {} URL", actual.name());
            }
        }
        let nets = |name: &str| -> Result<Vec<IpNet>> {
            var(name)
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| {
                    s.parse::<IpNet>()
                        .or_else(|_| s.parse::<std::net::IpAddr>().map(IpNet::from))
                        .with_context(|| format!("{name}: `{s}` is not an IP address or network"))
                })
                .collect()
        };
        let number = |name: &str, default: usize| -> Result<usize> {
            var(name).map_or(Ok(default), |v| v.parse().with_context(|| format!("{name} must be a number")))
        };
        Ok(Self {
            bind: var("MONITORLY_BIND")
                .unwrap_or_else(|| "0.0.0.0:8080".into())
                .parse()
                .context("MONITORLY_BIND must look like 0.0.0.0:8080")?,
            database_url,
            database_connections: number("MONITORLY_DATABASE_CONNECTIONS", 16)?.clamp(2, 200) as u32,
            master_key: secret_var("MONITORLY_MASTER_KEY")?,
            setup_token: match secret_var("MONITORLY_SETUP_TOKEN")? {
                Some(t) if t.len() < 16 => bail!("MONITORLY_SETUP_TOKEN must have at least 16 characters"),
                t => t,
            },
            public_url: var("MONITORLY_PUBLIC_URL").map(|u| u.trim_end_matches('/').to_owned()),
            metrics_token: secret_var("MONITORLY_METRICS_TOKEN")?,
            trusted_proxies: nets("MONITORLY_TRUSTED_PROXIES")?,
            tls: match (var("MONITORLY_TLS_CERT"), var("MONITORLY_TLS_KEY")) {
                (Some(c), Some(k)) => Some((c.into(), k.into())),
                (None, None) => None,
                _ => bail!("MONITORLY_TLS_CERT and MONITORLY_TLS_KEY must be set together"),
            },
            max_concurrent_checks: number("MONITORLY_MAX_CONCURRENT_CHECKS", 200)?.clamp(1, 10_000),
            data_dir,
        })
    }

    fn read_file(dir: &std::path::Path) -> Result<FileConfig> {
        match std::fs::read_to_string(dir.join("monitorly.toml")) {
            Ok(s) => toml::from_str(&s).context("monitorly.toml"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(FileConfig::default()),
            Err(e) => Err(e).context("monitorly.toml"),
        }
    }

    /// Remembers the database chosen in the wizard. The URL may contain a password, so the file is
    /// readable by its owner only.
    pub fn store_database_url(&self, url: &str) -> Result<()> {
        std::fs::create_dir_all(&self.data_dir)?;
        let path = self.data_dir.join("monitorly.toml");
        let text = toml::to_string(&FileConfig { database_url: Some(url.to_owned()) })?;
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        std::io::Write::write_all(&mut o.open(path)?, text.as_bytes())?;
        Ok(())
    }

    pub fn default_database_url(&self) -> String {
        format!("sqlite://{}/monitorly.db", self.data_dir.display().to_string().replace('\\', "/"))
    }

    pub fn vault(&self) -> Result<monitorly_security::Vault> {
        Ok(match &self.master_key {
            Some(k) => monitorly_security::Vault::from_keys(k).context("MONITORLY_MASTER_KEY")?,
            None => monitorly_security::Vault::load_or_create(&self.data_dir.join("master.key"))?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_files() {
        let m = parse_env("\u{feff}# comment\r\nA=1\r\n\nB = \"x = y\"\nC='z'\nD=\n").unwrap();
        let get = |k: &str| m.get(k).map(String::as_str);
        assert_eq!((get("A"), get("B"), get("C"), get("D")), (Some("1"), Some("x = y"), Some("z"), Some("")));
        let e = format!("{:#}", parse_env("A=1\nhunter2").unwrap_err());
        assert!(e.contains("line 2") && !e.contains("hunter2"));
    }
}
