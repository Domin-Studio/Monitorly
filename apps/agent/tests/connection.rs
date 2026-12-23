//! The agent against a scripted server.

use std::{
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use futures_util::{SinkExt, StreamExt};
use monitorly_agent::{
    client::{Agent, Executor, Timing},
    config::Config,
    state::State,
};
use monitorly_core::{
    agent::{AgentMessage, HostMetrics},
    check::{CheckOutcome, CheckSpec, CheckStatus, FailureKind},
};
use serde_json::{Value, json};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::watch,
    task::JoinHandle,
    time::{sleep, timeout},
};
use tokio_tungstenite::{
    WebSocketStream, accept_hdr_async,
    tungstenite::{
        Message,
        handshake::server::{ErrorResponse, Request, Response},
        http::StatusCode,
    },
};

const TOKEN: &str = "mag_test_token_0123456789";
const PATIENCE: Duration = Duration::from_secs(10);

/// The host name of a TCP spec selects the behaviour.
#[derive(Default)]
struct Fake {
    runs: Arc<AtomicUsize>,
}

impl Executor for Fake {
    async fn run(&self, spec: &CheckSpec, limit: Duration) -> CheckOutcome {
        self.runs.fetch_add(1, Ordering::SeqCst);
        match spec {
            CheckSpec::Tcp(t) if t.host == "slow" => sleep(Duration::from_millis(300)).await,
            CheckSpec::Tcp(t) if t.host == "stuck" => std::future::pending().await,
            CheckSpec::Tcp(t) if t.host == "crash" => panic!("deliberate"),
            CheckSpec::Database(d) => {
                return CheckOutcome::down(FailureKind::Connect, format!("no: {}", d.url));
            }
            _ => {}
        }
        CheckOutcome::up(1.0, format!("limit {} ms", limit.as_millis()))
    }
    fn host_metrics(&self) -> HostMetrics {
        HostMetrics { cpu_pct: 12.5, ..HostMetrics::default() }
    }
}

fn fast() -> Timing {
    let ms = Duration::from_millis;
    Timing {
        handshake: ms(5_000),
        ping: ms(100),
        dead: ms(5_000),
        metrics: Duration::from_secs(3_600),
        backoff: ms(20),
        max_backoff: ms(80),
        rejected: Duration::from_secs(3_600),
        stable: ms(500),
        drain: ms(5_000),
        grace: ms(100),
    }
}

struct Server {
    listener: TcpListener,
}

struct Running {
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
    dir: tempfile::TempDir,
    runs: Arc<AtomicUsize>,
}

impl Running {
    async fn stop(self) -> State {
        self.stop.send(true).unwrap();
        timeout(PATIENCE, self.task).await.expect("the agent stops").unwrap();
        State::read(self.dir.path()).unwrap()
    }

    async fn state(&self, ok: impl Fn(&State) -> bool) -> State {
        timeout(PATIENCE, async {
            loop {
                match State::read(self.dir.path()) {
                    Ok(s) if ok(&s) => return s,
                    _ => sleep(Duration::from_millis(10)).await,
                }
            }
        })
        .await
        .expect("the expected state")
    }
}

type Ws = WebSocketStream<TcpStream>;

impl Server {
    async fn new() -> Self {
        Self { listener: TcpListener::bind("127.0.0.1:0").await.unwrap() }
    }

    fn addr(&self) -> SocketAddr {
        self.listener.local_addr().unwrap()
    }

    fn agent(&self, extra: &str, timing: Timing) -> Running {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agent.toml");
        std::fs::write(
            &path,
            format!(
                "server = \"http://{}\"\ntoken = \"{TOKEN}\"\nstate_dir = '{}'\n{extra}",
                self.addr(),
                dir.path().display()
            ),
        )
        .unwrap();
        let cfg = Config::load(&path, Default::default()).unwrap();
        let fake = Fake::default();
        let runs = fake.runs.clone();
        let agent = Agent::new(&cfg, fake, timing).unwrap();
        let (stop, rx) = watch::channel(false);
        Running { stop, task: tokio::spawn(agent.run(rx)), dir, runs }
    }

    /// Accepts one connection, checks the credentials and reads `hello`.
    async fn accept(&self) -> (Ws, Value) {
        let (tcp, _) = timeout(PATIENCE, self.listener.accept()).await.expect("a connection").unwrap();
        #[allow(clippy::result_large_err)]
        let check = |req: &Request, res: Response| -> Result<Response, ErrorResponse> {
            assert_eq!(req.uri().path(), "/api/v1/agent/connect");
            assert_eq!(req.headers()["authorization"], format!("Bearer {TOKEN}"));
            Ok(res)
        };
        let mut ws = accept_hdr_async(tcp, check).await.unwrap();
        let hello = recv(&mut ws).await;
        (ws, hello)
    }

