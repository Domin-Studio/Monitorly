use std::{
    fs::File,
    io::{BufReader, BufWriter, IsTerminal},
    path::PathBuf,
};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use monitorly_core::logfile::LogFile;
use monitorly_db::{Db, PoolConfig, params};
use monitorly_security::{Vault, password};
use monitorly_server::{
    config::{self, Config},
    serve,
    services::rekey,
};
use tokio_util::sync::CancellationToken;

#[derive(Parser)]
#[command(
    name = "monitorly-server",
    version,
    about = "Self-hosted monitoring. Settings are read from environment variables."
)]
struct Cli {
    /// Read settings from a file with NAME=value lines. Environment variables take precedence.
    #[arg(long, global = true, value_name = "FILE")]
    env_file: Option<PathBuf>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Run the server (default).
    Serve,
    /// Exit with 0 when the local server answers. Used by container health checks.
    Healthcheck,
    /// Write all data to a file. Works while the server runs and moves data between database types.
    Backup {
        file: PathBuf,
        /// Leave out check results, metrics and events.
        #[arg(long)]
        without_history: bool,
    },
    /// Load a backup into an empty database. Stop the server first.
    Restore { file: PathBuf },
    /// Print a new master key.
    GenerateKey,
    /// Re-encrypt stored secrets with the first key in MONITORLY_MASTER_KEY.
    RotateKeys,
    /// Set a new password for a user, end their sessions and optionally turn off two-factor sign-in.
    ResetPassword {
        email: String,
        #[arg(long)]
        disable_totp: bool,
    },
}

fn log() -> Result<()> {
    let filter = config::var("MONITORLY_LOG")
        .and_then(|f| f.parse::<tracing_subscriber::EnvFilter>().ok())
        .unwrap_or_else(|| "info,sqlx=warn,hyper=warn,hickory_resolver=error,hickory_proto=error".into());
    let builder = tracing_subscriber::fmt().with_env_filter(filter).with_target(false);
    if let Some(path) = config::var("MONITORLY_LOG_FILE") {
        // For systems without a service journal. The file is limited in size.
        let file = LogFile::open(path.as_ref()).with_context(|| format!("cannot write to {path}"))?;
        builder.with_ansi(false).with_writer(std::sync::Mutex::new(file)).init();
        return Ok(());
    }
    if config::var("MONITORLY_LOG_FORMAT").is_some_and(|f| f == "json") {
        builder.json().init();
    } else {
        builder.with_ansi(std::io::stdout().is_terminal()).init();
    }
    Ok(())
}

async fn open(config: &Config) -> Result<Db> {
    let url = config
        .database_url
        .as_deref()
        .context("no database is configured yet; run the server and finish the setup")?;
    Ok(Db::open(url, PoolConfig { max_connections: 4, ..Default::default() }).await?)
}

async fn terminated() {
    let interrupt = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                tokio::select! {
                    _ = interrupt => {}
                    _ = term.recv() => {}
                }
            }
            Err(_) => drop(interrupt.await),
        }
    }
    #[cfg(not(unix))]
    drop(interrupt.await);
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    if matches!(cli.command, Some(Command::GenerateKey)) {
        println!("{}", Vault::generate_key());
        return Ok(());
    }
    monitorly_security::install_crypto_provider();
    if let Some(f) = &cli.env_file {
        config::use_env_file(f)?;
    }
    let config = Config::load()?;
    match cli.command.unwrap_or(Command::Serve) {
        Command::Serve => {
            log()?;
            let stop = CancellationToken::new();
            let signal = stop.clone();
            tokio::spawn(async move {
                terminated().await;
                signal.cancel();
            });
            serve(config, stop, |_| {}).await
        }
        Command::Healthcheck => {
            let scheme = if config.tls.is_some() { "https" } else { "http" };
            let host = if config.bind.ip().is_unspecified() {
                "127.0.0.1".to_owned()
            } else {
                config.bind.ip().to_string()
            };
            let host = if host.contains(':') { format!("[{host}]") } else { host };
            let url = format!("{scheme}://{host}:{}/healthz", config.bind.port());
            // The certificate names the public address, not the loopback one.
            let client = reqwest::Client::builder()
                .no_proxy()
                .danger_accept_invalid_certs(config.tls.is_some())
                .timeout(std::time::Duration::from_secs(5))
                .build()?;
            client.get(&url).send().await?.error_for_status()?;
            Ok(())
        }
        Command::Backup { file, without_history } => {
            let db = open(&config).await?;
            let mut o = std::fs::OpenOptions::new();
            o.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
            let mut out =
                BufWriter::new(o.open(&file).with_context(|| format!("cannot create {}", file.display()))?);
            let rows = db.backup(&mut out, !without_history).await?;
            out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
            println!("Saved {rows} rows to {}.", file.display());
            println!(
                "Secrets in this file are encrypted. Keep a separate copy of the master key: without it they cannot be recovered."
            );
            Ok(())
        }
        Command::Restore { file } => {
            let db = open(&config).await?;
            let input =
                BufReader::new(File::open(&file).with_context(|| format!("cannot read {}", file.display()))?);
            let rows = db.restore(input).await?;
            println!(
                "Restored {rows} rows. Start the server with the master key that belongs to this backup."
            );
            Ok(())
        }
        Command::RotateKeys => {
            let n = rekey::run(&open(&config).await?, &config.vault()?).await?;
            println!("Re-encrypted {n} values. The older keys can now be removed from MONITORLY_MASTER_KEY.");
            Ok(())
        }
        Command::ResetPassword { email, disable_totp } => {
            let db = open(&config).await?;
            let id = db
                .opt("SELECT id FROM users WHERE email = ?", params![email.trim().to_lowercase()], |r| {
                    r.text("id")
                })
                .await?
                .with_context(|| format!("no user has the address {email}"))?;
            // Scripts may pipe the password in; people type it without seeing it.
            let new = if std::io::stdin().is_terminal() {
                rpassword::prompt_password("New password: ")?
            } else {
                let mut line = String::new();
                std::io::stdin().read_line(&mut line)?;
                line
            };
            let new = new.trim_end_matches(['\r', '\n']);
            if new.is_empty() {
                bail!("no password was entered");
            }
            password::validate(new, &email)?;
            db.exec(
                "UPDATE users SET password_hash = ?, failed_logins = 0, locked_until = 0 WHERE id = ?",
                params![password::hash(new)?, &id],
            )
            .await?;
            db.exec("DELETE FROM sessions WHERE user_id = ?", params![&id]).await?;
            if disable_totp {
                db.exec("UPDATE users SET totp_enabled = 0, totp_secret = NULL WHERE id = ?", params![&id])
                    .await?;
                db.exec("DELETE FROM recovery_codes WHERE user_id = ?", params![&id]).await?;
            }
            println!("The password was changed and all sessions were ended.");
            Ok(())
        }
        Command::GenerateKey => Ok(()),
    }
}
