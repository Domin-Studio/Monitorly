//! Write Monitorly plugins in Rust.
//!
//! Implement [`Plugin`], export it with [`export_plugin!`], build for `wasm32-unknown-unknown` and
//! package the result. docs/plugin-development.md walks through the whole process.
//!
//! ```
//! use monitorly_plugin_sdk::prelude::*;
//!
//! struct Ping;
//!
//! #[derive(serde::Deserialize)]
//! struct Config {
//!     url: String,
//! }
//!
//! impl Plugin for Ping {
//!     fn check(_: &Context, request: CheckRequest) -> Result<CheckOutcome> {
//!         let config: Config = request.config()?;
//!         Ok(match host::http(HttpRequest::get(&config.url)) {
//!             Ok(r) if r.is_success() => CheckOutcome::up(r.latency_ms, "Answered"),
//!             Ok(r) => CheckOutcome::down(FailureKind::Status, format!("Status {}", r.status)),
//!             Err(e) => CheckOutcome::down(FailureKind::Connect, e),
//!         })
//!     }
//! }
//!
//! export_plugin!(Ping);
//! # fn main() {
//! // Plugins are ordinary Rust, so they can be tested without WebAssembly.
//! let mock = testing::MockHost::new().respond("GET", "https://example.com/", 200, "ok").install();
//! let request = CheckRequest::new(serde_json::json!({ "url": "https://example.com/" }));
//! assert_eq!(Ping::check(&Context::default(), request).unwrap().status, CheckStatus::Up);
//! assert_eq!(mock.requests().len(), 1);
//! # }
//! ```

#[doc(hidden)]
pub mod abi;
pub mod host;
#[cfg(not(target_arch = "wasm32"))]
pub mod testing;
pub mod time;
pub mod types;
pub mod ui;

use serde::de::DeserializeOwned;
use serde_json::Value;

pub use types::*;

pub mod prelude {
    #[cfg(not(target_arch = "wasm32"))]
    pub use crate::testing;
    pub use crate::{Context, Error, Plugin, Result, export_plugin, host, types::*, ui, url_encode};
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// A failure reported to Monitorly. It is shown to the user, so keep secrets out of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub message: String,
    /// Whether trying again later may help. Notifications are retried only when this is set.
    pub retryable: bool,
    pub(crate) unsupported: bool,
}

impl Error {
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), retryable: false, unsupported: false }
    }

    pub fn retryable(message: impl Into<String>) -> Self {
        Self { retryable: true, ..Self::new(message) }
    }

    fn unsupported() -> Self {
        Self { unsupported: true, ..Self::new("not implemented") }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Self::new(e.to_string())
    }
}

/// What every call receives besides its own input.
#[derive(Debug, Clone, Default)]
pub struct Context {
    settings: Value,
}

impl Context {
    pub fn new(settings: Value) -> Self {
        Self { settings }
    }

    /// The instance-wide settings declared by `settings_schema`.
    pub fn settings<T: DeserializeOwned>(&self) -> Result<T> {
        let v =
            if self.settings.is_null() { Value::Object(Default::default()) } else { self.settings.clone() };
        serde_json::from_value(v).map_err(|e| Error::new(format!("invalid plugin settings: {e}")))
    }
}

/// The methods Monitorly calls. Implement those that belong to the capabilities in your manifest.
///
/// There is no `self`: each call runs in a fresh instance, so statics do not survive either. Keep
/// state in [`host::kv_set`].
pub trait Plugin {
    /// `monitor`: run one check. Return `Ok` with a `down` outcome when the target has a problem, and
    /// `Err` only when the check itself could not run, e.g. because its configuration is wrong.
    fn check(_: &Context, _: CheckRequest) -> Result<CheckOutcome> {
        Err(Error::unsupported())
    }

    /// `notifier`: deliver one message.
    fn notify(_: &Context, _: NotifyRequest) -> Result<()> {
        Err(Error::unsupported())
    }

    /// `provider`: current and recent incidents. Return resolved ones too, so they can be closed.
    fn fetch_provider(_: &Context, _: ProviderRequest) -> Result<Vec<ProviderItem>> {
        Err(Error::unsupported())
    }

    /// `widget`: content for a dashboard widget.
    fn render_widget(_: &Context, _: WidgetRequest) -> Result<ui::View> {
        Err(Error::unsupported())
    }

    /// `status_component`: content for a public status page. Everything returned is public.
    fn render_status(_: &Context, _: StatusRequest) -> Result<ui::View> {
        Err(Error::unsupported())
    }

    /// `data_source`: tabular data.
    fn fetch_source(_: &Context, _: SourceRequest) -> Result<DataSet> {
        Err(Error::unsupported())
    }

    /// `auth_provider`: `Ok(None)` refuses the credentials, `Err` means the check could not be made.
    fn authenticate(_: &Context, _: Credentials) -> Result<Option<Identity>> {
        Err(Error::unsupported())
    }

    /// `action`: run an automation step. The returned value is recorded with the run.
    fn run_action(_: &Context, _: ActionRequest) -> Result<Value> {
        Err(Error::unsupported())
    }

    /// Permission `events`: called for every event. Keep it short.
    fn on_event(_: &Context, _: Event) -> Result<()> {
        Err(Error::unsupported())
    }
}

/// Percent-encodes text for use as one path segment or query value.
pub fn url_encode(s: &str) -> String {
    s.bytes().fold(String::with_capacity(s.len()), |mut out, b| {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
        out
    })
}

/// Generates the WebAssembly exports for a [`Plugin`]. Use it once per crate.
#[macro_export]
macro_rules! export_plugin {
    ($plugin:ty) => {
        #[cfg(target_arch = "wasm32")]
        const _: () = {
            #[allow(unsafe_code)]
            #[unsafe(no_mangle)]
            extern "C" fn monitorly_alloc(len: u32) -> u32 {
                $crate::abi::alloc(len)
            }

            #[allow(unsafe_code)]
            #[unsafe(no_mangle)]
            extern "C" fn monitorly_call(_ptr: u32, _len: u32) -> u64 {
                $crate::abi::call::<$plugin>()
            }
        };
        #[cfg(not(target_arch = "wasm32"))]
        const _: fn(&[u8]) -> Vec<u8> = $crate::abi::dispatch::<$plugin>;
    };
}

#[cfg(test)]
mod tests {
    #[test]
    fn url_encoding() {
        assert_eq!(super::url_encode("!a/b c:é?"), "%21a%2Fb%20c%3A%C3%A9%3F");
    }
}
