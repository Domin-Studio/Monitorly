//! A stand-in for Monitorly in native unit tests.
//!
//! [`MockHost::install`] answers the functions in [`crate::host`] on the current thread until the
//! returned guard is dropped. Permissions are not simulated; run the packaged plugin for that.

use std::{cell::RefCell, collections::BTreeMap};

use serde_json::{Value, json};

use crate::{
    host::Level,
    types::{HttpRequest, HttpResponse},
};

#[derive(Debug, Default)]
pub struct MockHost {
    routes: Vec<(String, String, Result<HttpResponse, String>)>,
    secrets: BTreeMap<String, String>,
    kv: BTreeMap<String, String>,
    now: i64,
    requests: Vec<HttpRequest>,
    logs: Vec<(Level, String)>,
}

thread_local! {
    static HOST: RefCell<Option<MockHost>> = const { RefCell::new(None) };
}

impl MockHost {
    pub fn new() -> Self {
        Self { now: 1_767_225_600_000, ..Self::default() }
    }

    /// Answers requests with this method whose URL starts with `url`. The longest match wins.
    pub fn respond(self, method: &str, url: &str, status: u16, body: impl Into<String>) -> Self {
        let r = HttpResponse { status, body: body.into(), latency_ms: 12.0, ..Default::default() };
        self.route(method, url, Ok(r))
    }

    pub fn respond_json(self, method: &str, url: &str, status: u16, body: Value) -> Self {
        self.respond(method, url, status, body.to_string())
    }

    /// Makes matching requests fail without a response.
    pub fn fail(self, method: &str, url: &str, error: &str) -> Self {
        self.route(method, url, Err(error.into()))
    }

    fn route(mut self, method: &str, url: &str, result: Result<HttpResponse, String>) -> Self {
        self.routes.push((method.into(), url.into(), result));
        self
    }

    pub fn secret(mut self, name: &str, value: &str) -> Self {
        self.secrets.insert(name.into(), value.into());
        self
    }

    pub fn stored(mut self, key: &str, value: &str) -> Self {
        self.kv.insert(key.into(), value.into());
        self
    }

    /// Value of `now_ms`; 2026-01-01T00:00:00Z unless set.
    pub fn now(mut self, ms: i64) -> Self {
        self.now = ms;
        self
    }

    #[must_use = "the mock is removed when the guard is dropped"]
    pub fn install(self) -> Installed {
        HOST.set(Some(self));
        Installed(())
    }
}

/// Keeps a [`MockHost`] active and shows what the plugin did with it.
#[derive(Debug)]
pub struct Installed(());

impl Installed {
    pub fn requests(&self) -> Vec<HttpRequest> {
        with(|h| h.requests.clone())
    }

    pub fn logs(&self) -> Vec<(Level, String)> {
        with(|h| h.logs.clone())
    }

    pub fn stored(&self, key: &str) -> Option<String> {
        with(|h| h.kv.get(key).cloned())
    }

    pub fn set_now(&self, ms: i64) {
        with(|h| h.now = ms);
    }
}

impl Drop for Installed {
    fn drop(&mut self) {
        HOST.set(None);
    }
}

fn with<T>(f: impl FnOnce(&mut MockHost) -> T) -> T {
    HOST.with_borrow_mut(|h| {
        f(h.as_mut().expect("install a testing::MockHost before calling host functions"))
    })
}

pub(crate) fn answer(name: &str, args: &Value) -> Result<Value, String> {
    with(|h| {
        let arg = |k: &str| args[k].as_str().unwrap_or_default().to_owned();
        match name {
            "http" => {
                let req: HttpRequest = serde_json::from_value(args.clone()).map_err(|e| e.to_string())?;
                h.requests.push(req.clone());
                h.routes
                    .iter()
                    .filter(|(m, u, _)| *m == req.method && req.url.starts_with(u.as_str()))
                    .max_by_key(|(_, u, _)| u.len())
                    .map_or_else(
                        || Err(format!("no mock response for {} {}", req.method, req.url)),
                        |(_, _, r)| r.clone(),
                    )
                    .map(|r| json!(r))
            }
            "kv_get" => Ok(json!(h.kv.get(&arg("key")))),
            "kv_set" => {
                h.kv.insert(arg("key"), arg("value"));
                Ok(Value::Null)
            }
            "kv_delete" => {
                h.kv.remove(&arg("key"));
                Ok(Value::Null)
            }
            _ => Ok(json!(h.secrets.get(&arg("name")))),
        }
    })
}

pub(crate) fn record_log(level: Level, message: &str) {
    HOST.with_borrow_mut(|h| {
        if let Some(h) = h {
            h.logs.push((level, message.to_owned()));
        }
    });
}

pub(crate) fn now() -> i64 {
    with(|h| h.now)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{Context, Error, NotifyRequest, Plugin, Result, abi::dispatch, host};

    struct Sample;

    impl Plugin for Sample {
        fn notify(ctx: &Context, req: NotifyRequest) -> Result<()> {
            #[derive(serde::Deserialize)]
            struct Settings {
                base: String,
            }
            let s: Settings = ctx.settings()?;
            let token = host::secret("TOKEN").map_err(Error::new)?.unwrap_or_default();
            let r =
                host::http(HttpRequest::post(format!("{}/send", s.base)).bearer(&token).json(&req.message))
                    .map_err(Error::retryable)?;
            if r.is_success() { Ok(()) } else { Err(r.error("Sample")) }
        }
    }

    fn call(method: &str, input: Value) -> Value {
        let c = json!({"method": method, "input": input, "settings": {"base": "https://s.example"}});
        serde_json::from_slice(&dispatch::<Sample>(c.to_string().as_bytes())).unwrap()
    }

    #[test]
    fn dispatch_through_the_abi_encoding() {
        let mock = MockHost::new()
            .secret("TOKEN", "t0k")
            .respond("POST", "https://s.example/send", 200, "")
            .install();
        let input = json!({"message": {"title": "Down"}});
        assert_eq!(call("notifier.send", input), json!({"ok": null}));
        assert_eq!(mock.requests()[0].headers["authorization"], "Bearer t0k");
        assert_eq!(call("monitor.check", json!({}))["error"]["unsupported"], true);
        assert_eq!(call("nonsense", json!({}))["error"]["unsupported"], true);
        let e = call("notifier.send", json!({}));
        assert!(e["error"]["message"].as_str().unwrap().contains("missing field `message`"), "{e}");
    }

    #[test]
    fn failures_carry_the_retry_hint() {
        let input = || json!({"message": {"title": "Down"}});
        for (status, retry) in [(503, true), (429, true), (403, false)] {
            let _m = MockHost::new().respond("POST", "https://s.example/", status, "").install();
            assert_eq!(call("notifier.send", input())["error"]["retryable"], retry, "{status}");
        }
        let _m = MockHost::new().fail("POST", "https://s.example/", "connection refused").install();
        assert_eq!(call("notifier.send", input())["error"]["message"], "connection refused");
    }

    #[test]
    fn storage_and_clock() {
        let mock = MockHost::new().now(5).stored("a", "1").install();
        assert_eq!(host::kv_get_json::<u32>("a").unwrap(), Some(1));
        host::kv_set_json("b", &vec![1, 2]).unwrap();
        host::kv_delete("a").unwrap();
        assert_eq!((host::kv_get("a").unwrap(), mock.stored("b").as_deref()), (None, Some("[1,2]")));
        assert_eq!(host::now_ms(), 5);
        host::warn("careful");
        assert_eq!(mock.logs(), [(Level::Warn, "careful".into())]);
    }
}
