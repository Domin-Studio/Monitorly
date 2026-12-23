//! `.mplug` packages: a zip archive holding the manifest, the module and optional documentation.

use std::{
    collections::BTreeMap,
    io::{Cursor, Read, Write},
};

use monitorly_core::{Error, Result};
use monitorly_security::signature;
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

use crate::manifest::{Manifest, PermissionPrompt, version_problems};

pub const MAX_WASM: usize = 8 * 1024 * 1024;
/// Limit for the package file and, separately, for everything it expands to.
pub const MAX_TOTAL: usize = 16 * 1024 * 1024;

const MANIFEST: &str = "manifest.json";
const WASM: &str = "plugin.wasm";
const README: &str = "README.md";
const CHANGELOG: &str = "CHANGELOG.md";
const ICON: &str = "icon.svg";
const SIGNATURE: &str = "signature.json";

/// Every file a package may contain, with its size limit. There is no reason to accept others, and
/// matching names exactly leaves no room for path traversal.
const FILES: [(&str, usize); 6] = [
    (MANIFEST, 256 * 1024),
    (WASM, MAX_WASM),
    (README, 512 * 1024),
    (CHANGELOG, 512 * 1024),
    (ICON, 64 * 1024),
    (SIGNATURE, 4 * 1024),
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SignatureFile {
    public_key: String,
    signature: String,
}

/// Raw input for [`Package::build`].
#[derive(Debug, Clone, Default)]
pub struct PackageContents {
    pub manifest: Vec<u8>,
    pub wasm: Vec<u8>,
    pub readme: Option<String>,
    pub changelog: Option<String>,
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trust {
    /// Signed by a key the operator trusts.
    Verified,
    /// Intact, but signed by an unknown key.
    Signed,
    Unsigned,
}

impl Trust {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Signed => "signed",
            Self::Unsigned => "unsigned",
        }
    }
}

/// A parsed package. If it carries a signature, the signature has been checked.
#[derive(Debug, Clone)]
pub struct Package {
    pub manifest: Manifest,
    pub wasm: Vec<u8>,
    pub readme: Option<String>,
    pub changelog: Option<String>,
    /// Untrusted SVG and not covered by the signature. Show it through `<img>`, never inline.
    pub icon: Option<String>,
    signer: Option<String>,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn signed_message(manifest: &[u8], wasm: &[u8]) -> Vec<u8> {
    format!("monitorly-plugin-v1\n{}\n{}\n", sha256_hex(manifest), sha256_hex(wasm)).into_bytes()
}

fn invalid(e: impl std::fmt::Display) -> Error {
    Error::invalid(format!("not a valid plugin package: {e}"))
}

/// Reads the archive into memory, bounded by actual (not declared) sizes.
fn unzip(bytes: &[u8]) -> Result<BTreeMap<&'static str, Vec<u8>>> {
    if bytes.len() > MAX_TOTAL {
        return Err(invalid("the file is larger than 16 MiB"));
    }
    // Requiring the end record to be the last 22 bytes rules out appended data and archive comments;
    // its entry count exposes duplicate names, which the zip reader would silently merge.
    let end = bytes
        .len()
        .checked_sub(22)
        .and_then(|at| bytes[at..].strip_prefix(b"PK\x05\x06"))
        .ok_or_else(|| invalid("the zip archive is damaged"))?;
    let declared = usize::from(u16::from_le_bytes([end[6], end[7]]));
    if declared > FILES.len() {
        return Err(invalid("it contains too many files"));
    }
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(invalid)?;
    if zip.len() != declared || zip.offset() != 0 {
        return Err(invalid("it contains duplicate or hidden entries"));
    }
    let mut files = BTreeMap::new();
    let mut total = 0;
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(invalid)?;
        let raw = String::from_utf8_lossy(entry.name_raw()).into_owned();
        let Some((name, limit)) = FILES.iter().copied().find(|(n, _)| *n == raw) else {
            return Err(invalid(format!("unexpected file {raw:?}")));
        };
        let mut data = Vec::new();
        entry.take(limit as u64 + 1).read_to_end(&mut data).map_err(invalid)?;
        if data.len() > limit {
            return Err(invalid(format!("{name} is larger than {} KiB", limit / 1024)));
        }
        total += data.len();
        if total > MAX_TOTAL {
            return Err(invalid("its contents are larger than 16 MiB"));
        }
        files.insert(name, data);
    }
    Ok(files)
}

