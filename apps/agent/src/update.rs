//! Signed self-update.
//!
//! Trust comes from the Ed25519 key compiled into this binary, not from the download host: the
//! signature covers `SHA256SUMS`, which covers the binary, and the binary itself states its version.
//! The last point stops an old signed release from being offered under a newer name.

use std::{
    fmt,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use futures_util::StreamExt;
use monitorly_security::{NetPolicy, signature};
use reqwest::Client;
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use url::Url;

const MAX_METADATA: usize = 4 * 1024 * 1024;
const MAX_BINARY: usize = 200 * 1024 * 1024;

/// Public half of the release key. Empty in builds that are not official releases.
pub fn release_key() -> Option<&'static str> {
    include_str!("../release-key.pub").lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#'))
}

/// `monitorly-agent-x86_64-unknown-linux-musl`, with `.exe` on Windows.
pub fn asset_name() -> String {
    format!("monitorly-agent-{}{}", env!("MONITORLY_TARGET"), std::env::consts::EXE_SUFFIX)
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: Url,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// The newest release is not newer than the running version.
    Current {
        latest: Version,
    },
    Available {
        latest: Version,
    },
    Installed {
        version: Version,
        previous: PathBuf,
    },
}

impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Current { latest } => write!(f, "Already up to date (newest release: {latest})"),
            Self::Available { latest } => write!(f, "Version {latest} is available"),
            Self::Installed { version, previous } => write!(
                f,
                "Installed version {version}. Restart the agent to use it. The previous version is kept as {}",
                previous.display()
            ),
        }
    }
}

pub struct Updater {
    pub url: Url,
    pub public_key: String,
    pub current: Version,
    pub asset: String,
    /// The binary to replace.
    pub target: PathBuf,
    client: Client,
    net: NetPolicy,
}

impl Updater {
    pub fn new(
        url: &str,
        public_key: &str,
        current: &str,
        asset: String,
        target: PathBuf,
        net: NetPolicy,
    ) -> Result<Self> {
        Ok(Self {
            url: Url::parse(url).context("update_url is not a valid URL")?,
            public_key: public_key.to_owned(),
            current: Version::parse(current)?,
            asset,
            target,
            client: net
                .http_client(5)
                .read_timeout(Duration::from_secs(30))
                .timeout(Duration::from_secs(15 * 60))
                .build()?,
            net,
        })
    }

    /// Downloads `url`, refusing more than `max` bytes. Each chunk goes to the file and the hash.
    async fn get(&self, url: &Url, max: usize, file: Option<&mut tokio::fs::File>) -> Result<Download> {
        self.net.check_url(url)?;
        let r = self
            .client
            .get(url.clone())
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .with_context(|| format!("could not download {url}"))?;
        let (mut size, mut hash, mut data, mut file) = (0, Sha256::new(), Vec::new(), file);
        let mut body = r.bytes_stream();
        while let Some(chunk) = body.next().await {
            let chunk = chunk.with_context(|| format!("the download of {url} was interrupted"))?;
            size += chunk.len();
            ensure!(size <= max, "{url} is larger than expected");
            hash.update(&chunk);
            match &mut file {
                Some(f) => f.write_all(&chunk).await.context("could not store the download")?,
                None => data.extend_from_slice(&chunk),
            }
        }
        if let Some(f) = file {
            f.sync_all().await.context("could not store the download")?;
        }
        Ok(Download { data, sha256: hex::encode(hash.finalize()) })
    }

    async fn text(&self, url: &Url) -> Result<Vec<u8>> {
        Ok(self.get(url, MAX_METADATA, None).await?.data)
    }

    async fn latest(&self) -> Result<(Version, Release)> {
        let release: Release = serde_json::from_slice(&self.text(&self.url).await?)
            .context("the release information could not be understood")?;
        let version = Version::parse(release.tag_name.trim_start_matches('v'))
            .with_context(|| format!("`{}` is not a version", release.tag_name))?;
        Ok((version, release))
    }

    pub async fn check(&self) -> Result<Outcome> {
        let (latest, _) = self.latest().await?;
        Ok(if latest > self.current { Outcome::Available { latest } } else { Outcome::Current { latest } })
    }

