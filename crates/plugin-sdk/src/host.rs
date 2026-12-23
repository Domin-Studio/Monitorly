//! Functions provided by Monitorly. Each needs the matching permission in the manifest *and* the
//! administrator's consent; without it they return an error the plugin can handle.
//!
//! In native builds (unit tests) they are answered by [`crate::testing::MockHost`].

use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::types::{HttpRequest, HttpResponse};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

#[cfg(target_arch = "wasm32")]
fn request(name: &str, args: &Value) -> Result<Value, String> {
    let reply = crate::abi::wasm::imports::request(name, args.to_string().as_bytes());
    let mut reply: Value = serde_json::from_slice(&reply).map_err(|e| e.to_string())?;
    match reply["error"].as_str() {
        Some(e) => Err(e.to_owned()),
        None => Ok(reply["ok"].take()),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn request(name: &str, args: &Value) -> Result<Value, String> {
    crate::testing::answer(name, args)
}

/// Sends an HTTP request. Any status is a success here; `Err` means no response was received.
/// Redirects are not followed: read the `location` header and send another request if you want to.
pub fn http(req: HttpRequest) -> Result<HttpResponse, String> {
    let args = serde_json::to_value(req).map_err(|e| e.to_string())?;
    serde_json::from_value(request("http", &args)?).map_err(|e| e.to_string())
}

/// Reads a stored value; `None` when the key does not exist. Needs `storage`.
pub fn kv_get(key: &str) -> Result<Option<String>, String> {
    Ok(request("kv_get", &json!({ "key": key }))?.as_str().map(str::to_owned))
}

/// Stores a value. Calls can overlap and there are no transactions, so give independent facts their
/// own keys instead of rewriting one large value.
pub fn kv_set(key: &str, value: &str) -> Result<(), String> {
    request("kv_set", &json!({ "key": key, "value": value })).map(|_| ())
}

pub fn kv_delete(key: &str) -> Result<(), String> {
    request("kv_delete", &json!({ "key": key })).map(|_| ())
}

/// [`kv_get`] for JSON. A value that no longer fits `T` is an error.
pub fn kv_get_json<T: DeserializeOwned>(key: &str) -> Result<Option<T>, String> {
    kv_get(key)?.map(|v| serde_json::from_str(&v).map_err(|e| e.to_string())).transpose()
}

pub fn kv_set_json<T: Serialize>(key: &str, value: &T) -> Result<(), String> {
    kv_set(key, &serde_json::to_string(value).map_err(|e| e.to_string())?)
}

/// Reads a secret listed under `permissions.secrets`; `None` when it has no value yet. Monitorly looks
/// it up among the plugin's own settings.
pub fn secret(name: &str) -> Result<Option<String>, String> {
    Ok(request("secret", &json!({ "name": name }))?.as_str().map(str::to_owned))
}

/// Writes to the plugin's log in the dashboard. Do not log secrets.
pub fn log(level: Level, message: &str) {
    #[cfg(target_arch = "wasm32")]
    crate::abi::wasm::imports::write_log(level as u32, message);
    #[cfg(not(target_arch = "wasm32"))]
    crate::testing::record_log(level, message);
}

pub fn info(message: &str) {
    log(Level::Info, message);
}

pub fn warn(message: &str) {
    log(Level::Warn, message);
}

/// Milliseconds since the Unix epoch. `std::time` is not available in the sandbox.
pub fn now_ms() -> i64 {
    #[cfg(target_arch = "wasm32")]
    return crate::abi::wasm::imports::now_ms();
    #[cfg(not(target_arch = "wasm32"))]
    crate::testing::now()
}

/// Cryptographically secure random bytes, at most 256. Native tests get zeros.
pub fn random_bytes<const N: usize>() -> [u8; N] {
    #[cfg_attr(not(target_arch = "wasm32"), allow(unused_mut))]
    let mut b = [0; N];
    #[cfg(target_arch = "wasm32")]
    crate::abi::wasm::imports::fill_random(&mut b);
    b
}
