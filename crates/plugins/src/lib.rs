//! Sandboxed WebAssembly plugins.
//!
//! A plugin is a `.mplug` package ([`Package`]): a manifest that declares what it adds and what it may
//! touch, plus one WebAssembly module. [`Runtime`] executes it in an interpreter with hard limits on
//! memory, instructions, wall-clock time and host calls. A plugin reaches the outside world only
//! through [`HostServices`], and every such call is checked against the permissions an administrator
//! granted. The guest side lives in `monitorly-plugin-sdk`; docs/plugin-development.md is the reference.

pub mod host;
pub mod manifest;
pub mod marketplace;
pub mod package;
pub mod runtime;
pub mod schema;
pub mod ui;
pub mod wire;

pub use host::{HostServices, HttpClient, HttpRequest, HttpResponse, LogLevel};
pub use manifest::{Capability, Manifest, PermissionPrompt, Permissions};
pub use package::{Package, PackageContents, Trust};
pub use runtime::{CallError, Limits, LoadedPlugin, Runtime};
pub use schema::validate_config;

/// Version of the guest ABI and of the method payloads. Bumped only for breaking changes.
pub const API_VERSION: u32 = 1;
