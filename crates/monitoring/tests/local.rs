mod common;

use std::{collections::BTreeMap, time::Duration};

use common::*;
use monitorly_core::check::{CheckStatus, FailureKind};
use monitorly_monitoring::{CheckContext, Checker, LocalAccess, LocalScript};
use serde_json::{Value, json};

#[tokio::test]
async fn local_checks_need_permission() {
    for v in [
        json!({"type": "docker", "container": "web"}),
        json!({"type": "system"}),
        json!({"type": "process", "name": "x"}),
        json!({"type": "script", "name": "backup"}),
    ] {
        assert_down(&run(v).await, FailureKind::Blocked, "on this machine");
    }
}

fn local(local: LocalAccess) -> CheckContext {
    CheckContext { local, ..context() }
}

async fn docker(endpoint: String, v: Value) -> monitorly_core::check::CheckOutcome {
    let ctx = local(LocalAccess { docker: Some(endpoint), ..LocalAccess::default() });
    Checker::new().run(&spec(v), &ctx).await
}

fn inspect(request: &str) -> String {
    let state = |v: Value| {
        let body = json!({"State": v, "Config": {"Image": "nginx:1"}, "RestartCount": 2}).to_string();
        // Chunked, as the real daemon answers.
        format!(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{body}\r\n0\r\n\r\n",
            body.len()
        )
    };
    match request.split(' ').nth(1).unwrap_or_default() {
        "/containers/web/json" => {
            state(json!({"Status": "running", "ExitCode": 0, "StartedAt": "2025-01-01T00:00:00.5Z"}))
        }
        "/containers/sick/json" => state(json!({"Status": "running", "Health": {"Status": "unhealthy"}})),
        "/containers/dead/json" => state(json!({"Status": "exited", "ExitCode": 137})),
        "/containers/odd/json" => response("200 OK", "", "[]"),
        _ => response("404 Not Found", "", r#"{"message":"No such container"}"#),
    }
}

#[tokio::test]
async fn docker_over_tcp() {
    let addr = http(inspect).await;
    let ask = |name: &str| docker(format!("http://{addr}"), json!({"type": "docker", "container": name}));
    let o = ask("web").await;
    assert_up(&o);
    assert_eq!((&o.details["image"], &o.details["restart_count"]), (&json!("nginx:1"), &json!(2)));
    assert_eq!(o.details["started_at"], 1735689600500i64);
    assert_down(&ask("sick").await, FailureKind::Status, "Container sick is unhealthy");
    let lax = json!({"type": "docker", "container": "sick", "require_healthy": false});
    assert_up(&docker(format!("tcp://{addr}/"), lax).await);
    assert_down(&ask("dead").await, FailureKind::Status, "Container dead has exited with code 137");
    assert_down(&ask("none").await, FailureKind::Status, "There is no container named none");
    assert_down(&ask("odd").await, FailureKind::Internal, "no container state");
    for name in ["../../info", "a/b", "a?x", ".."] {
        assert_down(&ask(name).await, FailureKind::Protocol, "is not a container name");
    }
    let o = docker(
        format!("http://127.0.0.1:{}", closed_port().await),
        json!({"type": "docker", "container": "x"}),
    )
    .await;
    assert_down(&o, FailureKind::Internal, "Could not reach Docker");
}

#[cfg(windows)]
#[tokio::test]
async fn docker_over_a_named_pipe() {
    use tokio::io::AsyncWriteExt;
    let name = format!(r"\\.\pipe\monitorly-test-{}", std::process::id());
    let mut pipe = tokio::net::windows::named_pipe::ServerOptions::new().create(&name).unwrap();
    tokio::spawn(async move {
        pipe.connect().await.unwrap();
        let request = read_request(&mut pipe).await;
        pipe.write_all(inspect(&request).as_bytes()).await.unwrap();
        pipe.flush().await.unwrap();
        tokio::time::sleep(Duration::from_secs(5)).await;
    });
    let endpoint = format!("npipe:////./pipe/monitorly-test-{}", std::process::id());
    assert_up(&docker(endpoint, json!({"type": "docker", "container": "web"})).await);
}

#[cfg(unix)]
#[tokio::test]
async fn docker_over_a_unix_socket() {
    use tokio::io::AsyncWriteExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("docker.sock");
    let listener = tokio::net::UnixListener::bind(&path).unwrap();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            let request = read_request(&mut s).await;
            s.write_all(inspect(&request).as_bytes()).await.unwrap();
        }
    });
    let path = path.to_str().unwrap();
    assert_up(&docker(path.into(), json!({"type": "docker", "container": "web"})).await);
    assert_up(&docker(format!("unix://{path}"), json!({"type": "docker", "container": "web"})).await);
}

