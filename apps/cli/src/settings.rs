//! Which server and token to use: flags, then environment, then the file written by `login`.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Saved {
    pub server: String,
    pub token: String,
    /// Organisation id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub org: Option<String>,
}

pub fn path() -> Result<PathBuf> {
    let var = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
    let dir = var("MONITORLY_CONFIG_DIR").or_else(|| {
        if cfg!(windows) {
            var("APPDATA").map(|d| d.join("Monitorly"))
        } else {
            var("XDG_CONFIG_HOME")
                .or_else(|| var("HOME").map(|h| h.join(".config")))
                .map(|d| d.join("monitorly"))
        }
    });
    Ok(dir.context("cannot find your home directory; set MONITORLY_CONFIG_DIR")?.join("config.toml"))
}

impl Saved {
    pub fn load(path: &Path) -> Result<Option<Self>> {
        match fs::read_to_string(path) {
            // The parser's message would quote the line that holds the token.
            Ok(s) => match toml::from_str(&s) {
                Ok(c) => Ok(Some(c)),
                Err(_) => bail!("{} is damaged; run `monitorly login` again", path.display()),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).with_context(|| format!("could not read {}", path.display())),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let err = || format!("could not write {}", path.display());
        let dir = path.parent().with_context(err)?;
        fs::create_dir_all(dir).with_context(err)?;
        // Created with mode 0600. On Windows the user profile is private already.
        let mut f = tempfile::NamedTempFile::new_in(dir).with_context(err)?;
        f.write_all(toml::to_string(self)?.as_bytes()).with_context(err)?;
        f.persist(path).map_err(|e| e.error).with_context(err)?;
        Ok(())
    }
}

/// Accepts `monitorly.example.com`, with or without scheme, path and trailing slash.
pub fn server_url(s: &str) -> Result<Url> {
    let s = s.trim();
    let full = if s.contains("://") { s.to_owned() } else { format!("https://{s}") };
    let mut u = Url::parse(&full).with_context(|| format!("`{s}` is not a valid server address"))?;
    ensure!(matches!(u.scheme(), "http" | "https"), "the server address must start with https://");
    ensure!(
        u.username().is_empty() && u.password().is_none(),
        "the server address must not contain a user name or password"
    );
    u.set_query(None);
    u.set_fragment(None);
    let path = u.path().trim_end_matches('/').trim_end_matches("/api/v1").to_owned();
    u.set_path(&path);
    Ok(u)
}

/// True when the token would travel unencrypted over a network.
pub fn exposes_token(u: &Url) -> bool {
    let local = match u.host() {
        Some(url::Host::Domain(d)) => d == "localhost",
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    };
    u.scheme() == "http" && !local
}

/// Picks the token for `server`. A saved token is only ever sent to the server it was saved for.
pub fn token_for(server: &Url, env: Option<String>, saved: Option<&Saved>) -> Result<String> {
    if let Some(t) = env.filter(|t| !t.trim().is_empty()) {
        return Ok(t.trim().to_owned());
    }
    match saved {
        Some(s) if server_url(&s.server).is_ok_and(|u| u == *server) => Ok(s.token.clone()),
        Some(s) => bail!(
            "your saved token belongs to {}, not {server}. Run `monitorly login --server {server}` or set \
             MONITORLY_TOKEN.",
            s.server
        ),
        None => bail!("not logged in. Run `monitorly login`, or set MONITORLY_URL and MONITORLY_TOKEN."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_addresses_are_normalised() {
        for s in ["m.example.com", "https://m.example.com/", " https://m.example.com/api/v1/ "] {
            assert_eq!(server_url(s).unwrap().as_str(), "https://m.example.com/", "{s}");
        }
        assert_eq!(server_url("http://h:3000/base/").unwrap().as_str(), "http://h:3000/base");
        assert!(server_url("ftp://x").is_err() && server_url("https://u:p@x").is_err());
        assert!(exposes_token(&server_url("http://10.0.0.1").unwrap()));
        assert!(!exposes_token(&server_url("http://127.0.0.1:1").unwrap()));
    }

    #[test]
    fn saved_tokens_stay_with_their_server() {
        let saved = Saved { server: "https://a.example.com/".into(), token: "mly_a".into(), org: None };
        let (a, b) = (server_url("a.example.com").unwrap(), server_url("b.example.com").unwrap());
        assert_eq!(token_for(&a, None, Some(&saved)).unwrap(), "mly_a");
        assert!(token_for(&b, None, Some(&saved)).is_err());
        assert_eq!(token_for(&b, Some("mly_b\n".into()), Some(&saved)).unwrap(), "mly_b");
        assert!(token_for(&a, None, None).is_err());
    }

    #[test]
    fn file_round_trip_is_private() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sub/config.toml");
        assert!(Saved::load(&p).unwrap().is_none());
        let s = Saved { server: "https://a".into(), token: "mly_\"x".into(), org: Some("org_1".into()) };
        s.save(&p).unwrap();
        s.save(&p).unwrap();
        assert_eq!(Saved::load(&p).unwrap().unwrap().token, "mly_\"x");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        }
        fs::write(&p, "token = \"mly_secret").unwrap();
        let e = format!("{:#}", Saved::load(&p).err().unwrap());
        assert!(!e.contains("mly_secret"));
    }
}
