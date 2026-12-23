//! Database checks over minimal client protocols.
//!
//! Full drivers resolve and connect on their own, which would bypass the network policy, and would make
//! the agent several times larger. A check only needs to log in and run one statement.

mod mongodb;
mod mysql;
mod postgres;
mod redis;

use std::{collections::BTreeMap, time::Duration};

use monitorly_core::check::{CheckOutcome, DatabaseCheck, DatabaseEngine, FailureKind};
use serde_json::Value;
use tokio::io::BufReader;
use url::Url;

use crate::{
    Run,
    net::{self, BoxIo, Fail, Result, Verify, clip},
};

/// Largest single protocol message accepted from a server.
const MAX_MESSAGE: usize = 1 << 20;
/// Result sets are counted, not kept; counting stops here.
const MAX_ROWS: usize = 10_000;

type Wire = BufReader<BoxIo>;
type Details = BTreeMap<String, Value>;

/// Whether to encrypt the connection, in the vocabulary of `sslmode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TlsMode {
    Off,
    /// Encrypt when the server can, without checking its certificate. The default of both the PostgreSQL
    /// and the MySQL client libraries.
    Prefer,
    Require(Verify),
}

/// A parsed connection URL.
struct Target {
    host: String,
    port: u16,
    user: String,
    password: String,
    database: String,
    params: BTreeMap<String, String>,
    insecure: bool,
}

impl Target {
    /// Errors never quote the URL because it contains credentials.
    fn parse(url: &str, schemes: &[&str], port: u16) -> Result<Self> {
        let url = Url::parse(url.trim())
            .map_err(|e| Fail::protocol(format!("The connection URL is not valid: {e}")))?;
        if !schemes.contains(&url.scheme()) {
            return Err(Fail::protocol(format!("The connection URL must start with {}://", schemes[0])));
        }
        let host = url.host_str().filter(|h| !h.is_empty());
        let host = host.ok_or_else(|| Fail::protocol("The connection URL has no host"))?;
        Ok(Self {
            host: decode(host),
            port: url.port().unwrap_or(port),
            user: decode(url.username()),
            password: decode(url.password().unwrap_or_default()),
            database: decode(url.path().trim_start_matches('/')),
            params: url.query_pairs().map(|(k, v)| (k.to_lowercase(), v.into_owned())).collect(),
            insecure: url.fragment() == Some("insecure"),
        })
    }

    fn tls_mode(&self) -> Result<TlsMode> {
        let mode = self.params.get("sslmode").or_else(|| self.params.get("ssl-mode"));
        let Some(mode) = mode.map(|m| m.to_lowercase().replace('_', "-")) else { return Ok(TlsMode::Prefer) };
        Ok(match mode.as_str() {
            "disable" | "disabled" => TlsMode::Off,
            "allow" | "prefer" | "preferred" => TlsMode::Prefer,
            "require" | "required" => TlsMode::Require(Verify::None),
            "verify-ca" => TlsMode::Require(Verify::Chain),
            "verify-full" | "verify-identity" => TlsMode::Require(Verify::Full),
            other => return Err(Fail::protocol(format!("`{}` is not a TLS mode", clip(other, 30)))),
        })
    }
}

fn decode(s: &str) -> String {
    percent_encoding::percent_decode_str(s).decode_utf8_lossy().into_owned()
}

/// What an engine reports after a successful check.
struct Report {
    message: String,
    details: Details,
}

pub(crate) async fn check(run: &Run<'_>, c: &DatabaseCheck) -> Result<CheckOutcome> {
    let query = c.query.as_deref().map(str::trim).filter(|q| !q.is_empty());
    let report = match c.engine {
        DatabaseEngine::Postgres => postgres::check(run, &c.url, query).await?,
        DatabaseEngine::Mysql => mysql::check(run, &c.url, query).await?,
        DatabaseEngine::Redis => redis::check(run, &c.url, query).await?,
        DatabaseEngine::Mongodb => mongodb::check(run, &c.url).await?,
    };
    let mut up = CheckOutcome::up(net::ms(run.started.elapsed()), report.message);
    up.details = report.details;
    Ok(up)
}

fn login_failed(why: &str) -> Fail {
    Fail::protocol(format!("Login failed: {}", clip(why, 160)))
}

fn query_failed(why: &str) -> Fail {
    Fail::new(FailureKind::Assertion, format!("The query failed: {}", clip(why, 160)))
}

fn connected(version: Option<&str>, name: &str) -> String {
    match version {
        Some(v) => format!("Connected to {name} {}", clip(v, 60)),
        None => format!("Connected to {name}"),
    }
}

fn rows(n: usize) -> String {
    match n {
        1 => "The query returned 1 row".into(),
        n if n >= MAX_ROWS => format!("The query returned at least {MAX_ROWS} rows"),
        n => format!("The query returned {n} rows"),
    }
}

/// Polite disconnect that never delays or fails a finished check.
async fn farewell(wire: &mut Wire, bytes: &[u8]) {
    use tokio::io::AsyncWriteExt;
    let _ = net::within(Duration::from_millis(100), async {
        wire.write_all(bytes).await?;
        wire.flush().await?;
        wire.shutdown().await
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        let t =
            Target::parse("postgres://us%40er:p%2Fw@db.test/app?sslmode=verify-full", &["postgres"], 5432)
                .unwrap();
        assert_eq!(
            (t.user.as_str(), t.password.as_str(), t.database.as_str(), t.port),
            ("us@er", "p/w", "app", 5432)
        );
        assert_eq!(t.tls_mode().unwrap(), TlsMode::Require(Verify::Full));
        let t = Target::parse("mysql://db.test:33/?ssl-mode=VERIFY_CA", &["mysql"], 3306).unwrap();
        assert_eq!((t.port, t.tls_mode().unwrap()), (33, TlsMode::Require(Verify::Chain)));
    }

    #[test]
    fn errors_do_not_leak_the_url() {
        for bad in ["postgres://user:hunter2@:99999/", "http://user:hunter2@x", "postgres:///hunter2"] {
            let e = Target::parse(bad, &["postgres"], 1).err().unwrap();
            assert!(!e.message.contains("hunter2"), "{}", e.message);
        }
    }
}
