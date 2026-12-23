//! The Monitorly agent: executes checks on behalf of a server, within limits set on this machine.

pub mod client;
pub mod config;
pub mod logfile;
pub mod outbox;
pub mod policy;
pub mod state;
pub mod update;
