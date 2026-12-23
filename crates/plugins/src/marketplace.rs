//! The marketplace index: a static JSON file listing published plugins.
//!
//! The index is only a catalogue. Whether a package is trusted follows from its own signature
//! ([`crate::Package::trust`]), never from the `verified` flag here.

use monitorly_core::{Error, Result};
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};

use crate::{
    Package, PermissionPrompt,
    manifest::{is_plugin_id, is_web_url, version_problems},
    package::sha256_hex,
};

pub const INDEX_FORMAT: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Index {
    /// Always [`INDEX_FORMAT`].
    pub format: u32,
    pub plugins: Vec<MarketplaceEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketplaceEntry {
    pub id: String,
    pub name: String,
    pub description: String,
    pub author: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default)]
    pub categories: Vec<String>,
    /// A `data:image/svg+xml` or web URL, for use in `<img>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default)]
    pub screenshots: Vec<String>,
    /// Informational: the newest version is signed with the key of whoever publishes the index.
    #[serde(default)]
    pub verified: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub downloads: Option<u64>,
    pub versions: Vec<MarketplaceVersion>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketplaceVersion {
    pub version: Version,
    pub url: String,
    /// Lower-case hex digest of the `.mplug` file.
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    pub min_monitorly: VersionReq,
    pub api_version: u32,
    #[serde(default)]
    pub changelog: String,
    /// `YYYY-MM-DD`.
    pub published_at: String,
    /// Shown before download; the prompts of the downloaded package are what counts.
    #[serde(default)]
    pub permissions: Vec<PermissionPrompt>,
    /// Kinds of capability, e.g. `monitor`, `notifier`.
    #[serde(default)]
    pub capabilities: Vec<String>,
}

impl Index {
    /// Parses an index. Entries that are malformed or use a newer layout are left out, so one bad
    /// entry does not hide the whole marketplace.
    pub fn parse(json: &[u8]) -> Result<Self> {
        #[derive(Deserialize)]
        struct Raw {
            format: u32,
            plugins: Vec<serde_json::Value>,
        }
        let raw: Raw = serde_json::from_slice(json)
            .map_err(|e| Error::invalid(format!("the marketplace index is not valid: {e}")))?;
        if raw.format != INDEX_FORMAT {
            return Err(Error::invalid(format!("marketplace index format {} is not supported", raw.format)));
        }
        let mut plugins: Vec<MarketplaceEntry> = Vec::new();
        for value in raw.plugins {
            match serde_json::from_value::<MarketplaceEntry>(value) {
                Ok(e) if e.is_valid() && !plugins.iter().any(|p| p.id == e.id) => plugins.push(e),
                Ok(e) => tracing::warn!(plugin = %e.id, "ignored an invalid marketplace entry"),
                Err(error) => tracing::warn!(%error, "ignored an unreadable marketplace entry"),
            }
        }
        Ok(Self { format: raw.format, plugins })
    }

    pub fn find(&self, id: &str) -> Option<&MarketplaceEntry> {
        self.plugins.iter().find(|p| p.id == id)
    }
}

impl MarketplaceEntry {
    fn is_valid(&self) -> bool {
        is_plugin_id(&self.id)
            && !self.versions.is_empty()
            && self.homepage.iter().chain(&self.screenshots).all(|u| is_web_url(u))
            && self.icon.as_deref().is_none_or(|i| i.starts_with("data:image/") || is_web_url(i))
            && self.versions.iter().all(|v| {
                is_web_url(&v.url) && v.sha256.len() == 64 && v.sha256.bytes().all(|b| b.is_ascii_hexdigit())
            })
    }

    pub fn version(&self, version: &Version) -> Option<&MarketplaceVersion> {
        self.versions.iter().find(|v| v.version == *version)
    }

    /// Highest version this Monitorly can run, whatever the order of the index. Pre-releases are
    /// offered only when nothing else fits.
    pub fn newest_compatible(&self, monitorly: &Version) -> Option<&MarketplaceVersion> {
        self.versions
            .iter()
            .filter(|v| version_problems(v.api_version, &v.min_monitorly, monitorly).is_empty())
            .max_by_key(|v| (v.version.pre.is_empty(), &v.version))
    }

