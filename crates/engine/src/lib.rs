//! Decision logic without I/O. The server feeds in results and clocks; this crate decides what they
//! mean. Keeping it pure makes every rule below directly testable.

pub mod alerts;
pub mod heartbeat;
pub mod state;
pub mod template;
pub mod time;
pub mod uptime;
