//! Ed25519 signatures for plugin packages and agent releases.

use base64::{Engine, engine::general_purpose::STANDARD as B64};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use monitorly_core::{Error, Result};

/// Returns `(private, public)`, both base64.
pub fn generate_keypair() -> (String, String) {
    let k = SigningKey::from_bytes(&crate::random_bytes());
    (B64.encode(k.to_bytes()), B64.encode(k.verifying_key().to_bytes()))
}

pub fn public_key(private_b64: &str) -> Result<String> {
    Ok(B64.encode(signing_key(private_b64)?.verifying_key().to_bytes()))
}

fn signing_key(private_b64: &str) -> Result<SigningKey> {
    let raw: [u8; 32] = B64
        .decode(private_b64.trim())
        .ok()
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| Error::invalid("private key must be 32 bytes of base64"))?;
    Ok(SigningKey::from_bytes(&raw))
}

pub fn sign(private_b64: &str, message: &[u8]) -> Result<String> {
    Ok(B64.encode(signing_key(private_b64)?.sign(message).to_bytes()))
}

pub fn verify(public_b64: &str, message: &[u8], signature_b64: &str) -> bool {
    let key = B64
        .decode(public_b64.trim())
        .ok()
        .and_then(|b| <[u8; 32]>::try_from(b).ok())
        .and_then(|b| VerifyingKey::from_bytes(&b).ok());
    let sig = B64.decode(signature_b64.trim()).ok().and_then(|b| Signature::from_slice(&b).ok());
    matches!((key, sig), (Some(k), Some(s)) if k.verify(message, &s).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_and_verify() {
        let (private, public) = generate_keypair();
        assert_eq!(public_key(&private).unwrap(), public);
        let s = sign(&private, b"data").unwrap();
        assert!(verify(&public, b"data", &s));
        assert!(!verify(&public, b"date", &s));
        assert!(!verify(&generate_keypair().1, b"data", &s));
        assert!(!verify("junk", b"data", "junk"));
    }
}