    async fn welcome(&self) -> Ws {
        let (mut ws, hello) = self.accept().await;
        assert_eq!(hello["type"], "hello");
        send(&mut ws, json!({"type":"welcome","agent_id":"agt_1","name":"rack-1","server_version":"0.1.0"}))
            .await;
        ws
    }

    async fn reject(&self, status: StatusCode) {
        let (tcp, _) = timeout(PATIENCE, self.listener.accept()).await.expect("a connection").unwrap();
        #[allow(clippy::result_large_err)]
        let refuse = |_: &Request, _: Response| -> Result<Response, ErrorResponse> {
            let mut r = ErrorResponse::new(None);
            *r.status_mut() = status;
            Err(r)
        };
        assert!(accept_hdr_async(tcp, refuse).await.is_err());
    }

    async fn no_connection_for(&self, d: Duration) {
        assert!(timeout(d, self.listener.accept()).await.is_err(), "unexpected connection");
    }
}

async fn send(ws: &mut Ws, v: Value) {
    ws.send(Message::text(v.to_string())).await.unwrap();
}

/// The next JSON message. Reading also answers the agent's WebSocket pings.
async fn recv(ws: &mut Ws) -> Value {
    timeout(PATIENCE, async {
        loop {
            match ws.next().await.expect("an open connection").unwrap() {
                Message::Text(t) => return serde_json::from_str(&t).unwrap(),
                _ => continue,
            }
        }
    })
    .await
    .expect("a message")
}

fn run(id: &str, spec: Value) -> Value {
    json!({"type":"run","task_id":id,"monitor_id":"mon_1","timeout_ms":5000,"spec":spec})
}

fn tcp(host: &str) -> Value {
    json!({"type":"tcp","host":host,"port":1})
}

fn outcome(v: &Value) -> CheckOutcome {
    assert_eq!(v["type"], "result", "{v}");
    serde_json::from_value(v["outcome"].clone()).unwrap()
}

#[tokio::test]
async fn introduces_itself_and_runs_checks() {
    let s = Server::new().await;
    let script = if cfg!(windows) { "C:/secret-path.exe" } else { "/secret-path" };
    let a = s.agent(&format!("[scripts.backup]\ncommand = [\"{script}\"]"), fast());
    let (mut ws, hello) = s.accept().await;
    assert_eq!((&hello["protocol"], &hello["scripts"]), (&json!(1), &json!(["backup"])));
    assert!(hello["allowed_kinds"].as_array().unwrap().contains(&json!("script")));
    assert!(!hello.to_string().contains("secret-path"));
    send(&mut ws, json!({"type":"welcome","agent_id":"agt_1","name":"rack-1","server_version":"0.1.0"}))
        .await;
    send(&mut ws, run("t1", tcp("ok"))).await;
    let r = recv(&mut ws).await;
    assert_eq!((&r["task_id"], &r["monitor_id"]), (&json!("t1"), &json!("mon_1")));
    assert!(r["started_at"].as_i64().unwrap() > 0);
    assert_eq!(outcome(&r).message, "limit 5000 ms");
    let st = a.state(|s| s.connected).await;
    assert_eq!(st.agent_name.as_deref(), Some("rack-1"));
    let st = a.stop().await;
    assert!(st.stopped && !st.connected && st.completed == 1);
    assert!(matches!(ws.next().await, Some(Ok(Message::Close(_)))));
}

#[tokio::test]
async fn local_policy_wins_over_the_server() {
    let s = Server::new().await;
    let a = s.agent("[policy]\nallowed_kinds = [\"tcp\"]\nmax_timeout_secs = 2", fast());
    let mut ws = s.welcome().await;
    for (id, spec) in [
        ("t1", json!({"type":"http","url":"https://example.com"})),
        ("t2", json!({"type":"script","name":"rm"})),
        ("t3", json!({"type":"docker","container":"x"})),
    ] {
        send(&mut ws, run(id, spec)).await;
        let r = recv(&mut ws).await;
        assert_eq!(r["task_id"], id);
        assert_eq!(outcome(&r).failure, Some(FailureKind::Blocked));
    }
    assert_eq!(a.runs.load(Ordering::SeqCst), 0);
    send(&mut ws, run("t4", tcp("ok"))).await;
    assert_eq!(outcome(&recv(&mut ws).await).message, "limit 2000 ms");
    assert_eq!(a.stop().await.refused, 3);
}

