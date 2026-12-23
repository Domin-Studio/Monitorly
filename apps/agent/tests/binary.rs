//! The compiled program with its real check executor.

use std::{
    path::Path,
    process::{Command, Output, Stdio},
    time::Duration,
};

use futures_util::{SinkExt, StreamExt};
use monitorly_agent::state::State;
use serde_json::{Value, json};
use tokio::{net::TcpListener, time::timeout};
use tokio_tungstenite::{accept_async, tungstenite::Message};

const BIN: &str = env!("CARGO_BIN_EXE_monitorly-agent");
const TOKEN: &str = "mag_test_token_0123456789";
const PATIENCE: Duration = Duration::from_secs(30);

fn agent(config: &Path) -> Command {
    let mut c = Command::new(BIN);
    for v in ["MONITORLY_AGENT_SERVER", "MONITORLY_AGENT_TOKEN", "MONITORLY_AGENT_STATE_DIR"] {
        c.env_remove(v);
    }
    c.arg("--config").arg(config).stdin(Stdio::null());
    c
}

fn text(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

#[tokio::test]
async fn runs_real_checks_and_reports_its_health() {
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = target.local_addr().unwrap().port();
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("agent.toml");
    // Any program will do as a script; this one prints its version and exits.
    std::fs::write(
        &config,
        format!(
            "server = \"http://{}\"\ntoken = \"{TOKEN}\"\nstate_dir = '{}'\nlog_file = '{}'\n\
             [scripts.version]\ncommand = ['{BIN}', '--version']\n",
            server.local_addr().unwrap(),
            dir.path().display(),
            dir.path().join("agent.log").display(),
        ),
    )
    .unwrap();
    let healthy = || agent(&config).arg("healthcheck").status().unwrap().success();
    assert!(!healthy(), "nothing is running yet");

    let mut child = tokio::process::Command::from({
        let mut c = agent(&config);
        c.arg("run");
        c
    })
    .kill_on_drop(true)
    .spawn()
    .unwrap();
    let (tcp, _) = timeout(PATIENCE, server.accept()).await.unwrap().unwrap();
    let mut ws = accept_async(tcp).await.unwrap();
    let welcome = json!({"type":"welcome","agent_id":"agt_1","name":"rack-1","server_version":"0.1.0"});
    ws.send(Message::text(welcome.to_string())).await.unwrap();
    for (id, spec) in [
        ("open", json!({"type":"tcp","host":"127.0.0.1","port":port})),
        ("script", json!({"type":"script","name":"version"})),
        ("metadata", json!({"type":"http","url":"http://169.254.169.254/latest/meta-data"})),
        ("process", json!({"type":"process","name":"init"})),
    ] {
        let run = json!({"type":"run","task_id":id,"monitor_id":"mon_1","timeout_ms":10000,"spec":spec});
        ws.send(Message::text(run.to_string())).await.unwrap();
    }
    let mut results = std::collections::BTreeMap::new();
    timeout(PATIENCE, async {
        while results.len() < 4 {
            if let Message::Text(t) = ws.next().await.unwrap().unwrap() {
                let v: Value = serde_json::from_str(&t).unwrap();
                if v["type"] == "result" {
                    results.insert(v["task_id"].as_str().unwrap().to_owned(), v["outcome"].clone());
                }
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(results["open"]["status"], "up", "{results:?}");
    assert_eq!(results["script"]["status"], "up", "{results:?}");
    assert_eq!(results["metadata"]["failure"], "blocked", "{results:?}");
    assert_eq!(results["process"]["failure"], "blocked", "{results:?}");

    assert!(healthy());
    let o = agent(&config).arg("status").output().unwrap();
    assert!(o.status.success() && text(&o).contains("rack-1"), "{}", text(&o));
    child.kill().await.unwrap();
    let state = State::read(dir.path()).unwrap();
    assert_eq!(state.agent_name.as_deref(), Some("rack-1"));
    let log = std::fs::read_to_string(dir.path().join("agent.log")).unwrap();
    assert!(log.contains("Connected") && !log.contains(TOKEN), "{log}");
}

#[test]
fn configuration_commands() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("agent.toml");
    let init = |extra: &[&str]| {
        agent(&config)
            .env("MONITORLY_AGENT_TOKEN", TOKEN)
            .args(["init", "--server", "https://monitorly.example.com"])
            .args(extra)
            .output()
            .unwrap()
    };
    assert!(!agent(&config).arg("check-config").status().unwrap().success());
    assert!(init(&["--allow-process"]).status.success());
    assert!(!init(&[]).status.success(), "an existing file is kept");
    let o = agent(&config).arg("check-config").output().unwrap();
    assert!(o.status.success(), "{}", text(&o));
    assert!(text(&o).contains("wss://monitorly.example.com/api/v1/agent/connect"));
    assert!(text(&o).contains("process") && !text(&o).contains(TOKEN));
}

#[test]
fn unattended_updates_need_consent() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("agent.toml");
    std::fs::write(&config, format!("server = \"https://m.example.com\"\ntoken = \"{TOKEN}\"")).unwrap();
    let o = agent(&config).args(["update", "--check", "--unattended"]).output().unwrap();
    assert_eq!(o.status.code(), Some(10), "{}", text(&o));
    let o = agent(&config).args(["update", "--unattended"]).output().unwrap();
    assert!(o.status.success() && text(&o).contains("off"), "{}", text(&o));
}
