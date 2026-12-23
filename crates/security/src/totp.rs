//! RFC 6238 time-based one-time passwords (SHA-1, 6 digits, 30 seconds: what authenticator apps support).

use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;

const STEP_SECS: i64 = 30;
const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

pub fn new_secret() -> [u8; 20] {
    crate::random_bytes()
}

pub fn base32(data: &[u8]) -> String {
    let (mut out, mut acc, mut bits) = (String::new(), 0u32, 0);
    for b in data {
        acc = (acc << 8) | u32::from(*b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(ALPHABET[(acc >> bits) as usize & 31] as char);
        }
    }
    if bits > 0 {
        out.push(ALPHABET[(acc << (5 - bits)) as usize & 31] as char);
    }
    out
}

pub fn otpauth_url(secret: &[u8], account: &str) -> String {
    let mut u = url::Url::parse("otpauth://totp/").expect("static URL");
    u.set_path(&format!("Monitorly:{account}"));
    u.query_pairs_mut().append_pair("secret", &base32(secret)).append_pair("issuer", "Monitorly");
    u.to_string()
}

fn code_at(secret: &[u8], step: i64) -> u32 {
    let mut mac = Hmac::<Sha1>::new_from_slice(secret).expect("HMAC accepts keys of any length");
    mac.update(&step.to_be_bytes());
    let h = mac.finalize().into_bytes();
    let o = (h[19] & 15) as usize;
    (u32::from_be_bytes([h[o], h[o + 1], h[o + 2], h[o + 3]]) & 0x7fff_ffff) % 1_000_000
}

pub fn current_code(secret: &[u8], now_ms: i64) -> String {
    format!("{:06}", code_at(secret, now_ms / 1000 / STEP_SECS))
}

/// Accepts the adjacent steps for clock drift and returns the matched step. Callers store it and pass
/// it as `last_step` next time, which makes every code single-use.
pub fn verify(secret: &[u8], code: &str, now_ms: i64, last_step: i64) -> Option<i64> {
    let code = code.replace(' ', "");
    if code.len() != 6 {
        return None;
    }
    let now = now_ms / 1000 / STEP_SECS;
    (now - 1..=now + 1).find(|s| {
        *s > last_step
            && crate::token::constant_time_eq(
                format!("{:06}", code_at(secret, *s)).as_bytes(),
                code.as_bytes(),
            )
    })
}

/// Ten single-use recovery codes such as `K7QF-9ZXM-22PA`.
pub fn recovery_codes() -> Vec<String> {
    (0..10)
        .map(|_| {
            let s = base32(&crate::random_bytes::<8>());
            format!("{}-{}-{}", &s[..4], &s[4..8], &s[8..12])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc_6238_vectors() {
        let s = b"12345678901234567890";
        assert_eq!(current_code(s, 59_000), "287082");
        assert_eq!(current_code(s, 1_111_111_109_000), "081804");
        assert_eq!(current_code(s, 20_000_000_000_000), "353130");
        assert_eq!(base32(b"foobar"), "MZXW6YTBOI");
    }

    #[test]
    fn codes_are_single_use() {
        let s = new_secret();
        let c = current_code(&s, 90_000);
        let step = verify(&s, &c, 90_000, 0).unwrap();
        assert_eq!(verify(&s, &c, 90_000, step), None);
    }

    #[test]
    fn otpauth_is_escaped() {
        let u = otpauth_url(b"12345678901234567890", "a b@example.com");
        assert!(u.starts_with("otpauth://totp/Monitorly:a%20b@example.com?secret="), "{u}");
    }
}