#[tokio::test]
async fn failures_inside_a_check_are_contained() {
    let s = Server::new().await;
    let a = s.agent("[policy]\nmax_timeout_secs = 1", fast());
    let mut ws = s.welcome().await;
    send(&mut ws, run("t1", tcp("crash"))).await;
    assert_eq!(outcome(&recv(&mut ws).await).failure, Some(FailureKind::Internal));
    send(&mut ws, run("t2", tcp("stuck"))).await;
    assert_eq!(outcome(&recv(&mut ws).await).failure, Some(FailureKind::Timeout));
    let db = json!({"type":"database","engine":"postgres","url":"postgres://u:hunter22@db/x"});
    send(&mut ws, run("t3", db)).await;
    assert!(!recv(&mut ws).await.to_string().contains("hunter22"));
    a.stop().await;
}

#[tokio::test]
async fn saturation_and_repeated_tasks() {
    let s = Server::new().await;
    let a = s.agent("[policy]\nmax_concurrent = 1", fast());
    let mut ws = s.welcome().await;
    for id in ["t1", "t1", "t2"] {
        send(&mut ws, run(id, tcp("slow"))).await;
    }
    let first = recv(&mut ws).await;
    assert_eq!((&first["task_id"], outcome(&first).failure), (&json!("t2"), Some(FailureKind::Internal)));
    let second = recv(&mut ws).await;
    assert_eq!((&second["task_id"], outcome(&second).status), (&json!("t1"), CheckStatus::Up));
    assert_eq!(a.runs.load(Ordering::SeqCst), 1);
    a.stop().await;
}

#[tokio::test]
async fn answers_pings() {
    let s = Server::new().await;
    let a = s.agent("", fast());
    let mut ws = s.welcome().await;
    send(&mut ws, json!({"type":"ping","nonce":77})).await;
    assert_eq!(recv(&mut ws).await, json!({"type":"pong","nonce":77}));
    ws.send(Message::Ping(vec![1, 2].into())).await.unwrap();
    loop {
        match timeout(PATIENCE, ws.next()).await.unwrap().unwrap().unwrap() {
            Message::Pong(p) => break assert_eq!(p.as_ref(), [1, 2]),
            _ => continue,
        }
    }
    a.stop().await;
}

#[tokio::test]
async fn results_survive_a_lost_connection() {
    let s = Server::new().await;
    let a = s.agent("", fast());
    let mut ws = s.welcome().await;
    send(&mut ws, run("t1", tcp("slow"))).await;
    // The check is still running when the connection breaks without a close frame.
    while a.runs.load(Ordering::SeqCst) == 0 {
        sleep(Duration::from_millis(5)).await;
    }
    drop(ws);
    a.state(|s| !s.connected && s.last_error.is_some()).await;
    while waiting(&a) == 0 {
        s.reject(StatusCode::SERVICE_UNAVAILABLE).await;
    }
    let mut ws = s.welcome().await;
    assert_eq!(recv(&mut ws).await["task_id"], "t1");
    a.stop().await;
}

fn waiting(a: &Running) -> usize {
    State::read(a.dir.path()).map_or(0, |s| s.waiting)
}

#[tokio::test]
async fn unconfirmed_results_are_sent_again_and_confirmed_ones_are_not() {
    let s = Server::new().await;
    // Pings only every 300 ms, so the first result is certainly unconfirmed when the server vanishes.
    let t = Timing { ping: Duration::from_millis(300), ..fast() };
    let a = s.agent("", t);
    let mut ws = s.welcome().await;
    send(&mut ws, run("t1", tcp("ok"))).await;
    assert_eq!(recv(&mut ws).await["task_id"], "t1");
    drop(ws);
    let mut ws = s.welcome().await;
    assert_eq!(recv(&mut ws).await["task_id"], "t1");
    // Two answered pings later it is confirmed.
    for _ in 0..2 {
        while !matches!(timeout(PATIENCE, ws.next()).await.unwrap(), Some(Ok(Message::Ping(_)))) {}
    }
    drop(ws);
    let mut ws = s.welcome().await;
    send(&mut ws, run("t2", tcp("ok"))).await;
    assert_eq!(recv(&mut ws).await["task_id"], "t2");
    a.stop().await;
}

#[tokio::test]
async fn a_silent_server_is_detected() {
    let s = Server::new().await;
    let a = s.agent("", Timing { dead: Duration::from_millis(400), ..fast() });
    let ws = s.welcome().await;
    // The socket stays open but nobody reads it, as after a power failure at the other end.
    let st = a.state(|s| s.last_error.is_some()).await;
    assert!(st.last_error.unwrap().contains("stopped responding"));
    drop(ws);
    let _again = s.welcome().await;
    a.stop().await;
}

