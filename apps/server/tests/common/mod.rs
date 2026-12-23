//! Runs the real server in-process, on a random port and an empty database, and talks to it over
//! HTTP like any other client. `MONITORLY_TEST_DATABASE_URL` selects PostgreSQL, MySQL or MariaDB;
//! every test then gets a database of its own.
#![allow(dead_code)]

use std::{
    net::SocketAddr,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU16, Ordering},
    },
    time::{Duration, Instant},
};

use axum::{Router, body::Bytes, extract::State, http::HeaderMap, http::StatusCode, response::IntoResponse};
use monitorly_db::{Db, PoolConfig};
use monitorly_server::{config::Config, serve};
use reqwest::Method;
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

pub const SETUP_TOKEN: &str = "integration-setup-token";
pub const PASSWORD: &str = "correct horse battery staple";

pub struct Instance {
    pub url: String,
    pub address: SocketAddr,
    pub config: Config,
    stop: CancellationToken,
    task: tokio::task::JoinHandle<anyhow::Result<()>>,
}

pub fn config(dir: &Path, database_url: Option<String>) -> Config {
    Config {
        bind: "127.0.0.1:0".parse().unwrap(),
        data_dir: dir.to_owned(),
        database_url,
        database_connections: 8,
        master_key: None,
        setup_token: Some(SETUP_TOKEN.into()),
        public_url: None,
        metrics_token: None,
        trusted_proxies: vec![],
        tls: None,
        max_concurrent_checks: 100,
    }
}

/// An empty database on the server under test, or a file in `dir`.
pub async fn new_database(dir: &Path) -> String {
    let Ok(base) = std::env::var("MONITORLY_TEST_DATABASE_URL") else {
        return format!("sqlite://{}/test.db", dir.display().to_string().replace('\\', "/"));
    };
    monitorly_security::install_crypto_provider();
    let name = format!("t_{}", hex::encode(monitorly_security::random_bytes::<8>()));
    let db = Db::connect(&base, PoolConfig { max_connections: 1, ..Default::default() }).await.unwrap();
    db.exec(&format!("CREATE DATABASE {name}"), vec![]).await.unwrap();
    db.close().await;
    let mut url = url::Url::parse(&base).unwrap();
    url.set_path(&name);
    url.to_string()
}

impl Instance {
    pub async fn start(config: Config) -> Self {
        if let Ok(filter) = std::env::var("MONITORLY_LOG") {
            let _ = tracing_subscriber::fmt().with_env_filter(filter).with_test_writer().try_init();
        }
        let stop = CancellationToken::new();
        let (tx, rx) = oneshot::channel();
        let bound = Arc::new(Mutex::new(Some(tx)));
        let report = bound.clone();
        let mut c = config.clone();
        if c.bind.port() == 0 {
            // Finished installations do not call `ready`, so the port is chosen here.
            let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            c.bind = probe.local_addr().unwrap();
        }
        let address = c.bind;
        let task = tokio::spawn(serve(c.clone(), stop.clone(), move |a| {
            if let Some(tx) = report.lock().unwrap().take() {
                let _ = tx.send(a);
            }
        }));
        drop(rx);
        let me = Self { url: format!("http://{address}"), address, config: c, stop, task };
        let http = client();
        eventually("the server answers", 60, || async {
            assert!(!me.task.is_finished(), "the server ended at startup; run with MONITORLY_LOG=info");
            http.get(format!("{}/api/v1/setup", me.url)).send().await.is_ok_and(|r| r.status() == 200)
        })
        .await;
        me
    }

    /// Stops like a container does and waits until everything is stored.
    pub async fn stop(self) -> Config {
        self.stop.cancel();
        tokio::time::timeout(Duration::from_secs(40), self.task)
            .await
            .expect("the server stops in time")
            .unwrap()
            .unwrap();
        self.config
    }

    /// Ends without any chance to clean up, like a power cut.
    pub fn kill(self) -> Config {
        self.task.abort();
        self.config
    }
}

pub fn client() -> reqwest::Client {
    monitorly_security::install_crypto_provider();
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(40))
        .build()
        .unwrap()
}