    pub async fn install(&self) -> Result<Outcome> {
        let (latest, release) = self.latest().await?;
        if latest <= self.current {
            return Ok(Outcome::Current { latest });
        }
        let asset = |name: &str| {
            release
                .assets
                .iter()
                .find(|a| a.name == name)
                .map(|a| &a.browser_download_url)
                .with_context(|| format!("release {latest} has no file named {name}"))
        };
        let binary = asset(&self.asset)?;
        let sums = self.text(asset("SHA256SUMS")?).await?;
        let sig = self.text(asset("SHA256SUMS.sig")?).await?;
        ensure!(
            signature::verify(&self.public_key, &sums, &String::from_utf8_lossy(&sig)),
            "the signature of release {latest} is not valid; nothing was installed"
        );
        let expected = checksum(&sums, &self.asset)
            .with_context(|| format!("SHA256SUMS of release {latest} does not list {}", self.asset))?;

        // Staged next to the target, because a rename is only atomic within one file system.
        let dir = self.target.parent().context("the agent binary has no parent directory")?;
        let staged = tempfile::Builder::new()
            .prefix(".monitorly-agent-update-")
            .suffix(std::env::consts::EXE_SUFFIX)
            .tempfile_in(dir)
            .with_context(|| format!("no permission to write to {}", dir.display()))?;
        let (file, staged) = staged.into_parts();
        let mut file = tokio::fs::File::from_std(file);
        let got = self.get(binary, MAX_BINARY, Some(&mut file)).await?;
        // An open handle would prevent the file from being executed.
        drop(file.into_std().await);
        ensure!(
            got.sha256 == expected,
            "the checksum of the downloaded file is wrong; nothing was installed"
        );
        executable(&staged)?;

        let actual = version_of(&staged).await.context("the downloaded version does not start")?;
        ensure!(
            actual == latest && actual > self.current,
            "the release is labelled {latest} but contains version {actual}; nothing was installed"
        );
        let previous = swap(staged, &self.target)?;
        match version_of(&self.target).await {
            Ok(v) if v == latest => Ok(Outcome::Installed { version: latest, previous }),
            other => {
                restore(&previous, &self.target)?;
                match other {
                    Err(e) => Err(e.context("the new version did not start; the previous one was restored")),
                    Ok(v) => bail!("unexpected version {v} after the update; the previous one was restored"),
                }
            }
        }
    }
}

struct Download {
    data: Vec<u8>,
    sha256: String,
}

/// Finds a file in `sha256sum` output: `<hex>  <name>`, with `*` before names in binary mode.
fn checksum(sums: &[u8], name: &str) -> Option<String> {
    std::str::from_utf8(sums).ok()?.lines().find_map(|l| {
        let (hash, file) = l.split_once(char::is_whitespace)?;
        let ok = file.trim().trim_start_matches('*') == name
            && hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit());
        ok.then(|| hash.to_ascii_lowercase())
    })
}

#[cfg(unix)]
fn executable(p: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755))
        .context("could not mark as executable")
}
#[cfg(not(unix))]
fn executable(_: &Path) -> Result<()> {
    Ok(())
}

async fn version_of(exe: &Path) -> Result<Version> {
    let run = async {
        loop {
            let run = tokio::process::Command::new(exe)
                .arg("--version")
                .stdin(std::process::Stdio::null())
                .kill_on_drop(true)
                .output();
            match run.await {
                // A script check that starts at this moment inherits the handle used for writing the
                // file, until it runs its own program.
                Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                done => return done,
            }
        }
    };
    let out = tokio::time::timeout(Duration::from_secs(20), run).await.context("no answer in time")??;
    ensure!(out.status.success(), "it exited with {}", out.status);
    let text = String::from_utf8_lossy(&out.stdout);
    let v = text.split_whitespace().last().context("it did not report a version")?;
    Version::parse(v).with_context(|| format!("`{v}` is not a version"))
}

fn old_path(target: &Path) -> PathBuf {
    let mut s = target.as_os_str().to_owned();
    s.push(".old");
    s.into()
}

/// Puts `staged` in place of `target` and returns where the previous binary went.
fn swap(staged: tempfile::TempPath, target: &Path) -> Result<PathBuf> {
    let old = old_path(target);
    let backup = || format!("could not keep a copy as {}", old.display());
    if old.exists() {
        std::fs::remove_file(&old).with_context(backup)?;
    }
    if cfg!(windows) {
        // A running program can be renamed on Windows but not overwritten.
        std::fs::rename(target, &old).with_context(backup)?;
        if let Err(e) = staged.persist(target) {
            restore(&old, target)?;
            return Err(e.error).context("could not install the new version; nothing was changed");
        }
    } else {
        std::fs::copy(target, &old).with_context(backup)?;
        staged
            .persist(target)
            .map_err(|e| e.error)
            .context("could not install the new version; nothing was changed")?;
    }
    Ok(old)
}

fn restore(old: &Path, target: &Path) -> Result<()> {
    std::fs::rename(old, target).with_context(|| {
        format!(
            "the previous version could not be restored; rename {} to {} by hand",
            old.display(),
            target.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_checksum_files() {
        let h = "A".repeat(64);
        let s = format!("{}  other\n{h}  agent\n{h} *binary\nshort  bad\n", "b".repeat(64));
        assert_eq!(checksum(s.as_bytes(), "agent"), Some("a".repeat(64)));
        assert_eq!(checksum(s.as_bytes(), "binary"), Some("a".repeat(64)));
        assert_eq!(checksum(s.as_bytes(), "bad"), None);
        assert_eq!(checksum(s.as_bytes(), "agen"), None);
    }

    #[test]
    fn swapping_can_be_undone() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("agent");
        std::fs::write(&target, "one").unwrap();
        for _ in 0..2 {
            let staged = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
            std::fs::write(staged.path(), "two").unwrap();
            let old = swap(staged.into_temp_path(), &target).unwrap();
            assert_eq!(std::fs::read_to_string(&target).unwrap(), "two");
            restore(&old, &target).unwrap();
            assert_eq!(std::fs::read_to_string(&target).unwrap(), "one");
        }
    }

    #[test]
    fn asset_is_named_after_the_target() {
        assert!(
            asset_name().starts_with("monitorly-agent-") && asset_name().contains(std::env::consts::ARCH)
        );
    }
}