#[tokio::test]
async fn a_server_that_never_welcomes_is_left() {
    let s = Server::new().await;
    let t = Timing { handshake: Duration::from_millis(200), ..fast() };
    let a = s.agent("", t);
    let (mut ws, _) = s.accept().await;
    send(&mut ws, run("t1", tcp("ok"))).await;
    let st = a.state(|s| s.last_error.is_some()).await;
    assert!(st.last_error.unwrap().contains("handshake"));
    assert_eq!(a.runs.load(Ordering::SeqCst), 0);
    a.stop().await;
}

#[tokio::test]
async fn revoked_tokens_stop_the_retries() {
    for by_goodbye in [false, true] {
        let s = Server::new().await;
        let a = s.agent("", fast());
        if by_goodbye {
            let mut ws = s.welcome().await;
            send(&mut ws, json!({"type":"goodbye","reason":"token revoked","retry":false})).await;
            a.state(|s| s.last_error.is_some()).await;
        } else {
            s.reject(StatusCode::UNAUTHORIZED).await;
        }
        let st = a.state(|s| s.last_error.is_some()).await;
        assert!(st.last_error.unwrap().contains("revoked"));
        s.no_connection_for(Duration::from_millis(400)).await;
        // Shutdown must not wait for the long delay.
        assert!(a.stop().await.stopped);
    }
}

#[tokio::test]
async fn goodbye_with_retry_reconnects() {
    let s = Server::new().await;
    let a = s.agent("", fast());
    let mut ws = s.welcome().await;
    send(&mut ws, json!({"type":"goodbye","reason":"restarting","retry":true})).await;
    s.reject(StatusCode::BAD_GATEWAY).await;
    let _ws = s.welcome().await;
    a.stop().await;
}

#[tokio::test]
async fn malformed_messages_are_survived() {
    let s = Server::new().await;
    let a = s.agent("", fast());
    let mut ws = s.welcome().await;
    for bad in ["", "nonsense", "[]", "{\"type\":\"exec\",\"command\":\"id\"}", "{\"type\":\"run\"}"] {
        ws.send(Message::text(bad)).await.unwrap();
    }
    ws.send(Message::Binary(vec![0; 16].into())).await.unwrap();
    send(&mut ws, run(&"x".repeat(500), tcp("ok"))).await;
    send(&mut ws, run("t1", json!({"type":"quantum","host":"x"}))).await;
    let r = recv(&mut ws).await;
    assert_eq!(r["task_id"], "t1");
    assert!(outcome(&r).message.contains("update the agent"));
    send(&mut ws, run("t2", tcp("ok"))).await;
    assert_eq!(outcome(&recv(&mut ws).await).status, CheckStatus::Up);
    assert_eq!(a.runs.load(Ordering::SeqCst), 1);
    a.stop().await;
}

#[tokio::test]
async fn oversized_messages_end_the_connection_but_not_the_agent() {
    let s = Server::new().await;
    let a = s.agent("", fast());
    let mut ws = s.welcome().await;
    let _ = ws.send(Message::text("x".repeat(7 * 1024 * 1024))).await;
    let mut ws = s.welcome().await;
    send(&mut ws, run("t1", tcp("ok"))).await;
    assert_eq!(recv(&mut ws).await["task_id"], "t1");
    a.stop().await;
}

#[tokio::test]
async fn metrics_follow_the_policy() {
    let t = || Timing { metrics: Duration::from_millis(50), ..fast() };
    let s = Server::new().await;
    let a = s.agent("", t());
    let mut ws = s.welcome().await;
    let m: AgentMessage = serde_json::from_value(recv(&mut ws).await).unwrap();
    assert!(matches!(m, AgentMessage::Metrics(m) if m.cpu_pct == 12.5));
    a.stop().await;

    let a = s.agent("[policy]\nsystem = false", t());
    let (mut ws, hello) = s.accept().await;
    assert!(!hello["allowed_kinds"].as_array().unwrap().contains(&json!("system")));
    send(&mut ws, json!({"type":"welcome","agent_id":"a","name":"n","server_version":"1"})).await;
    sleep(Duration::from_millis(200)).await;
    send(&mut ws, json!({"type":"ping","nonce":1})).await;
    assert_eq!(recv(&mut ws).await["type"], "pong");
    a.stop().await;
}

#[tokio::test]
async fn shutdown_delivers_running_checks() {
    let s = Server::new().await;
    let a = s.agent("", fast());
    let mut ws = s.welcome().await;
    send(&mut ws, run("t1", tcp("slow"))).await;
    while a.runs.load(Ordering::SeqCst) == 0 {
        sleep(Duration::from_millis(5)).await;
    }
    a.stop.send(true).unwrap();
    assert_eq!(recv(&mut ws).await["task_id"], "t1");
    timeout(PATIENCE, a.task).await.unwrap().unwrap();
}
