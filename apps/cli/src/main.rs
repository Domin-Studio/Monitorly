use std::{
    io::{BufRead, IsTerminal, Read},
    path::PathBuf,
    process::ExitCode,
};

use anyhow::{Context, Result, bail};
use clap::{Args, CommandFactory, Parser, Subcommand};
use serde_json::{Value, json};

mod api;
mod apply;
mod commands;
mod heartbeat;
mod manifest;
mod output;
mod settings;

use api::{Api, Failure, exit, failure};
use settings::Saved;

const EXIT_CODES: &str = "\
Exit codes: 0 success, 1 failure, 2 wrong usage, 3 not authorised, 4 not found, 5 rejected as invalid,
6 server unreachable, 10 the target is down.";

/// Command line client for Monitorly.
#[derive(Parser)]
#[command(name = "monitorly", version, arg_required_else_help = true, after_help = EXIT_CODES)]
struct Cli {
    /// Address of the Monitorly server
    #[arg(long, global = true, env = "MONITORLY_URL", value_name = "URL")]
    server: Option<String>,
    /// Organisation id, slug or name
    #[arg(long, global = true, env = "MONITORLY_ORG")]
    org: Option<String>,
    /// Print JSON instead of text
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Store the server address and an API token for later commands
    Login {
        /// Read the token from standard input instead of asking for it
        #[arg(long)]
        token_stdin: bool,
    },
    /// Remove the stored token from this computer
    Logout,
    /// Show the state of all monitors and open incidents
    Status {
        /// Exit with 10 when a monitor is down
        #[arg(long)]
        exit_code: bool,
    },
    /// List, create and control monitors
    #[command(subcommand)]
    Monitors(Monitors),
    /// Create and update monitors so that they match a file
    Apply {
        /// YAML, TOML or JSON file, or - for standard input
        #[arg(short, long, value_name = "FILE")]
        file: PathBuf,
        /// Show what would change without changing it
        #[arg(long)]
        dry_run: bool,
        /// Also delete monitors that are not in the file
        #[arg(long)]
        prune: bool,
        /// Send plain-text credentials from the file again
        #[arg(long)]
        update_secrets: bool,
        /// Do not ask before deleting
        #[arg(short, long)]
        yes: bool,
    },
    /// Write all monitors in the format that `apply` reads
    Export {
        /// Defaults to the file extension, then to YAML
        #[arg(long, value_enum)]
        format: Option<manifest::Format>,
        /// Write to a file instead of standard output
        #[arg(short, long, value_name = "FILE")]
        output: Option<PathBuf>,
    },
    /// List and manage incidents
    #[command(subcommand)]
    Incidents(Incidents),
    /// Report the result of a job to a heartbeat monitor
    #[command(subcommand)]
    Heartbeat(Heartbeat),
    /// Run a check once from the server, without creating a monitor
    Test {
        /// A file with a check or monitor, - for standard input, or an http(s) address
        spec: String,
    },
    /// List and store secrets
    #[command(subcommand)]
    Secrets(Secrets),
    /// Print a completion script for your shell
    Completions { shell: clap_complete::Shell },
}

