//! Security primitives. Only established implementations are used (RustCrypto, dalek, rustls);
//! this crate wires them together with safe defaults.

pub mod net;
pub mod password;
pub mod redact;
pub mod signature;
pub mod token;
pub mod totp;
pub mod vault;

pub use net::NetPolicy;
pub use redact::Redactor;
pub use vault::Vault;

/// Fills an array from the operating system's random source.
pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("the operating system random source must be available");
    b
}

/// Installs ring as the process-wide rustls provider. Call once at startup; later calls are no-ops.
///
/// rustls prefers aws-lc-rs for its post-quantum key exchange. Ring is a deliberate choice: it builds
/// on every supported platform without CMake or NASM. See docs/adr/0005-ring.md.
#[allow(deprecated)]
pub fn install_crypto_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}
