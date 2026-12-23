//! An in-memory [`HostServices`] shared by the integration tests.
#![allow(dead_code)]

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use monitorly_plugins::{HostServices, HttpRequest, HttpResponse, LogLevel};

type Reply = Box<dyn Fn(&HttpRequest) -> Result<HttpResponse, String> + Send + Sync>;

#[derive(Default)]
pub struct FakeHost {
    pub replies: Vec<(String, Reply)>,
    pub secrets: BTreeMap<String, String>,
    pub kv: Mutex<BTreeMap<String, String>>,
    pub requests: Mutex<Vec<(HttpRequest, bool)>>,
    pub logs: Mutex<Vec<(LogLevel, String)>>,
    /// How long every HTTP request takes.
    pub delay: Duration,
}

impl FakeHost {
    pub fn on(mut self, prefix: &str, status: u16, body: serde_json::Value) -> Self {
        let body = body.to_string();
        self.replies.push((
            prefix.into(),
            Box::new(move |_| {
                Ok(HttpResponse { status, body: body.clone(), latency_ms: 20.0, ..Default::default() })
            }),
        ));
        self
    }

    pub fn log_text(&self) -> String {
        self.logs.lock().unwrap().iter().map(|(_, m)| format!("{m}\n")).collect()
    }

    pub fn arc(self) -> Arc<Self> {
        Arc::new(self)
    }
}

#[async_trait]
impl HostServices for FakeHost {
    async fn http(&self, _: &str, r: HttpRequest, allow_private: bool) -> Result<HttpResponse, String> {
        self.requests.lock().unwrap().push((r.clone(), allow_private));
        tokio::time::sleep(self.delay).await;
        self.replies
            .iter()
            .filter(|(p, _)| r.url.starts_with(p.as_str()))
            .max_by_key(|(p, _)| p.len())
            .map_or_else(|| Err("connection refused".into()), |(_, f)| f(&r))
    }

    async fn kv_get(&self, id: &str, key: &str) -> Result<Option<String>, String> {
        Ok(self.kv.lock().unwrap().get(&format!("{id}/{key}")).cloned())
    }

    async fn kv_set(&self, id: &str, key: &str, value: String) -> Result<(), String> {
        self.kv.lock().unwrap().insert(format!("{id}/{key}"), value);
        Ok(())
    }

    async fn kv_delete(&self, id: &str, key: &str) -> Result<(), String> {
        self.kv.lock().unwrap().remove(&format!("{id}/{key}"));
        Ok(())
    }

    async fn secret(&self, _: &str, name: &str) -> Option<String> {
        self.secrets.get(name).cloned()
    }

    fn log(&self, _: &str, level: LogLevel, message: &str) {
        self.logs.lock().unwrap().push((level, message.to_owned()));
    }
}