/// Repeats a condition until it holds.
pub async fn eventually<F, Fut>(what: &str, secs: u64, mut f: F)
where
    F: FnMut() -> Fut,
    Fut: Future<Output = bool>,
{
    let start = Instant::now();
    while !f().await {
        assert!(start.elapsed() < Duration::from_secs(secs), "gave up waiting: {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    pub headers: reqwest::header::HeaderMap,
    pub text: String,
}

impl Reply {
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.text).unwrap_or(Value::Null)
    }

    #[track_caller]
    pub fn ok(&self) -> Value {
        assert!((200..300).contains(&self.status), "unexpected {}: {}", self.status, self.text);
        self.json()
    }

    #[track_caller]
    pub fn fails(&self, status: u16, code: &str) -> Value {
        assert_eq!(self.status, status, "{}", self.text);
        let v = self.json();
        assert_eq!(v["error"]["code"], code, "{}", self.text);
        v
    }
}

/// A caller with a session cookie, an API token or nothing.
#[derive(Clone)]
pub struct User {
    pub http: reqwest::Client,
    pub base: String,
    pub cookie: Option<String>,
    pub token: Option<String>,
    pub org: String,
}

impl User {
    pub fn anonymous(base: &str) -> Self {
        Self { http: client(), base: base.to_owned(), cookie: None, token: None, org: String::new() }
    }

    pub fn with_token(&self, token: &str) -> Self {
        Self { cookie: None, token: Some(token.to_owned()), ..self.clone() }
    }

    pub async fn login(base: &str, email: &str, password: &str) -> Self {
        let mut me = Self::anonymous(base);
        let r = me.post("/auth/login", json!({ "email": email, "password": password })).await;
        r.ok();
        me.cookie = Some(session_cookie(&r));
        let orgs = me.get("/me").await.ok();
        me.org = orgs["organisations"][0]["id"].as_str().unwrap_or_default().to_owned();
        me
    }

    pub fn request(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        let url = match path.strip_prefix("ORG") {
            Some(rest) => format!("{}/api/v1/orgs/{}{rest}", self.base, self.org),
            None if path.starts_with("~") => format!("{}{}", self.base, &path[1..]),
            None => format!("{}/api/v1{path}", self.base),
        };
        let mut r = self.http.request(method, url);
        if let Some(c) = &self.cookie {
            r = r.header("cookie", format!("monitorly_session={c}")).header("x-monitorly-csrf", "1");
        }
        if let Some(t) = &self.token {
            r = r.bearer_auth(t);
        }
        r
    }

    pub async fn send(&self, r: reqwest::RequestBuilder) -> Reply {
        let r = r.send().await.unwrap();
        Reply { status: r.status().as_u16(), headers: r.headers().clone(), text: r.text().await.unwrap() }
    }

    pub async fn get(&self, path: &str) -> Reply {
        self.send(self.request(Method::GET, path)).await
    }
    pub async fn post(&self, path: &str, body: Value) -> Reply {
        self.send(self.request(Method::POST, path).json(&body)).await
    }
    pub async fn patch(&self, path: &str, body: Value) -> Reply {
        self.send(self.request(Method::PATCH, path).json(&body)).await
    }
    pub async fn put(&self, path: &str, body: Value) -> Reply {
        self.send(self.request(Method::PUT, path).json(&body)).await
    }
    pub async fn delete(&self, path: &str) -> Reply {
        self.send(self.request(Method::DELETE, path)).await
    }

    /// Creates a monitor that is only checked on demand (the interval is a week).
    pub async fn monitor(&self, name: &str, spec: Value, settings: Value) -> Value {
        let mut s =
            json!({ "interval_secs": 604_800, "retries": 0, "allow_private": true, "timeout_ms": 2000 });
        s.as_object_mut().unwrap().extend(settings.as_object().cloned().unwrap_or_default());
        self.post("ORG/monitors", json!({ "name": name, "spec": spec, "settings": s })).await.ok()
    }

    pub async fn http_monitor(&self, name: &str, url: &str, settings: Value) -> String {
        let m = self.monitor(name, json!({ "type": "http", "url": url }), settings).await;
        m["monitor"]["id"].as_str().unwrap().to_owned()
    }

