use std::{
    io::{IsTerminal, Read},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::Mutex,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use clap::{Args, Parser, Subcommand};
use monitorly_agent::{
    client::{Agent, Executor, Timing},
    config::{Config, Init, Overrides, default_path},
    policy::net_policy,
    state::State,
    update::{Outcome, Updater, asset_name, release_key},
};
use monitorly_core::logfile::LogFile;
use monitorly_core::{
    agent::HostMetrics,
    check::{CheckOutcome, CheckSpec},
    now_ms,
};
use monitorly_monitoring::{CheckContext, Checker, LocalAccess, LocalScript};
use monitorly_security::NetPolicy;
use tokio::sync::watch;
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

/// Runs Monitorly checks from this machine.
#[derive(Parser)]
#[command(name = "monitorly-agent", version, arg_required_else_help = true)]
struct Cli {
    /// Configuration file
    #[arg(short, long, global = true, env = "MONITORLY_AGENT_CONFIG", default_value_os_t = default_path())]
    config: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Connect to the server and run checks until stopped
    Run,
    /// Validate the configuration and show what the server may do
    CheckConfig,
    /// Show whether the running agent is connected
    Status {
        /// Print the raw status as JSON
        #[arg(long)]
        json: bool,
    },
    /// Exit with 0 when the running agent is connected, otherwise 1
    Healthcheck,
    /// Write a configuration file that only its owner can read
    Init(InitArgs),
    /// Install the newest signed release
    Update {
        /// Only look; exits with 0 when an update is available and 10 when not
        #[arg(long)]
        check: bool,
        /// For timers: do nothing unless `auto_update = true`
        #[arg(long)]
        unattended: bool,
    },
}

#[derive(Args)]
struct InitArgs {
    /// Address of the Monitorly server, e.g. https://monitorly.example.com
    #[arg(long, env = "MONITORLY_AGENT_SERVER")]
    server: String,
    /// Agent token. Prefer the environment variable or standard input: arguments are visible to
    /// other users
    #[arg(long, env = "MONITORLY_AGENT_TOKEN", hide_env_values = true)]
    token: Option<String>,
    /// Allow `docker` checks through this socket
    #[arg(long, value_name = "SOCKET")]
    docker: Option<String>,
    /// Allow `process` checks
    #[arg(long)]
    allow_process: bool,
    /// Permit an unencrypted connection to a server on a trusted network
    #[arg(long)]
    insecure_transport: bool,
    /// Write the log to this file instead of to standard error
    #[arg(long, value_name = "FILE")]
    log_file: Option<PathBuf>,
    /// Replace an existing file
    #[arg(long)]
    force: bool,
}

/// Runs checks on this machine with the access that `agent.toml` grants.
struct Local {
    checker: Checker,
    policy: NetPolicy,
    local: LocalAccess,
}

impl Local {
    fn new(cfg: &Config) -> Self {
        let scripts = cfg.scripts.iter().map(|(name, s)| {
            let s =
                LocalScript { command: s.command.clone(), timeout_secs: s.timeout_secs, env: s.env.clone() };
            (name.clone(), s)
        });
        Self {
            checker: Checker::new(),
            policy: net_policy(cfg),
            local: LocalAccess {
                docker: cfg.policy.docker.clone(),
                system: cfg.policy.system,
                process: cfg.policy.process,
                scripts: scripts.collect(),
            },
        }
    }
}

impl Executor for Local {
    async fn run(&self, spec: &CheckSpec, timeout: Duration) -> CheckOutcome {
        let ctx = CheckContext { policy: self.policy.clone(), timeout, local: self.local.clone() };
        self.checker.run(spec, &ctx).await
    }

    fn host_metrics(&self) -> HostMetrics {
        self.checker.host_metrics()
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match execute(&cli) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn start_logging(file: Option<&Path>) -> Result<()> {
    let filter = EnvFilter::try_from_env("MONITORLY_AGENT_LOG").unwrap_or_else(|_| EnvFilter::new("info"));
    let log = tracing_subscriber::fmt().with_env_filter(filter).with_target(false);
    match file {
        Some(f) => {
            let w = LogFile::open(f).with_context(|| format!("could not open the log {}", f.display()))?;
            log.with_ansi(false).with_writer(Mutex::new(w)).init();
        }
        None => {
            let colour = std::io::stderr().is_terminal() && std::env::var_os("NO_COLOR").is_none();
            log.with_ansi(colour).with_writer(std::io::stderr).init();
        }
    }
    Ok(())
}

fn execute(cli: &Cli) -> Result<ExitCode> {
    let load = || Config::load(&cli.config, Overrides::from_env());
    match &cli.command {
        Command::Run => {
            let cfg = load()?;
            start_logging(cfg.log_file.as_deref())?;
            for w in cfg.warnings(&cli.config) {
                warn!("{w}");
            }
            info!(version = env!("CARGO_PKG_VERSION"), checks = %cfg.effective_kinds().join(","), "Agent starting");
            block_on(async {
                let shutdown = shutdown_signal()?;
                Agent::new(&cfg, Local::new(&cfg), Timing::default())?.run(shutdown).await;
                Ok(ExitCode::SUCCESS)
            })
        }
        Command::CheckConfig => {
            let cfg = load()?;
            let list = |v: Vec<String>| if v.is_empty() { "none".into() } else { v.join(", ") };
            println!("Configuration  {} is valid", cli.config.display());
            println!("Server         {}", cfg.connect_url()?);
            println!("Checks         {}", list(cfg.effective_kinds()));
            println!("Scripts        {}", list(cfg.scripts.keys().cloned().collect()));
            println!("Private hosts  {}", if cfg.policy.allow_private { "allowed" } else { "refused" });
            println!("Host metrics   {}", if cfg.policy.system { "sent" } else { "not sent" });
            println!("State          {}", cfg.state_dir().display());
            println!("Auto update    {}", if cfg.auto_update { "on" } else { "off" });
            for w in cfg.warnings(&cli.config) {
                println!("warning: {w}");
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Status { json } => {
            let state = State::read(&load()?.state_dir())?;
            if *json {
                println!("{}", serde_json::to_string_pretty(&state)?);
            } else {
                print!("{}", state.describe());
            }
            Ok(if state.health(now_ms()).is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
        }
        Command::Healthcheck => {
            if let Err(why) = State::read(&load()?.state_dir())?.health(now_ms()) {
                bail!(why);
            }
            println!("healthy");
            Ok(ExitCode::SUCCESS)
        }
        Command::Init(a) => {
            let token = match &a.token {
                Some(t) => t.clone(),
                None => {
                    if std::io::stdin().is_terminal() {
                        eprintln!("Paste the agent token and press Enter:");
                        let mut line = String::new();
                        std::io::stdin().read_line(&mut line)?;
                        line
                    } else {
                        let mut all = String::new();
                        std::io::stdin().take(4096).read_to_string(&mut all)?;
                        all
                    }
                }
            };
            let init = Init {
                server: a.server.trim().to_owned(),
                token: token.trim().to_owned(),
                docker: a.docker.clone(),
                process: a.allow_process,
                insecure_transport: a.insecure_transport,
                log_file: a.log_file.clone(),
            };
            init.write(&cli.config, a.force)?;
            println!("Wrote {}. Start the agent with: monitorly-agent run", cli.config.display());
            Ok(ExitCode::SUCCESS)
        }
        Command::Update { check, unattended } => {
            let cfg = if cli.config.exists() { load()? } else { Config::default() };
            if *unattended && !cfg.auto_update {
                println!("Automatic updates are off (auto_update = false)");
                return Ok(ExitCode::from(if *check { 10 } else { 0 }));
            }
            let key = release_key().context(
                "updates are disabled in this build because it contains no release key; \
                 install an official release or update the way you installed it",
            )?;
            let exe = current_exe().context("cannot locate this program")?;
            ensure!(exe.is_file(), "cannot locate this program");
            // An operator may host releases on an internal mirror.
            let updater = Updater::new(
                &cfg.update_url,
                key,
                env!("CARGO_PKG_VERSION"),
                asset_name(),
                exe,
                NetPolicy::permissive(),
            )?;
            block_on(async {
                let outcome = if *check { updater.check().await } else { updater.install().await }?;
                println!("{outcome}");
                Ok(ExitCode::from(if *check && !matches!(outcome, Outcome::Available { .. }) {
                    10
                } else {
                    0
                }))
            })
        }
    }
}

/// Follows symbolic links, so that an update replaces the program and not the link.
fn current_exe() -> std::io::Result<PathBuf> {
    let p = std::env::current_exe()?;
    // On Windows canonical paths get a `\\\\?\\` prefix that only confuses readers.
    if cfg!(windows) { Ok(p) } else { p.canonicalize() }
}

/// One thread is enough: checks spend their time waiting for the network.
fn block_on<T>(f: impl Future<Output = Result<T>>) -> Result<T> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(16)
        .build()
        .context("could not start the runtime")?
        .block_on(f)
}

/// Turns true on Ctrl-C, SIGTERM or the Windows equivalents.
fn shutdown_signal() -> Result<watch::Receiver<bool>> {
    let (tx, rx) = watch::channel(false);
    #[cfg(unix)]
    let wait = {
        use tokio::signal::unix::{SignalKind, signal};
        let (mut term, mut int) = (signal(SignalKind::terminate())?, signal(SignalKind::interrupt())?);
        async move {
            tokio::select! { _ = term.recv() => {}, _ = int.recv() => {} }
        }
    };
    #[cfg(windows)]
    let wait = {
        use tokio::signal::windows;
        let (mut c, mut brk, mut close, mut down) =
            (windows::ctrl_c()?, windows::ctrl_break()?, windows::ctrl_close()?, windows::ctrl_shutdown()?);
        async move {
            tokio::select! { _ = c.recv() => {}, _ = brk.recv() => {}, _ = close.recv() => {}, _ = down.recv() => {} }
        }
    };
    tokio::spawn(async move {
        wait.await;
        info!("Stopping");
        let _ = tx.send(true);
        // Keeps the sender alive: a closed channel would also mean "stop".
        tx.closed().await;
    });
    Ok(rx)
}
