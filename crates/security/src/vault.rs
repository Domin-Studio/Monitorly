//! Authenticated encryption for secrets at rest (XChaCha20-Poly1305).
//!
//! Ciphertexts carry the identifier of the key that produced them, so a new master key can be added
//! while older values stay readable until they are re-encrypted. The additional data binds a
//! ciphertext to its database record: a value copied to another row does not decrypt.

use std::path::Path;

use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD as B64};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use monitorly_core::{Error, Result};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

pub struct Vault {
    /// The first key encrypts; all keys decrypt.
    keys: Vec<(String, XChaCha20Poly1305)>,
    /// Derived key for signing internal values such as unsubscribe links.
    signing: Zeroizing<[u8; 32]>,
}

impl Vault {
    /// `encoded` holds one or more comma-separated 32-byte keys in base64 or hex, newest first.
    pub fn from_keys(encoded: &str) -> Result<Self> {
        let mut keys = Vec::new();
        let mut signing = None;
        for part in encoded.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let raw = Zeroizing::new(
                hex::decode(part)
                    .ok()
                    .filter(|b| b.len() == 32)
                    .or_else(|| B64.decode(part.trim_end_matches('=')).ok())
                    .ok_or_else(|| Error::invalid("master key is neither hex nor base64"))?,
            );
            let raw: Zeroizing<[u8; 32]> = Zeroizing::new(
                raw.as_slice()
                    .try_into()
                    .map_err(|_| Error::invalid("master key must be exactly 32 bytes"))?,
            );
            let id = hex::encode(&Sha256::digest([b"monitorly-key-id".as_slice(), &raw[..]].concat())[..4]);
            signing.get_or_insert_with(|| {
                Zeroizing::new(Sha256::digest([b"monitorly-signing".as_slice(), &raw[..]].concat()).into())
            });
            keys.push((id, XChaCha20Poly1305::new(&(*raw).into())));
        }
        let signing = signing.ok_or_else(|| Error::invalid("no master key configured"))?;
        Ok(Self { keys, signing })
    }

    /// Reads the key file, creating it with owner-only permissions on first start.
    pub fn load_or_create(path: &Path) -> Result<Self> {
        let io = |e: std::io::Error| Error::Internal(format!("master key file {}: {e}", path.display()));
        if !path.exists() {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(io)?;
            }
            let mut opts = std::fs::OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
            let mut f = opts.open(path).map_err(io)?;
            std::io::Write::write_all(&mut f, Self::generate_key().as_bytes()).map_err(io)?;
        }
        Self::from_keys(&Zeroizing::new(std::fs::read_to_string(path).map_err(io)?))
    }

    pub fn generate_key() -> String {
        base64::engine::general_purpose::STANDARD.encode(crate::random_bytes::<32>())
    }

    pub fn encrypt(&self, plain: &str, context: &str) -> Result<String> {
        let (id, cipher) = &self.keys[0];
        let nonce = crate::random_bytes::<24>();
        let ct = cipher
            .encrypt(&XNonce::from(nonce), Payload { msg: plain.as_bytes(), aad: context.as_bytes() })
            .map_err(|_| Error::Internal("encryption failed".into()))?;
        Ok(format!("v1.{id}.{}.{}", B64.encode(nonce), B64.encode(ct)))
    }

    pub fn decrypt(&self, stored: &str, context: &str) -> Result<Zeroizing<String>> {
        let bad = || Error::Internal("stored secret is malformed".into());
        let parts: Vec<&str> = stored.split('.').collect();
        let [version, id, nonce, ct] = parts[..] else { return Err(bad()) };
        if version != "v1" {
            return Err(bad());
        }
        let (_, cipher) = self.keys.iter().find(|(k, _)| k == id).ok_or_else(|| {
            Error::Internal(format!("secret was encrypted with unknown master key {id}; restore that key"))
        })?;
        let nonce: [u8; 24] = B64.decode(nonce).ok().and_then(|n| n.try_into().ok()).ok_or_else(bad)?;
        let ct = B64.decode(ct).map_err(|_| bad())?;
        let plain = cipher
            .decrypt(&XNonce::from(nonce), Payload { msg: &ct, aad: context.as_bytes() })
            .map_err(|_| Error::Internal("secret failed authentication".into()))?;
        String::from_utf8(plain).map(Zeroizing::new).map_err(|_| bad())
    }

    /// True when a value should be re-encrypted because a newer master key exists.
    pub fn is_stale(&self, stored: &str) -> bool {
        stored.split('.').nth(1) != Some(self.keys[0].0.as_str())
    }

    pub fn signing_key(&self) -> &[u8; 32] {
        &self.signing
    }
}

impl std::fmt::Debug for Vault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Vault({} keys)", self.keys.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_is_bound_to_context() {
        let v = Vault::from_keys(&Vault::generate_key()).unwrap();
        let c = v.encrypt("hunter2", "secret:1").unwrap();
        assert!(!c.contains("hunter2"));
        assert_eq!(v.decrypt(&c, "secret:1").unwrap().as_str(), "hunter2");
        assert!(v.decrypt(&c, "secret:2").is_err());
        assert_ne!(c, v.encrypt("hunter2", "secret:1").unwrap());
    }

    #[test]
    fn rotation() {
        let (old, new) = (Vault::generate_key(), Vault::generate_key());
        let c = Vault::from_keys(&old).unwrap().encrypt("x", "c").unwrap();
        let both = Vault::from_keys(&format!("{new},{old}")).unwrap();
        assert_eq!(both.decrypt(&c, "c").unwrap().as_str(), "x");
        assert!(both.is_stale(&c));
        assert!(!both.is_stale(&both.encrypt("x", "c").unwrap()));
        assert!(Vault::from_keys(&new).unwrap().decrypt(&c, "c").is_err());
    }

    #[test]
    fn bad_keys_and_values() {
        assert!(Vault::from_keys("").is_err());
        assert!(Vault::from_keys("c2hvcnQ=").is_err());
        let v = Vault::from_keys(&Vault::generate_key()).unwrap();
        for s in ["", "v1.a.b", "v2.a.b.c", "plaintext"] {
            assert!(v.decrypt(s, "").is_err());
        }
    }
}
