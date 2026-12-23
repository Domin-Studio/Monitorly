//! Runs one check and prints its outcome:
//! `cargo run --example check -- '{"type":"http","url":"https://example.com"}'`
//!
//! Reads the specification from standard input when no argument is given. This is a local developer tool,
//! so private addresses and local resources are allowed.

use std::{io::Read, time::Duration};

use monitorly_core::check::{CheckSpec, CheckStatus};
use monitorly_monitoring::{CheckContext, Checker, LocalAccess};
use monitorly_security::NetPolicy;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let json = match std::env::args().nth(1) {
        Some(arg) => arg,
        None => {
            let mut text = String::new();
            std::io::stdin().read_to_string(&mut text)?;
            text
        }
    };
    let spec: CheckSpec = serde_json::from_str(&json)?;
    spec.validate()?;
    let docker = if cfg!(windows) { "npipe:////./pipe/docker_engine" } else { "/var/run/docker.sock" };
    let ctx = CheckContext {
        policy: NetPolicy::permissive(),
        timeout: Duration::from_secs(10),
        local: LocalAccess {
            docker: Some(docker.into()),
            system: true,
            process: true,
            ..LocalAccess::default()
        },
    };
    let outcome = Checker::new().run(&spec, &ctx).await;
    println!("{}", serde_json::to_string_pretty(&outcome)?);
    std::process::exit(match outcome.status {
        CheckStatus::Up => 0,
        CheckStatus::Degraded => 1,
        CheckStatus::Down => 2,
    });
}
