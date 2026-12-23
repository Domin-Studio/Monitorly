//! Random bearer tokens (stored as SHA-256) and HMAC request signatures.

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

/// A new token. Show `plain` once and store only `hash`.
pub struct NewToken {
    pub plain: String,
    pub hash: String,
    /// Safe to display so users can recognise a token.
    pub prefix: String,
}

/// 256 bits of entropy, so an unsalted fast hash is sufficient for storage.
pub fn generate(kind: &str) -> NewToken {
    let plain = format!("{kind}_{}", URL_SAFE_NO_PAD.encode(crate::random_bytes::<32>()));
    let prefix = plain[..kind.len() + 7].to_owned();
    NewToken { hash: hash(&plain), prefix, plain }
}

pub fn hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.ct_eq(b).into()
}

/// Maximum accepted clock difference for signed requests.
pub const SIGNATURE_WINDOW_MS: i64 = 5 * 60 * 1000;

/// Signs `"{timestamp_ms}.{body}"` and returns `v1=<hex>`.
pub fn sign(key: &[u8], timestamp_ms: i64, body: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts keys of any length");
    mac.update(timestamp_ms.to_string().as_bytes());
    mac.update(b".");
    mac.update(body);
    format!("v1={}", hex::encode(mac.finalize().into_bytes()))
}

pub fn verify_signature(key: &[u8], timestamp_ms: i64, body: &[u8], signature: &str, now_ms: i64) -> bool {
    now_ms.abs_diff(timestamp_ms) <= SIGNATURE_WINDOW_MS as u64
        && constant_time_eq(sign(key, timestamp_ms, body).as_bytes(), signature.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens() {
        let t = generate("mly");
        assert!(t.plain.starts_with("mly_") && t.plain.len() == 47);
        assert_eq!(hash(&t.plain), t.hash);
        assert!(t.plain.starts_with(&t.prefix));
    }

    #[test]
    fn signatures_expire_and_detect_tampering() {
        let s = sign(b"k", 1_000_000, b"body");
        assert!(verify_signature(b"k", 1_000_000, b"body", &s, 1_000_500));
        assert!(!verify_signature(b"k", 1_000_000, b"body!", &s, 1_000_500));
        assert!(!verify_signature(b"other", 1_000_000, b"body", &s, 1_000_500));
        assert!(!verify_signature(b"k", 1_000_000, b"body", &s, 1_000_000 + SIGNATURE_WINDOW_MS + 1));
        assert!(!verify_signature(b"k", i64::MIN, b"body", &s, i64::MAX));
    }
}