    pub async fn status(&self, id: &str) -> String {
        self.get(&format!("ORG/monitors/{id}")).await.ok()["status"].as_str().unwrap().to_owned()
    }

    /// Checks now and waits for the expected status.
    pub async fn check_until(&self, id: &str, status: &str) {
        let before = monitorly_core::now_ms();
        for _ in 0..8 {
            // Ignored while another check of the same monitor is running, hence the repetition.
            self.post(&format!("ORG/monitors/{id}/check"), json!({})).await.ok();
            for _ in 0..40 {
                let m = self.get(&format!("ORG/monitors/{id}")).await.ok();
                if m["last_check_at"].as_i64().is_some_and(|t| t >= before) && m["status"] == status {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
        panic!("{id} did not become {status}: {}", self.get(&format!("ORG/monitors/{id}")).await.text);
    }
}

pub fn session_cookie(r: &Reply) -> String {
    let c = r.headers["set-cookie"].to_str().unwrap();
    assert!(c.contains("HttpOnly") && c.contains("SameSite="), "{c}");
    c.split(';').next().unwrap().split_once('=').unwrap().1.to_owned()
}

pub fn setup_body() -> Value {
    json!({
        "token": SETUP_TOKEN,
        "admin": { "email": "owner@example.com", "name": "Olive Owner", "password": PASSWORD },
        "organisation": "Example Ltd",
        "public_url": "https://monitor.example.com",
        "registration": "invite",
        "allow_private_targets": true,
    })
}

pub struct World {
    pub server: Instance,
    pub owner: User,
    pub dir: tempfile::TempDir,
}

/// A finished installation with its owner signed in.
pub async fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let url = new_database(dir.path()).await;
    let server = Instance::start(config(dir.path(), Some(url))).await;
    User::anonymous(&server.url).post("/setup", setup_body()).await.ok();
    wait_ready(&server.url).await;
    let owner = User::login(&server.url, "owner@example.com", PASSWORD).await;
    World { server, owner, dir }
}

pub async fn wait_ready(url: &str) {
    let http = client();
    eventually("the server is ready", 60, || async {
        http.get(format!("{url}/readyz")).send().await.is_ok_and(|r| r.status() == 200)
    })
    .await;
}

/// Invites someone and signs them in.
pub async fn member(owner: &User, email: &str, role: &str) -> User {
    let invite = owner.post("ORG/invitations", json!({ "email": email, "role": role })).await.ok();
    let url = invite["url"].as_str().unwrap();
    let token = url.rsplit(['=', '/']).next().unwrap();
    let guest = User::anonymous(&owner.base);
    guest
        .post(
            "/auth/register",
            json!({ "email": email, "name": "Mia Member", "password": PASSWORD, "invite": token }),
        )
        .await
        .ok();
    User::login(&owner.base, email, PASSWORD).await
}

/// A website whose answer the test controls, and which remembers what it received.
#[derive(Clone)]
pub struct Site {
    pub url: String,
    pub status: Arc<AtomicU16>,
    pub requests: Arc<Mutex<Vec<(HeaderMap, String)>>>,
}

impl Site {
    pub async fn start() -> Self {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let me = Self {
            url: format!("http://{}", l.local_addr().unwrap()),
            status: Arc::new(AtomicU16::new(200)),
            requests: Arc::default(),
        };
        let app = Router::new().fallback(answer).with_state(me.clone());
        tokio::spawn(async move { axum::serve(l, app).await });
        me
    }

    pub fn set(&self, status: u16) {
        self.status.store(status, Ordering::SeqCst);
    }

    pub fn received(&self) -> Vec<Value> {
        let r = self.requests.lock().unwrap();
        r.iter().map(|(_, b)| serde_json::from_str(b).unwrap_or(Value::Null)).collect()
    }

    pub fn count(&self) -> usize {
        self.requests.lock().unwrap().len()
    }
}

async fn answer(State(s): State<Site>, headers: HeaderMap, body: Bytes) -> impl IntoResponse {
    s.requests.lock().unwrap().push((headers, String::from_utf8_lossy(&body).into_owned()));
    (StatusCode::from_u16(s.status.load(Ordering::SeqCst)).unwrap(), "{\"ok\":true}")
}
