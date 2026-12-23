//! The boundary between a plugin and the host. Not part of the public API.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::{Context, Error, Plugin, Result};

#[derive(Deserialize)]
struct Call {
    method: String,
    #[serde(default)]
    input: Value,
    #[serde(default)]
    settings: Value,
}

#[derive(Deserialize)]
struct EventInput {
    event: crate::Event,
}

/// Decodes a call, runs it and encodes the reply.
pub fn dispatch<P: Plugin + ?Sized>(input: &[u8]) -> Vec<u8> {
    let result = serde_json::from_slice::<Call>(input).map_err(Error::from).and_then(run::<P>);
    let reply = match result {
        Ok(v) => json!({ "ok": v }),
        Err(e) => {
            json!({ "error": { "message": e.message, "retryable": e.retryable, "unsupported": e.unsupported } })
        }
    };
    reply.to_string().into_bytes()
}

fn run<P: Plugin + ?Sized>(call: Call) -> Result<Value> {
    fn arg<T: serde::de::DeserializeOwned>(v: Value) -> Result<T> {
        serde_json::from_value(v).map_err(|e| Error::new(format!("invalid input: {e}")))
    }
    let (ctx, input) = (Context::new(call.settings), call.input);
    let value = match call.method.as_str() {
        "monitor.check" => serde_json::to_value(P::check(&ctx, arg(input)?)?),
        "notifier.send" => serde_json::to_value(P::notify(&ctx, arg(input)?)?),
        "provider.fetch" => serde_json::to_value(P::fetch_provider(&ctx, arg(input)?)?),
        "widget.render" => serde_json::to_value(P::render_widget(&ctx, arg(input)?)?),
        "status.render" => serde_json::to_value(P::render_status(&ctx, arg(input)?)?),
        "source.fetch" => serde_json::to_value(P::fetch_source(&ctx, arg(input)?)?),
        "auth.authenticate" => serde_json::to_value(P::authenticate(&ctx, arg(input)?)?),
        "action.run" => P::run_action(&ctx, arg(input)?).map(Ok)?,
        "event" => serde_json::to_value(P::on_event(&ctx, arg::<EventInput>(input)?.event)?),
        _ => return Err(Error::unsupported()),
    };
    value.map_err(Error::from)
}

#[cfg(target_arch = "wasm32")]
pub use wasm::{alloc, call};

#[cfg(target_arch = "wasm32")]
pub(crate) mod wasm {
    use std::cell::RefCell;

    use crate::Plugin;

    thread_local! {
        /// Buffer handed out by `alloc`, filled by the host before `call`.
        static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
        /// Reply of `call`; stays alive while the host reads it.
        static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    }

    pub fn alloc(len: u32) -> u32 {
        INPUT.with_borrow_mut(|b| {
            *b = vec![0; len as usize];
            b.as_mut_ptr() as u32
        })
    }

    pub fn call<P: Plugin>() -> u64 {
        std::panic::set_hook(Box::new(|info| crate::host::log(crate::host::Level::Error, &info.to_string())));
        let input = INPUT.take();
        let reply = super::dispatch::<P>(&input);
        OUTPUT.with_borrow_mut(|b| {
            *b = reply;
            ((b.as_ptr() as u64) << 32) | b.len() as u64
        })
    }

    /// The host functions, wrapped so that everything outside this module is safe.
    ///
    /// SAFETY: each import takes a pointer and length into this module's own linear memory. The
    /// wrappers only pass live Rust slices, the host bounds-checks them, and it neither keeps the
    /// pointers nor runs guest code during the call.
    #[allow(unsafe_code)]
    pub mod imports {
        #[link(wasm_import_module = "monitorly")]
        unsafe extern "C" {
            fn http(ptr: *const u8, len: usize) -> u32;
            fn kv_get(ptr: *const u8, len: usize) -> u32;
            fn kv_set(ptr: *const u8, len: usize) -> u32;
            fn kv_delete(ptr: *const u8, len: usize) -> u32;
            fn secret(ptr: *const u8, len: usize) -> u32;
            fn read(ptr: *mut u8, len: usize) -> u32;
            fn log(level: u32, ptr: *const u8, len: usize);
            fn now() -> i64;
            fn random(ptr: *mut u8, len: usize);
        }

        /// Calls a JSON host function and fetches its reply.
        pub fn request(name: &str, args: &[u8]) -> Vec<u8> {
            let (p, l) = (args.as_ptr(), args.len());
            let len = unsafe {
                match name {
                    "http" => http(p, l),
                    "kv_get" => kv_get(p, l),
                    "kv_set" => kv_set(p, l),
                    "kv_delete" => kv_delete(p, l),
                    _ => secret(p, l),
                }
            };
            let mut reply = vec![0; len as usize];
            let n = unsafe { read(reply.as_mut_ptr(), reply.len()) };
            reply.truncate(n as usize);
            reply
        }

        pub fn write_log(level: u32, message: &str) {
            unsafe { log(level, message.as_ptr(), message.len()) }
        }

        pub fn now_ms() -> i64 {
            unsafe { now() }
        }

        pub fn fill_random(buf: &mut [u8]) {
            unsafe { random(buf.as_mut_ptr(), buf.len()) }
        }
    }
}
