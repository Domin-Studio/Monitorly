//! Self-update against a local release server. The "new release" is the agent built for these tests.

use std::{collections::HashMap, path::PathBuf, sync::Arc};

use axum::{Router, extract::Path, http::StatusCode, routing::get};
use monitorly_agent::update::{Outcome, Updater};
use monitorly_security::{NetPolicy, signature};
use semver::Version;
use serde_json::json;
use sha2::{Digest, Sha256};

const BUILT: &str = env!("CARGO_PKG_VERSION");
const ASSET: &str = "monitorly-agent-test";

struct Release {
    tag: String,
    files: HashMap<String, Vec<u8>>,
    public_key: String,
}

impl Release {
    /// A correct release carrying `binary`.
    fn new(tag: &str, binary: Vec<u8>) -> Self {
        let (private, public_key) = signature::generate_keypair();
        let sums = format!("{}  {ASSET}\n", hex::encode(Sha256::digest(&binary)));
        let sig = signature::sign(&private, sums.as_bytes()).unwrap();
        let files = HashMap::from([
            (ASSET.to_owned(), binary),
            ("SHA256SUMS".to_owned(), sums.into_bytes()),
            ("SHA256SUMS.sig".to_owned(), format!("{sig}\n").into_bytes()),
        ]);
        Self { tag: tag.into(), files, public_key }
    }

    async fn serve(self, current: &str) -> (Updater, tempfile::TempDir) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let assets: Vec<_> = self
            .files
            .keys()
            .map(|n| json!({"name": n, "browser_download_url": format!("{base}/files/{n}")}))
            .collect();
        let latest = json!({"tag_name": self.tag, "assets": assets}).to_string();
        let files = Arc::new(self.files);
        let app = Router::new().route("/latest", get(move || async { latest })).route(
            "/files/{name}",
            get(move |Path(n): Path<String>| {
                let files = files.clone();
                async move { files.get(&n).cloned().ok_or(StatusCode::NOT_FOUND) }
            }),
        );
        tokio::spawn(async { axum::serve(listener, app).await });
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join(format!("agent{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&target, "previous").unwrap();
        let u = Updater::new(
            &format!("{base}/latest"),
            &self.public_key,
            current,
            ASSET.into(),
            target,
            NetPolicy::permissive(),
        )
        .unwrap();
        (u, dir)
    }
}

fn agent() -> Vec<u8> {
    std::fs::read(env!("CARGO_BIN_EXE_monitorly-agent")).unwrap()
}

/// The update failed, the old binary is untouched and nothing was left behind.
async fn refused(u: &Updater, dir: &tempfile::TempDir, hint: &str) {
    let e = format!("{:#}", u.install().await.unwrap_err());
    assert!(e.contains(hint), "expected `{hint}` in: {e}");
    assert_eq!(std::fs::read(&u.target).unwrap(), b"previous");
    let files: Vec<PathBuf> = std::fs::read_dir(dir.path()).unwrap().map(|f| f.unwrap().path()).collect();
    assert_eq!(files, std::slice::from_ref(&u.target));
}

#[tokio::test]
async fn installs_a_newer_signed_release_and_keeps_the_old_binary() {
    let (u, _dir) = Release::new(&format!("v{BUILT}"), agent()).serve("0.0.1").await;
    let version = Version::parse(BUILT).unwrap();
    assert_eq!(u.check().await.unwrap(), Outcome::Available { latest: version.clone() });
    assert_eq!(std::fs::read(&u.target).unwrap(), b"previous");
    let Outcome::Installed { version: v, previous } = u.install().await.unwrap() else { panic!() };
    assert_eq!(v, version);
    assert_eq!(std::fs::read(previous).unwrap(), b"previous");
    assert_eq!(std::fs::read(&u.target).unwrap(), agent());
}

#[tokio::test]
async fn same_and_older_releases_are_not_installed() {
    for current in [BUILT, "99.0.0"] {
        let (u, _dir) = Release::new(&format!("v{BUILT}"), agent()).serve(current).await;
        assert!(matches!(u.check().await.unwrap(), Outcome::Current { .. }));
        assert!(matches!(u.install().await.unwrap(), Outcome::Current { .. }));
        assert_eq!(std::fs::read(&u.target).unwrap(), b"previous");
    }
}

#[tokio::test]
async fn an_old_release_under_a_new_name_is_refused() {
    // Everything is correctly signed; only the label lies.
    let (u, dir) = Release::new("v99.0.0", agent()).serve("50.0.0").await;
    refused(&u, &dir, "contains version").await;
}

#[tokio::test]
async fn tampered_files_are_refused() {
    let mut r = Release::new("v99.0.0", agent());
    r.files.get_mut(ASSET).unwrap().push(0);
    let (u, dir) = r.serve("0.0.1").await;
    refused(&u, &dir, "checksum").await;

    // Adjusting the checksum as well breaks the signature.
    let mut r = Release::new("v99.0.0", agent());
    let other = Release::new("v99.0.0", b"malware".to_vec());
    r.files.insert(ASSET.into(), other.files[ASSET].clone());
    r.files.insert("SHA256SUMS".into(), other.files["SHA256SUMS"].clone());
    let (u, dir) = r.serve("0.0.1").await;
    refused(&u, &dir, "signature").await;
}

#[tokio::test]
async fn foreign_and_missing_signatures_are_refused() {
    let mut r = Release::new("v99.0.0", agent());
    let other = Release::new("v99.0.0", agent());
    r.files.insert("SHA256SUMS.sig".into(), other.files["SHA256SUMS.sig"].clone());
    let (u, dir) = r.serve("0.0.1").await;
    refused(&u, &dir, "signature").await;

    for (name, hint) in [("SHA256SUMS.sig", "SHA256SUMS.sig"), ("SHA256SUMS", "SHA256SUMS"), (ASSET, ASSET)] {
        let mut r = Release::new("v99.0.0", agent());
        r.files.remove(name);
        let (u, dir) = r.serve("0.0.1").await;
        refused(&u, &dir, hint).await;
    }

    let mut r = Release::new("v99.0.0", agent());
    r.public_key.clear();
    let (u, dir) = r.serve("0.0.1").await;
    refused(&u, &dir, "signature").await;
}

#[tokio::test]
async fn a_release_that_does_not_start_is_refused() {
    let (u, dir) = Release::new("v99.0.0", b"not a program".to_vec()).serve("0.0.1").await;
    refused(&u, &dir, "does not start").await;
}
