//! Exposes the target triple: release assets are named after it, and `update` must fetch the match.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-env=MONITORLY_TARGET={}", std::env::var("TARGET").unwrap_or_default());
}
