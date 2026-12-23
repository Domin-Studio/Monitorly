//! Domain types shared by the Monitorly server, agent, CLI and extension crates.
//!
//! Everything here is plain data plus small pure helpers. These types *are* the wire format:
//! the REST API, the agent protocol and the database JSON columns all use them.

pub mod agent;
pub mod check;
pub mod error;
pub mod event;
pub mod logfile;
pub mod model;
pub mod permission;
pub mod time;

pub use error::{Error, Result};

/// Milliseconds since the Unix epoch. Every timestamp in Monitorly uses this unit.
pub type Millis = i64;

pub fn now_ms() -> Millis {
    jiff::Timestamp::now().as_millisecond()
}

/// Creates a time-ordered identifier such as `mon_0192f0c1...`.
pub fn new_id(prefix: &str) -> String {
    format!("{prefix}_{}", uuid::Uuid::now_v7().simple())
}

/// Placeholder shown instead of a secret value.
pub const MASK: &str = "••••••••";

#[cfg(test)]
mod tests {
    #[test]
    fn ids_are_prefixed_and_unique() {
        let a = super::new_id("mon");
        assert!(a.starts_with("mon_") && a.len() == 36);
        assert_ne!(a, super::new_id("mon"));
    }
}