    /// Checks a download against the index and parses it. The package must also be what the entry
    /// says it is, so an index cannot pass off one plugin as another.
    pub fn open(&self, version: &MarketplaceVersion, bytes: &[u8]) -> Result<Package> {
        if !sha256_hex(bytes).eq_ignore_ascii_case(&version.sha256) {
            return Err(Error::invalid("the download does not match the checksum in the marketplace"));
        }
        let package = Package::parse(bytes)?;
        if package.manifest.id != self.id || package.manifest.version != version.version {
            return Err(Error::invalid(
                "the download is a different plugin or version than the marketplace lists",
            ));
        }
        Ok(package)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::{PackageContents, manifest::tests::sample};

    fn version(v: &str, min: &str, api: u32) -> Value {
        json!({"version": v, "url": "https://example.com/p.mplug", "sha256": "ab".repeat(32),
            "min_monitorly": min, "api_version": api, "published_at": "2026-01-01"})
    }

    fn entry(versions: Vec<Value>) -> Value {
        json!({"id": "example.demo", "name": "Demo", "description": "d", "author": "a", "versions": versions})
    }

    fn index(plugins: Vec<Value>) -> Index {
        Index::parse(json!({"format": 1, "plugins": plugins}).to_string().as_bytes()).unwrap()
    }

    #[test]
    fn picks_the_newest_compatible_version() {
        let i = index(vec![entry(vec![
            version("1.0.0", ">=0.1.0", 1),
            version("1.10.0", ">=0.1.0", 1),
            version("1.9.0", ">=0.1.0", 1),
            version("1.11.0-rc.1", ">=0.1.0", 1),
            version("2.0.0", ">=0.5.0", 1),
            version("3.0.0", ">=0.1.0", 2),
        ])]);
        let e = i.find("example.demo").unwrap();
        let newest = |m: &str| e.newest_compatible(&m.parse().unwrap()).map(|v| v.version.to_string());
        assert_eq!(newest("0.1.0").as_deref(), Some("1.10.0"));
        assert_eq!(newest("0.5.0").as_deref(), Some("2.0.0"));
        assert_eq!(newest("0.0.9"), None);
        assert!(e.version(&"1.9.0".parse().unwrap()).is_some());
    }

    #[test]
    fn skips_bad_entries_and_rejects_bad_files() {
        let mut bad_url = entry(vec![version("1.0.0", "*", 1)]);
        bad_url["id"] = json!("example.bad");
        bad_url["versions"][0]["url"] = json!("file:///etc/passwd");
        let good = entry(vec![version("1.0.0", "*", 1)]);
        let i = index(vec![bad_url, json!({"id": 5}), good.clone(), good, entry(vec![])]);
        assert_eq!(i.plugins.len(), 1);
        assert!(Index::parse(b"{}").is_err());
        assert!(Index::parse(br#"{"format": 2, "plugins": []}"#).is_err());
    }

    #[test]
    fn downloads_are_verified() {
        let bytes = Package::build(
            &PackageContents {
                manifest: sample().to_string().into_bytes(),
                wasm: b"\0asm\x01\0\0\0".to_vec(),
                ..Default::default()
            },
            None,
        )
        .unwrap();
        let mut v = version("1.2.0", "*", 1);
        v["sha256"] = json!(sha256_hex(&bytes));
        let mut other = v.clone();
        other["version"] = json!("1.3.0");
        let i = index(vec![entry(vec![v, other])]);
        let e = &i.plugins[0];
        assert!(e.open(&e.versions[0], &bytes).is_ok());
        assert!(e.open(&e.versions[1], &bytes).unwrap_err().to_string().contains("different plugin"));
        let mut changed = bytes.clone();
        changed[40] ^= 1;
        assert!(e.open(&e.versions[0], &changed).unwrap_err().to_string().contains("checksum"));
    }
}