#[derive(Subcommand)]
pub enum Monitors {
    /// List monitors
    #[command(visible_alias = "ls")]
    List {
        /// up, down, degraded, pending, maintenance or paused
        #[arg(long)]
        status: Option<String>,
        /// Check type, e.g. http
        #[arg(long)]
        kind: Option<String>,
        #[arg(long)]
        tag: Option<String>,
        /// Text to search for
        #[arg(short, long)]
        query: Option<String>,
    },
    /// Show one monitor with its uptime
    Show {
        /// Name or id
        monitor: String,
    },
    /// Create a monitor from options or from a file
    #[command(args_conflicts_with_subcommands = true, arg_required_else_help = true)]
    Create {
        /// File with a monitor, or with a check when --name is given; - for standard input
        #[arg(short, long, value_name = "FILE")]
        file: Option<PathBuf>,
        /// Name for a file that contains only a check
        #[arg(long, requires = "file")]
        name: Option<String>,
        #[command(subcommand)]
        kind: Option<Create>,
    },
    /// Stop checking until resumed
    Pause {
        #[arg(required = true, value_name = "MONITOR")]
        monitors: Vec<String>,
    },
    /// Continue checking
    Resume {
        #[arg(required = true, value_name = "MONITOR")]
        monitors: Vec<String>,
    },
    /// Run a check now
    Check {
        #[arg(required = true, value_name = "MONITOR")]
        monitors: Vec<String>,
    },
    /// Delete monitors and their history
    Delete {
        #[arg(required = true, value_name = "MONITOR")]
        monitors: Vec<String>,
        /// Do not ask for confirmation
        #[arg(short, long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
pub enum Create {
    /// Request a web address
    Http {
        #[arg(long)]
        url: String,
        #[arg(long, default_value = "GET")]
        method: String,
        /// Accepted status code or range; repeatable
        #[arg(long, value_name = "CODE", default_value = "200-299")]
        expect_status: Vec<String>,
        /// Fail unless the response contains this text
        #[arg(long, value_name = "TEXT")]
        contains: Option<String>,
        #[command(flatten)]
        common: Common,
    },
    /// Open a TCP connection
    Tcp {
        #[arg(long)]
        host: String,
        #[arg(long)]
        port: u16,
        #[command(flatten)]
        common: Common,
    },
    /// Send ICMP echo requests
    Ping {
        #[arg(long)]
        host: String,
        #[command(flatten)]
        common: Common,
    },
    /// Wait for a job to report in
    Heartbeat {
        /// Expected seconds between heartbeats
        #[arg(long, value_name = "SECONDS", required_unless_present = "cron", conflicts_with = "cron")]
        every: Option<u32>,
        /// Five-field cron expression of the job
        #[arg(long)]
        cron: Option<String>,
        /// Time zone of the cron expression
        #[arg(long, requires = "cron")]
        timezone: Option<String>,
        /// Seconds a heartbeat may be late
        #[arg(long, default_value_t = 300)]
        grace: u32,
        /// Only accept signed heartbeats
        #[arg(long)]
        require_signature: bool,
        #[command(flatten)]
        common: Common,
    },
}

#[derive(Args)]
pub struct Common {
    #[arg(long)]
    name: String,
    #[arg(long, default_value = "")]
    description: String,
    /// Repeatable
    #[arg(long = "tag")]
    tags: Vec<String>,
    /// Name or id of an existing group
    #[arg(long)]
    group: Option<String>,
    /// Seconds between checks
    #[arg(long, value_name = "SECONDS")]
    interval: Option<u32>,
    /// Seconds before a check counts as failed
    #[arg(long, value_name = "SECONDS")]
    timeout: Option<u32>,
    /// `server` or the name of an agent; repeatable
    #[arg(long = "location")]
    locations: Vec<String>,
    /// Permit private network addresses; needs administrator rights
    #[arg(long)]
    allow_private: bool,
    /// Create it without starting it
    #[arg(long)]
    paused: bool,
}

#[derive(Subcommand)]
pub enum Incidents {
    /// List incidents; open ones by default
    #[command(visible_alias = "ls")]
    List {
        /// Show resolved incidents instead
        #[arg(long, conflicts_with = "all")]
        resolved: bool,
        /// Show open and resolved incidents
        #[arg(long)]
        all: bool,
    },
    /// Report an incident
    Create {
        #[arg(long)]
        title: String,
        #[arg(long)]
        message: String,
        #[arg(long, default_value = "major", value_parser = ["minor", "major", "critical"])]
        severity: String,
        #[arg(long, default_value = "investigating", value_parser = ["investigating", "identified", "monitoring"])]
        status: String,
        /// Affected monitor, name or id; repeatable
        #[arg(long = "monitor")]
        monitors: Vec<String>,
        /// Id of a status page that shows it; repeatable
        #[arg(long = "status-page")]
        status_pages: Vec<String>,
        /// E-mail the subscribers of those status pages
        #[arg(long)]
        notify: bool,
    },
    /// Add an update to an incident
    Update {
        id: String,
        #[arg(long)]
        message: String,
        /// Keeps the current status when left out
        #[arg(long, value_parser = ["investigating", "identified", "monitoring", "resolved"])]
        status: Option<String>,
        /// Do not show the update on status pages
        #[arg(long)]
        private: bool,
        /// E-mail subscribers
        #[arg(long)]
        notify: bool,
    },
    /// Close an incident
    Resolve {
        id: String,
        #[arg(long, default_value = "This incident has been resolved.")]
        message: String,
        /// E-mail subscribers
        #[arg(long)]
        notify: bool,
    },
}

#[derive(Subcommand)]
enum Heartbeat {
    /// Send one heartbeat; it means success unless --start or --fail is given
    Send {
        /// Id of the heartbeat monitor
        monitor: String,
        /// The job has started
        #[arg(long, conflicts_with = "fail")]
        start: bool,
        /// The job has failed
        #[arg(long)]
        fail: bool,
        #[arg(long)]
        message: Option<String>,
        #[arg(long, value_name = "MS")]
        duration_ms: Option<u64>,
        /// Exit code of the job; anything but 0 means failure
        #[arg(long, value_name = "CODE", allow_negative_numbers = true)]
        exit_code: Option<i64>,
        #[command(flatten)]
        auth: heartbeat::Auth,
    },
    /// Run a command and report its start, duration and result
    ///
    /// The exit code is that of the command. Problems with Monitorly only produce a warning.
    Run {
        /// Id of the heartbeat monitor
        monitor: String,
        #[command(flatten)]
        auth: heartbeat::Auth,
        /// The command, after --
        #[arg(last = true, required = true)]
        command: Vec<std::ffi::OsString>,
    },
}

#[derive(Subcommand)]
pub enum Secrets {
    /// List secrets; values are never shown
    #[command(visible_alias = "ls")]
    List,
    /// Create a secret or replace its value, which is read from standard input
    Set {
        name: String,
        #[arg(long)]
        description: Option<String>,
        /// Refer to an environment variable of the server instead of storing a value
        #[arg(long, value_name = "VARIABLE")]
        server_env: Option<String>,
    },
}

/// Reads a secret without echoing it, or takes standard input when it is not a terminal.
pub fn read_secret(prompt: &str) -> Result<String> {
    if std::io::stdin().is_terminal() {
        return rpassword::prompt_password(prompt).context("could not read the input");
    }
    let mut s = String::new();
    std::io::stdin().take(1024 * 1024).read_to_string(&mut s).context("could not read standard input")?;
    // Files and `echo` end with a newline that is not part of the value.
    Ok(s.strip_suffix('\n').map(|s| s.strip_suffix('\r').unwrap_or(s)).unwrap_or(&s).to_owned())
}

/// Asks before something is destroyed. Scripts must pass --yes.
pub fn confirm(question: &str, yes: bool) -> Result<()> {
    if yes {
        return Ok(());
    }
    if !std::io::stdin().is_terminal() {
        return Err(failure(2, format!("{question} Pass --yes to confirm.")));
    }
    eprint!("{question} [y/N] ");
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    if matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes") { Ok(()) } else { bail!("cancelled") }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: could not start: {e}");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(execute(&cli)) {
        Ok(code) => code,
        Err(e) => {
            let known = e.downcast_ref::<Failure>();
            match known.and_then(|f| f.envelope.as_ref()).filter(|_| cli.json) {
                Some(envelope) => eprintln!("{envelope}"),
                None if cli.json => {
                    eprintln!("{}", json!({"error": {"code": "client", "message": format!("{e:#}")}}));
                }
                None => eprintln!("error: {e:#}"),
            }
            ExitCode::from(known.map_or(exit::FAILED, |f| f.exit))
        }
    }
}

fn connect(cli: &Cli) -> Result<Api> {
    let saved = Saved::load(&settings::path()?).map_err(|e| failure(exit::AUTH, format!("{e:#}")))?;
    let server =
        cli.server.clone().or_else(|| saved.as_ref().map(|s| s.server.clone())).ok_or_else(|| {
            failure(
                exit::AUTH,
                "not logged in. Run `monitorly login`, or set MONITORLY_URL and MONITORLY_TOKEN.",
            )
        })?;
    let server = settings::server_url(&server)?;
    let env = std::env::var("MONITORLY_TOKEN").ok().filter(|t| !t.trim().is_empty());
    // The saved organisation belongs to the saved token.
    let org = if env.is_none() { saved.as_ref().and_then(|s| s.org.clone()) } else { None };
    let token =
        settings::token_for(&server, env, saved.as_ref()).map_err(|e| failure(exit::AUTH, e.to_string()))?;
    Api::new(server, &token, cli.org.clone().filter(|o| !o.is_empty()), org)
}

async fn execute(cli: &Cli) -> Result<ExitCode> {
    match &cli.command {
        Command::Login { token_stdin } => login(cli, *token_stdin).await?,
        Command::Logout => {
            let p = settings::path()?;
            match std::fs::remove_file(&p) {
                Ok(()) => println!(
                    "Removed {}. Revoke the token in the dashboard if you no longer need it.",
                    p.display()
                ),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => println!("You were not logged in."),
                Err(e) => return Err(e).with_context(|| format!("could not remove {}", p.display())),
            }
        }
        Command::Status { exit_code } => {
            if commands::status(&connect(cli)?, cli.json).await? && *exit_code {
                return Ok(ExitCode::from(exit::UNHEALTHY));
            }
        }
        Command::Monitors(m) => commands::monitors(&connect(cli)?, m, cli.json).await?,
        Command::Apply { file, dry_run, prune, update_secrets, yes } => {
            let options = apply::Options {
                file: file.clone(),
                dry_run: *dry_run,
                prune: *prune,
                update_secrets: *update_secrets,
                yes: *yes,
                json: cli.json,
            };
            apply::apply(&connect(cli)?, &options).await?;
        }
        Command::Export { format, output } => {
            let format = if cli.json { Some(manifest::Format::Json) } else { *format };
            apply::export(&connect(cli)?, format, output.as_deref()).await?;
        }
        Command::Incidents(i) => commands::incidents(&connect(cli)?, i, cli.json).await?,
        Command::Heartbeat(h) => return beat(cli, h).await,
        Command::Test { spec } => {
            if !commands::test(&connect(cli)?, spec, cli.json).await? {
                return Ok(ExitCode::from(exit::UNHEALTHY));
            }
        }
        Command::Secrets(s) => commands::secrets(&connect(cli)?, s, cli.json).await?,
        Command::Completions { shell } => {
            let mut out = Vec::new();
            clap_complete::generate(*shell, &mut Cli::command(), "monitorly", &mut out);
            output::print(&String::from_utf8_lossy(&out));
        }
    }
    Ok(ExitCode::SUCCESS)
}

async fn login(cli: &Cli, token_stdin: bool) -> Result<()> {
    let address = match &cli.server {
        Some(s) => s.clone(),
        None if std::io::stdin().is_terminal() && !token_stdin => {
            eprint!("Server address (e.g. https://monitorly.example.com): ");
            let mut line = String::new();
            std::io::stdin().lock().read_line(&mut line)?;
            line
        }
        None => return Err(failure(2, "give the server address with --server")),
    };
    let server = settings::server_url(&address)?;
    if settings::exposes_token(&server) {
        eprintln!("warning: {server} is not encrypted; anyone on the network path can read your token");
    }
    let token = match std::env::var("MONITORLY_TOKEN") {
        Ok(t) if !t.trim().is_empty() && !token_stdin => t,
        _ => read_secret("API token (starts with mly_): ")?,
    };
    let token = token.trim().to_owned();
    if token.starts_with("mag_") || token.starts_with("mhb_") {
        return Err(failure(
            exit::AUTH,
            "this is an agent or heartbeat token; create an API token under Settings, API tokens",
        ));
    }
    let api = Api::new(server.clone(), &token, None, None)?;
    let me = api.call(reqwest::Method::GET, &["me"], &[], None).await?;
    let wanted = cli.org.as_deref().filter(|o| !o.is_empty());
    let org = match api::pick_org(&me, wanted) {
        Ok(id) => Some(id),
        Err(e) if wanted.is_some() || me["organisations"].as_array().is_none_or(Vec::is_empty) => {
            return Err(e);
        }
        Err(_) => None,
    };
    let path = settings::path()?;
    Saved { server: server.to_string(), token, org: org.clone() }.save(&path)?;

    let name = me["organisations"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|o| o["id"].as_str() == org.as_deref())
        .map(|o| output::field(o, "name"));
    if cli.json {
        output::json(&json!({"server": server, "organisation_id": org, "config": path}));
        return Ok(());
    }
    println!("Logged in to {server} as {}", output::field(&me["user"], "email"));
    match name {
        Some(n) => println!("Organisation: {n}"),
        None => println!("This token can use several organisations; choose one with --org or MONITORLY_ORG."),
    }
    println!("Saved in {}", path.display());
    Ok(())
}

async fn beat(cli: &Cli, h: &Heartbeat) -> Result<ExitCode> {
    // Heartbeats only need the address, never the API token.
    let sender = |monitor: &str, auth: &heartbeat::Auth| {
        let address = match &cli.server {
            Some(s) => s.clone(),
            None => Saved::load(&settings::path()?)?.context("no server address; set MONITORLY_URL")?.server,
        };
        heartbeat::Sender::new(settings::server_url(&address)?, monitor, auth)
    };
    match h {
        Heartbeat::Send { monitor, start, fail, message, duration_ms, exit_code, auth } => {
            let phase = match (start, fail) {
                (true, _) => "start",
                (_, true) => "fail",
                _ if exit_code.is_some_and(|c| c != 0) => "fail",
                _ => "success",
            };
            let mut body = json!({});
            let fields = [
                ("message", message.clone().map(Value::from)),
                ("duration_ms", duration_ms.map(Value::from)),
                ("exit_code", exit_code.map(Value::from)),
            ];
            for (k, v) in fields {
                if let Some(v) = v {
                    body[k] = v;
                }
            }
            let r = sender(monitor, auth)?.send(phase, &body, 3, std::time::Duration::from_secs(10)).await?;
            if cli.json {
                output::json(&r);
            } else {
                println!("Sent {phase}. Next heartbeat expected by {}", output::time(&r["next_expected_at"]));
            }
            Ok(ExitCode::SUCCESS)
        }
        Heartbeat::Run { monitor, auth, command } => {
            let code = heartbeat::run(sender(monitor, auth), command).await;
            // `ExitCode` holds 8 bits, but Windows programs use all 32.
            std::process::exit(code)
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn command_definitions_are_consistent() {
        use clap::CommandFactory;
        super::Cli::command().debug_assert();
    }
}