#[tokio::test]
async fn system_and_metrics() {
    let ctx = local(LocalAccess { system: true, ..LocalAccess::default() });
    let checker = Checker::new();
    let o = checker.run(&spec(json!({"type": "system"})), &ctx).await;
    assert_up(&o);
    assert!(o.details["memory_pct"].as_f64().unwrap() > 0.0);
    let o = checker.run(&spec(json!({"type": "system", "max_memory_pct": 0.1})), &ctx).await;
    assert_down(&o, FailureKind::Threshold, "Memory usage is");
    let m = tokio::task::spawn_blocking(move || checker.host_metrics()).await.unwrap();
    assert!(m.memory_total > m.memory_used && m.memory_used > 0 && m.uptime_secs > 0 && m.at > 0);
    assert!((0.0..=100.0).contains(&m.cpu_pct));
}

#[tokio::test]
async fn processes() {
    let ctx = local(LocalAccess { process: true, ..LocalAccess::default() });
    let me = std::env::current_exe().unwrap().file_stem().unwrap().to_string_lossy().into_owned();
    let o = Checker::new().run(&spec(json!({"type": "process", "name": me})), &ctx).await;
    assert_up(&o);
    let o = Checker::new().run(&spec(json!({"type": "process", "name": me, "min_count": 5000})), &ctx).await;
    assert_down(&o, FailureKind::Threshold, "expected at least 5000");
    let o = Checker::new().run(&spec(json!({"type": "process", "name": "no-such-process"})), &ctx).await;
    assert_down(&o, FailureKind::Threshold, "no-such-process is not running");
}

/// A script that works in `cmd` and `sh`.
fn script(windows: &str, unix: &str) -> LocalScript {
    let command: Vec<&str> =
        if cfg!(windows) { vec!["cmd.exe", "/D", "/C", windows] } else { vec!["sh", "-c", unix] };
    LocalScript {
        command: command.into_iter().map(str::to_owned).collect(),
        timeout_secs: None,
        env: BTreeMap::from([("GREETING".into(), "hello".into())]),
    }
}

async fn run_script(s: LocalScript, timeout: Duration) -> monitorly_core::check::CheckOutcome {
    let scripts = BTreeMap::from([("job".to_owned(), s)]);
    let ctx = CheckContext { timeout, ..local(LocalAccess { scripts, ..LocalAccess::default() }) };
    Checker::new().run(&spec(json!({"type": "script", "name": "job"})), &ctx).await
}

#[tokio::test]
async fn script_exit_codes() {
    let t = Duration::from_secs(10);
    let o = run_script(script("echo %GREETING%& echo more", "echo $GREETING; echo more"), t).await;
    assert_up(&o);
    assert_eq!(o.message, "hello");
    assert!(o.details["output"].as_str().unwrap().contains("more") && o.latency_ms.is_some());
    let o = run_script(script("echo disk filling up& exit 1", "echo disk filling up; exit 1"), t).await;
    assert_eq!((o.status, o.failure), (CheckStatus::Degraded, Some(FailureKind::JobFailed)));
    assert_eq!(o.message, "disk filling up");
    let o = run_script(script("exit 2", "exit 2"), t).await;
    assert_down(&o, FailureKind::JobFailed, "The script failed with exit code 2");
    let o = run_script(script("echo oops 1>&2& exit 7", "echo oops >&2; exit 7"), t).await;
    assert_down(&o, FailureKind::JobFailed, "oops");
    assert_eq!(o.details["exit_code"], 7);
    let missing =
        LocalScript { command: vec!["no-such-program-1".into()], timeout_secs: None, env: BTreeMap::new() };
    assert_down(&run_script(missing, t).await, FailureKind::Internal, "Could not start the script");
    let empty = LocalScript { command: vec![], timeout_secs: None, env: BTreeMap::new() };
    assert_down(&run_script(empty, t).await, FailureKind::Internal, "no command");
}

#[tokio::test]
async fn long_output_is_truncated() {
    let s = script("for /L %i in (1,1,3000) do @echo 0123456789", "yes 0123456789 | head -n 200000");
    let o = run_script(s, Duration::from_secs(30)).await;
    assert_up(&o);
    assert_eq!(o.details["output"].as_str().unwrap().len(), 4000);
}

#[tokio::test]
async fn slow_scripts_are_killed_with_their_children() {
    let dir = tempfile::tempdir().unwrap();
    let mark = dir.path().join("mark");
    let path = mark.to_str().unwrap();
    // The child would create the file after two seconds if it survived.
    let mut s = script(
        &format!(
            "echo begun& cmd.exe /D /C \"ping -n 3 127.0.0.1 >nul & echo x>{path}\"& ping -n 30 127.0.0.1 >nul"
        ),
        &format!("echo begun; (sleep 2; echo x > '{path}') & sleep 30"),
    );
    s.timeout_secs = Some(1);
    let started = std::time::Instant::now();
    let o = run_script(s, Duration::from_secs(20)).await;
    assert_down(&o, FailureKind::Timeout, "The script was stopped after 1 s");
    assert_eq!(o.details["output"], "begun");
    assert!(started.elapsed() < Duration::from_secs(5));
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(!mark.exists(), "the child process outlived the script");
}