impl Package {
    /// Parses and verifies a package. Fails when a signature is present but wrong.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut files = unzip(bytes)?;
        let mut required =
            |name: &'static str| files.remove(name).ok_or_else(|| invalid(format!("{name} is missing")));
        let manifest_bytes = required(MANIFEST)?;
        let wasm = required(WASM)?;
        let manifest = Manifest::parse(&manifest_bytes)?;
        if !wasm.starts_with(b"\0asm") {
            return Err(invalid("plugin.wasm is not a WebAssembly module"));
        }
        let signer = match files.remove(SIGNATURE) {
            None => None,
            Some(raw) => {
                let s: SignatureFile = serde_json::from_slice(&raw).map_err(invalid)?;
                if !signature::verify(&s.public_key, &signed_message(&manifest_bytes, &wasm), &s.signature) {
                    return Err(invalid("the signature does not match; the package was modified"));
                }
                Some(s.public_key.trim().to_owned())
            }
        };
        let mut text = |name: &'static str| {
            files
                .remove(name)
                .map(|b| String::from_utf8(b).map_err(|_| invalid(format!("{name} is not UTF-8"))))
                .transpose()
        };
        let (readme, changelog, icon) = (text(README)?, text(CHANGELOG)?, text(ICON)?);
        Ok(Self { manifest, wasm, readme, changelog, icon, signer })
    }

    /// Creates a package, signed when a private key (base64 Ed25519) is given. The output is
    /// byte-for-byte reproducible for the same input.
    pub fn build(contents: &PackageContents, private_key: Option<&str>) -> Result<Vec<u8>> {
        Manifest::parse(&contents.manifest)?;
        let signature = private_key
            .map(|key| {
                let file = SignatureFile {
                    public_key: signature::public_key(key)?,
                    signature: signature::sign(key, &signed_message(&contents.manifest, &contents.wasm))?,
                };
                serde_json::to_vec_pretty(&file).map_err(|e| Error::Internal(e.to_string()))
            })
            .transpose()?;
        let bytes = |s: &'_ Option<String>| s.as_ref().map(|s| s.clone().into_bytes());
        let files = [
            (MANIFEST, Some(contents.manifest.clone())),
            (WASM, Some(contents.wasm.clone())),
            (README, bytes(&contents.readme)),
            (CHANGELOG, bytes(&contents.changelog)),
            (ICON, bytes(&contents.icon)),
            (SIGNATURE, signature),
        ];
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .last_modified_time(zip::DateTime::default());
        for (name, data) in files {
            if let Some(data) = data {
                zip.start_file(name, options).map_err(invalid)?;
                zip.write_all(&data).map_err(invalid)?;
            }
        }
        let out = zip.finish().map_err(invalid)?.into_inner();
        Self::parse(&out)?;
        Ok(out)
    }

    /// Re-packs an existing package with a signature.
    pub fn sign(bytes: &[u8], private_key: &str) -> Result<Vec<u8>> {
        let mut files = unzip(bytes)?;
        let text = |b: Option<Vec<u8>>| b.map(String::from_utf8).transpose().map_err(invalid);
        let contents = PackageContents {
            manifest: files.remove(MANIFEST).unwrap_or_default(),
            wasm: files.remove(WASM).unwrap_or_default(),
            readme: text(files.remove(README))?,
            changelog: text(files.remove(CHANGELOG))?,
            icon: text(files.remove(ICON))?,
        };
        Self::build(&contents, Some(private_key))
    }

    /// Public key that signed the package.
    pub fn signer(&self) -> Option<&str> {
        self.signer.as_deref()
    }

    /// A package with a broken signature never gets this far: [`Package::parse`] rejects it.
    pub fn trust(&self, trusted_keys: &[String]) -> Trust {
        match &self.signer {
            None => Trust::Unsigned,
            Some(k) if trusted_keys.iter().any(|t| t.trim() == k) => Trust::Verified,
            Some(_) => Trust::Signed,
        }
    }

    pub fn permission_prompts(&self) -> Vec<PermissionPrompt> {
        self.manifest.permissions.prompts()
    }

    /// Reasons this package cannot run here; empty means compatible.
    pub fn compatibility(&self, monitorly: &Version, installed: &BTreeMap<String, Version>) -> Vec<String> {
        let m = &self.manifest;
        let mut out = version_problems(m.api_version, &m.min_monitorly, monitorly);
        for (id, req) in &m.dependencies {
            match installed.get(id) {
                None => out.push(format!("It needs the plugin {id} {req}, which is not installed.")),
                Some(v) if !req.matches(v) => {
                    out.push(format!("It needs the plugin {id} {req}; version {v} is installed."));
                }
                Some(_) => {}
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::manifest::tests::sample;

    fn contents() -> PackageContents {
        PackageContents {
            manifest: sample().to_string().into_bytes(),
            wasm: b"\0asm\x01\0\0\0".to_vec(),
            readme: Some("# Demo".into()),
            ..Default::default()
        }
    }

    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = ZipWriter::new(Cursor::new(Vec::new()));
        for (n, d) in files {
            z.start_file(*n, SimpleFileOptions::default()).unwrap();
            z.write_all(d).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    fn message(r: Result<Package>) -> String {
        r.unwrap_err().to_string()
    }

    #[test]
    fn build_parse_and_trust() {
        let unsigned = Package::build(&contents(), None).unwrap();
        assert_eq!(unsigned, Package::build(&contents(), None).unwrap(), "reproducible");
        let p = Package::parse(&unsigned).unwrap();
        assert_eq!((p.trust(&[]), p.readme.as_deref()), (Trust::Unsigned, Some("# Demo")));

        let (private, public) = signature::generate_keypair();
        let p = Package::parse(&Package::sign(&unsigned, &private).unwrap()).unwrap();
        assert_eq!(p.trust(&[]), Trust::Signed);
        assert_eq!(p.trust(std::slice::from_ref(&public)), Trust::Verified);
        assert_eq!(p.trust(&[signature::generate_keypair().1]), Trust::Signed);
        assert_eq!(p.signer(), Some(public.as_str()));
    }

    #[test]
    fn tampering_with_a_signed_package_is_an_error() {
        let c = contents();
        let (private, public) = signature::generate_keypair();
        let sig = |m: &[u8], w: &[u8]| {
            json!({"public_key": public, "signature": signature::sign(&private, &signed_message(m, w)).unwrap()})
                .to_string()
        };
        let good = sig(&c.manifest, &c.wasm);
        let pack = |m: &[u8], w: &[u8], s: &str| {
            Package::parse(&zip_of(&[(MANIFEST, m), (WASM, w), (SIGNATURE, s.as_bytes())]))
        };
        assert!(pack(&c.manifest, &c.wasm, &good).is_ok());
        let mut wasm = c.wasm.clone();
        wasm.push(0);
        assert!(message(pack(&c.manifest, &wasm, &good)).contains("signature does not match"));
        let mut other = sample();
        other["permissions"] = json!({"http": ["*"]});
        assert!(message(pack(other.to_string().as_bytes(), &c.wasm, &good)).contains("signature"));
        let foreign_key = good.replace(&public, &signature::generate_keypair().1);
        assert!(message(pack(&c.manifest, &c.wasm, &foreign_key)).contains("signature"));
        assert!(pack(&c.manifest, &c.wasm, "{}").is_err());
    }

    #[test]
    fn hostile_archives() {
        let c = contents();
        let base: [(&str, &[u8]); 2] = [(MANIFEST, &c.manifest), (WASM, &c.wasm)];
        for name in ["../evil", "/etc/passwd", "a/plugin.wasm", "..\\evil", "Manifest.json"] {
            let z = zip_of(&[base[0], base[1], (name, b"x")]);
            assert!(message(Package::parse(&z)).contains("unexpected file"), "{name}");
        }
        assert!(message(Package::parse(&zip_of(&base[..1]))).contains("plugin.wasm is missing"));
        assert!(message(Package::parse(&zip_of(&[base[0], (WASM, b"MZ")]))).contains("not a WebAssembly"));
        assert!(Package::parse(b"").is_err());
        assert!(Package::parse(b"not a zip at all, just some text").is_err());
        assert!(Package::parse(&vec![0; MAX_TOTAL + 1]).is_err());

        let names: Vec<String> = (0..20).map(|i| format!("f{i}")).collect();
        let many: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), b"".as_slice())).collect();
        assert!(message(Package::parse(&zip_of(&many))).contains("too many files"));

        let mut trailing = zip_of(&base);
        trailing.extend_from_slice(b"extra");
        assert!(Package::parse(&trailing).is_err());
        let mut prefixed = b"#!/bin/sh\n".to_vec();
        prefixed.extend(zip_of(&base));
        assert!(Package::parse(&prefixed).is_err());
    }

    #[test]
    fn zip_bombs_stop_at_the_limit() {
        let c = contents();
        let zeros = vec![0u8; MAX_WASM + 1];
        let z = zip_of(&[(MANIFEST, &c.manifest), (WASM, &zeros)]);
        assert!(z.len() < 100_000, "highly compressed");
        assert!(message(Package::parse(&z)).contains("plugin.wasm is larger"));
    }

    #[test]
    fn duplicate_entries_are_rejected() {
        let c = contents();
        // The writer refuses duplicates, so rename an equally long entry in both headers.
        let mut other = sample();
        other["name"] = json!("Evil");
        let mut z = zip_of(&[
            (MANIFEST, &c.manifest),
            (WASM, &c.wasm),
            ("manifest.jsoX", other.to_string().as_bytes()),
        ]);
        while let Some(i) = z.windows(13).position(|w| w == b"manifest.jsoX") {
            z[i + 12] = b'n';
        }
        assert!(Package::parse(&z).is_err());
    }

    #[test]
    fn compatibility_lists_every_problem() {
        let mut m = sample();
        m["min_monitorly"] = json!(">=2.0.0");
        m["dependencies"] = json!({"example.a": "^1", "example.b": "^1", "example.c": "^1"});
        let c = PackageContents { manifest: m.to_string().into_bytes(), ..contents() };
        let p = Package::parse(&Package::build(&c, None).unwrap()).unwrap();
        let installed = BTreeMap::from([
            ("example.a".to_owned(), Version::new(1, 4, 0)),
            ("example.b".to_owned(), Version::new(2, 0, 0)),
        ]);
        let problems = p.compatibility(&Version::new(0, 1, 0), &installed);
        assert_eq!(problems.len(), 3, "{problems:?}");
        assert!(problems[1].contains("version 2.0.0 is installed"));
        assert!(problems[2].contains("not installed"));
    }
}
