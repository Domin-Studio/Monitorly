//! Argon2id password hashing.

use argon2::{
    Argon2,
    password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash},
};
use monitorly_core::{Error, Result};

const COMMON: &[&str] = &[
    "password",
    "1234567890",
    "qwertyuiop",
    "letmein",
    "administrator",
    "monitorly",
    "iloveyou",
    "welcome",
    "changeme",
    "passw0rd",
];

/// Rejects passwords that are short, very common, or derived from the e-mail address.
pub fn validate(password: &str, email: &str) -> Result<()> {
    let count = password.chars().count();
    if count < 10 {
        return Err(Error::field("password", "must be at least 10 characters long"));
    }
    if password.len() > 512 {
        return Err(Error::field("password", "is too long"));
    }
    let lower = password.to_lowercase();
    let stem: String = lower.chars().filter(|c| c.is_alphabetic()).collect();
    let user = email.split('@').next().unwrap_or_default().to_lowercase();
    if COMMON.iter().any(|c| lower == *c || (!stem.is_empty() && stem == *c))
        || (user.len() > 3 && stem == user)
    {
        return Err(Error::field("password", "is too easy to guess"));
    }
    let first = lower.chars().next();
    if lower.chars().all(|c| Some(c) == first) {
        return Err(Error::field("password", "is too easy to guess"));
    }
    Ok(())
}

/// CPU-heavy: run inside `spawn_blocking`.
pub fn hash(password: &str) -> Result<String> {
    let salt = crate::random_bytes::<16>();
    Argon2::default()
        .hash_password_with_salt(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| Error::Internal(format!("password hashing failed: {e}")))
}

/// CPU-heavy: run inside `spawn_blocking`.
pub fn verify(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|h| Argon2::default().verify_password(password.as_bytes(), &h).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let h = hash("correct horse battery").unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert!(verify("correct horse battery", &h));
        assert!(!verify("wrong horse battery", &h));
        assert!(!verify("x", "not a hash"));
    }

    #[test]
    fn weak_passwords() {
        for p in ["short", "aaaaaaaaaaaa", "Password123", "jonathan1234"] {
            assert!(validate(p, "jonathan@example.com").is_err(), "{p}");
        }
        assert!(validate("violet-kettle-81", "jonathan@example.com").is_ok());
    }
}
