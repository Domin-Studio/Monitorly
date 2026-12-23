//! Portable database layer.
//!
//! Queries are written once in a common SQL subset with `?` placeholders. [`Db`] adapts them to the
//! connected engine; the few real differences (upserts, integer sums, type names) are methods of
//! [`Dialect`]. All values are bound, never formatted into SQL.

mod backup;
mod migrate;

use std::{str::FromStr, sync::Arc, time::Duration};

use monitorly_core::{Error, Result};
use serde::de::DeserializeOwned;
use sqlx::{
    Any, AnyPool, AssertSqlSafe, Column, Executor, Row as _, ValueRef,
    any::{AnyArguments, AnyConnectOptions, AnyPoolOptions, AnyRow},
    query::Query,
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

pub use migrate::LATEST as LATEST_MIGRATION;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    Sqlite,
    Postgres,
    /// MySQL and MariaDB.
    Mysql,
}

impl Dialect {
    pub fn from_url(url: &str) -> Result<Self> {
        match url.split(':').next().unwrap_or_default() {
            "sqlite" => Ok(Self::Sqlite),
            "postgres" | "postgresql" => Ok(Self::Postgres),
            "mysql" | "mariadb" => Ok(Self::Mysql),
            _ => Err(Error::field(
                "database_url",
                "must start with sqlite://, postgres://, mysql:// or mariadb://",
            )),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Sqlite => "sqlite",
            Self::Postgres => "postgres",
            Self::Mysql => "mysql",
        }
    }

    /// Casts to a 64-bit integer. `SUM` over integers returns a decimal on PostgreSQL and MySQL.
    pub fn int(self, expr: &str) -> String {
        match self {
            Self::Mysql => format!("CAST({expr} AS SIGNED)"),
            _ => format!("CAST({expr} AS BIGINT)"),
        }
    }

    /// Rounds a timestamp column down to a multiple of `bucket_ms`.
    pub fn bucket(self, column: &str, bucket_ms: i64) -> String {
        format!("({column} - ({column} % {bucket_ms}))")
    }

    /// The tail of an `INSERT` that updates on conflict. `updates` are `(column, expression)`, where
    /// `{new}` and `{old}` stand for the proposed and the existing value.
    pub fn upsert(self, table: &str, conflict: &str, updates: &[(&str, &str)]) -> String {
        let set = updates
            .iter()
            .map(|(col, expr)| {
                let new = match self {
                    Self::Mysql => format!("VALUES({col})"),
                    _ => format!("excluded.{col}"),
                };
                format!("{col} = {}", expr.replace("{new}", &new).replace("{old}", &format!("{table}.{col}")))
            })
            .collect::<Vec<_>>()
            .join(", ");
        match self {
            Self::Mysql => format!(" ON DUPLICATE KEY UPDATE {set}"),
            _ => format!(" ON CONFLICT ({conflict}) DO UPDATE SET {set}"),
        }
    }

    /// The tail of an `INSERT` that ignores duplicates. `any_column` must be part of the key.
    pub fn or_ignore(self, any_column: &str) -> String {
        match self {
            Self::Mysql => format!(" ON DUPLICATE KEY UPDATE {any_column} = {any_column}"),
            _ => " ON CONFLICT DO NOTHING".into(),
        }
    }

    fn adapt(self, sql: &str) -> String {
        if self != Self::Postgres {
            return sql.to_owned();
        }
        let mut out = String::with_capacity(sql.len() + 16);
        let (mut n, mut quoted) = (0, false);
        for c in sql.chars() {
            match c {
                '\'' => {
                    quoted = !quoted;
                    out.push(c);
                }
                '?' if !quoted => {
                    n += 1;
                    out.push_str(&format!("${n}"));
                }
                _ => out.push(c),
            }
        }
        out
    }
}

/// A bound parameter.
#[derive(Debug, Clone, PartialEq)]
pub enum Param {
    Int(Option<i64>),
    Float(Option<f64>),
    Text(Option<String>),
    Blob(Vec<u8>),
}

macro_rules! param_from {
    ($($t:ty => |$v:ident| $e:expr),+ $(,)?) => {
        $(impl From<$t> for Param { fn from($v: $t) -> Self { $e } })+
    };
}
param_from! {
    i64 => |v| Param::Int(Some(v)),
    u32 => |v| Param::Int(Some(v.into())),
    bool => |v| Param::Int(Some(v.into())),
    Option<i64> => |v| Param::Int(v),
    f64 => |v| Param::Float(Some(v)),
    Option<f64> => |v| Param::Float(v),
    String => |v| Param::Text(Some(v)),
    &String => |v| Param::Text(Some(v.clone())),
    &str => |v| Param::Text(Some(v.to_owned())),
    Option<String> => |v| Param::Text(v),
    &Option<String> => |v| Param::Text(v.clone()),
    Option<&str> => |v| Param::Text(v.map(str::to_owned)),
    Vec<u8> => |v| Param::Blob(v),
}

/// Builds a parameter list: `params![id, name, now]`.
#[macro_export]
macro_rules! params {
    ($($v:expr),* $(,)?) => { vec![$($crate::Param::from($v)),*] };
}

/// Serialises a value for a JSON text column.
pub fn json<T: serde::Serialize + ?Sized>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "null".into())
}

/// Cuts text to a column's character limit.
pub fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_owned() } else { s.chars().take(max - 1).chain(['…']).collect() }
}

pub struct Row(AnyRow);

fn column_error(col: &str, e: impl std::fmt::Display) -> Error {
    Error::Internal(format!("column {col}: {e}"))
}

impl Row {
    pub fn text(&self, col: &str) -> Result<String> {
        self.0.try_get(col).map_err(|e| column_error(col, e))
    }
    pub fn opt_text(&self, col: &str) -> Result<Option<String>> {
        self.0.try_get(col).map_err(|e| column_error(col, e))
    }
    pub fn int(&self, col: &str) -> Result<i64> {
        self.0.try_get(col).map_err(|e| column_error(col, e))
    }
    pub fn opt_int(&self, col: &str) -> Result<Option<i64>> {
        self.0.try_get(col).map_err(|e| column_error(col, e))
    }
    pub fn bool(&self, col: &str) -> Result<bool> {
        Ok(self.int(col)? != 0)
    }
    pub fn opt_float(&self, col: &str) -> Result<Option<f64>> {
        self.0.try_get(col).map_err(|e| column_error(col, e))
    }
    pub fn blob(&self, col: &str) -> Result<Vec<u8>> {
        self.0.try_get(col).map_err(|e| column_error(col, e))
    }
    pub fn json<T: DeserializeOwned>(&self, col: &str) -> Result<T> {
        serde_json::from_str(&self.text(col)?).map_err(|e| column_error(col, e))
    }
    /// All columns in order, used by the logical backup.
    fn values(&self) -> Result<Vec<(String, Param)>> {
        self.0
            .columns()
            .iter()
            .map(|c| {
                let i = c.ordinal();
                let err = |e: sqlx::Error| column_error(c.name(), e);
                let raw = self.0.try_get_raw(i).map_err(err)?;
                let kind = raw.type_info().kind();
                let is_null = raw.is_null();
                use sqlx::any::AnyTypeInfoKind as K;
                let p = match kind {
                    _ if is_null => Param::Text(None),
                    K::Real | K::Double => Param::Float(Some(self.0.try_get(i).map_err(err)?)),
                    K::Text => Param::Text(Some(self.0.try_get(i).map_err(err)?)),
                    K::Blob => Param::Blob(self.0.try_get(i).map_err(err)?),
                    _ => Param::Int(Some(self.0.try_get(i).map_err(err)?)),
                };
                Ok((c.name().to_owned(), p))
            })
            .collect()
    }
}

/// Turns driver errors into API errors without leaking connection strings.
fn db_error(e: sqlx::Error) -> Error {
    match &e {
        sqlx::Error::Database(d) if d.is_unique_violation() => Error::Conflict("already exists".into()),
        sqlx::Error::PoolTimedOut | sqlx::Error::PoolClosed | sqlx::Error::Io(_) => {
            tracing::warn!(error = %e, "database unavailable");
            Error::Unavailable("the database is temporarily unavailable".into())
        }
        e if is_contention(e) => {
            tracing::warn!(error = %e, "a transaction lost against a concurrent one");
            Error::Unavailable("something else changed the same data at this moment; try again".into())
        }
        _ => Error::Internal(format!("database: {e}")),
    }
}

/// A deadlock or serialisation failure. The database has undone the work, so it can be repeated.
fn is_contention(e: &sqlx::Error) -> bool {
    let sqlx::Error::Database(d) = e else { return false };
    matches!(d.code().as_deref(), Some("40001" | "40P01")) || d.message().contains("Record has changed since")
}

fn bind(sql: String, params: Vec<Param>) -> Query<'static, Any, AnyArguments> {
    let mut q = sqlx::query(AssertSqlSafe(sql));
    for p in params {
        q = match p {
            Param::Int(v) => q.bind(v),
            Param::Float(v) => q.bind(v),
            // PostgreSQL cannot store NUL characters, and no text needs them.
            Param::Text(Some(v)) if v.contains('\0') => q.bind(Some(v.replace('\0', ""))),
            Param::Text(v) => q.bind(v),
            Param::Blob(v) => q.bind(v),
        };
    }
    q
}

macro_rules! query_methods {
    ($self:ident, $exec:expr) => {
        /// Runs a statement and returns the number of affected rows.
        pub async fn exec(&mut $self, sql: &str, params: Vec<Param>) -> Result<u64> {
            let q = bind($self.dialect.adapt(sql), params);
            Ok(q.execute($exec).await.map_err(db_error)?.rows_affected())
        }

        pub async fn all<T>(&mut $self, sql: &str, params: Vec<Param>, map: impl Fn(&Row) -> Result<T>) -> Result<Vec<T>> {
            let q = bind($self.dialect.adapt(sql), params);
            let rows = q.fetch_all($exec).await.map_err(db_error)?;
            rows.into_iter().map(|r| map(&Row(r))).collect()
        }

        pub async fn opt<T>(&mut $self, sql: &str, params: Vec<Param>, map: impl Fn(&Row) -> Result<T>) -> Result<Option<T>> {
            let q = bind($self.dialect.adapt(sql), params);
            q.fetch_optional($exec).await.map_err(db_error)?.map(|r| map(&Row(r))).transpose()
        }
    };
}

/// Connection pool plus dialect. Cheap to clone.
#[derive(Clone)]
pub struct Db {
    pool: AnyPool,
    dialect: Dialect,
    /// SQLite allows one writer. Queueing here is fair and immediate, whereas its own busy handler
    /// polls with growing sleeps. Do not call `Db::exec` while holding a [`Tx`].
    writer: Option<Arc<Semaphore>>,
}

pub struct Tx {
    tx: sqlx::Transaction<'static, Any>,
    dialect: Dialect,
    _writer: Option<OwnedSemaphorePermit>,
}

impl Tx {
    query_methods!(self, &mut *self.tx);

    pub fn dialect(&self) -> Dialect {
        self.dialect
    }

    pub async fn commit(self) -> Result<()> {
        self.tx.commit().await.map_err(db_error)
    }

    /// Runs statements without parameters or prepared-statement support, e.g. DDL.
    async fn raw(&mut self, sql: String) -> Result<()> {
        self.tx.execute(sqlx::raw_sql(AssertSqlSafe(sql))).await.map(drop).map_err(db_error)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PoolConfig {
    pub max_connections: u32,
    pub acquire_timeout: Duration,
}

impl Default for PoolConfig {
    fn default() -> Self {
        Self { max_connections: 16, acquire_timeout: Duration::from_secs(10) }
    }
}

impl Db {
    /// Connects without changing the schema.
    pub async fn connect(url: &str, config: PoolConfig) -> Result<Self> {
        sqlx::any::install_default_drivers();
        let dialect = Dialect::from_url(url)?;
        let mut url = url.to_owned();
        if dialect == Dialect::Sqlite {
            url = prepare_sqlite(&url)?;
        }
        let options = AnyConnectOptions::from_str(&url)
            .map_err(|_| Error::field("database_url", "is not a valid database URL"))?;
        let memory = url.contains(":memory:") || url.contains("mode=memory");
        let mut pool = AnyPoolOptions::new()
            .max_connections(if memory { 1 } else { config.max_connections })
            .acquire_timeout(config.acquire_timeout)
            .test_before_acquire(dialect != Dialect::Sqlite);
        if memory {
            // An in-memory database disappears with its connection.
            pool = pool.idle_timeout(None).max_lifetime(None).min_connections(1);
        }
        if dialect == Dialect::Sqlite {
            // auto_vacuum only takes effect in a new, empty file and has to come first.
            // WAL lets readers continue while the result writer commits; NORMAL is durable across
            // application crashes and loses at most the last transactions on power failure.
            pool = pool.after_connect(|c, _| {
                Box::pin(async move {
                    c.execute(sqlx::raw_sql(
                        "PRAGMA auto_vacuum = INCREMENTAL; PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA busy_timeout = 15000; \
                         PRAGMA temp_store = MEMORY; PRAGMA cache_size = -16000; PRAGMA journal_size_limit = 67108864;",
                    ))
                    .await
                    .map(drop)
                })
            });
        }
        if dialect == Dialect::Mysql {
            // Like PostgreSQL. The default locks gaps between rows, which invites deadlocks, and lets
            // MariaDB refuse an update after a concurrent one ("Record has changed since last read").
            pool = pool.after_connect(|c, _| {
                Box::pin(async move {
                    c.execute(sqlx::raw_sql("SET SESSION TRANSACTION ISOLATION LEVEL READ COMMITTED"))
                        .await
                        .map(drop)
                })
            });
        }
        let pool = pool.connect_with(options).await.map_err(|e| {
            tracing::error!(error = %e, "cannot connect to the database");
            Error::Unavailable(format!("cannot connect to the {} database: {}", dialect.name(), reason(&e)))
        })?;
        let writer = (dialect == Dialect::Sqlite).then(|| Arc::new(Semaphore::new(1)));
        Ok(Self { pool, dialect, writer })
    }

    async fn write_permit(&self) -> Result<Option<OwnedSemaphorePermit>> {
        let Some(w) = &self.writer else { return Ok(None) };
        match tokio::time::timeout(Duration::from_secs(30), w.clone().acquire_owned()).await {
            Ok(Ok(p)) => Ok(Some(p)),
            _ => Err(Error::Unavailable("the database is busy".into())),
        }
    }

    /// Connects and applies pending migrations.
    pub async fn open(url: &str, config: PoolConfig) -> Result<Self> {
        let db = Self::connect(url, config).await?;
        db.migrate().await?;
        Ok(db)
    }

    pub fn dialect(&self) -> Dialect {
        self.dialect
    }

    pub async fn begin(&self) -> Result<Tx> {
        let writer = self.write_permit().await?;
        let tx = if self.dialect == Dialect::Sqlite {
            // Taking the write lock up front avoids SQLITE_BUSY when a read transaction upgrades.
            self.pool.begin_with("BEGIN IMMEDIATE").await
        } else {
            self.pool.begin().await
        };
        Ok(Tx { tx: tx.map_err(db_error)?, dialect: self.dialect, _writer: writer })
    }

    pub async fn exec(&self, sql: &str, params: Vec<Param>) -> Result<u64> {
        let _writer = self.write_permit().await?;
        let sql = self.dialect.adapt(sql);
        for attempt in 1..5 {
            match bind(sql.clone(), params.clone()).execute(&self.pool).await {
                Err(e) if is_contention(&e) => {
                    tokio::time::sleep(Duration::from_millis(10 * attempt)).await;
                }
                done => return Ok(done.map_err(db_error)?.rows_affected()),
            }
        }
        Ok(bind(sql, params).execute(&self.pool).await.map_err(db_error)?.rows_affected())
    }

    pub async fn all<T>(
        &self,
        sql: &str,
        params: Vec<Param>,
        map: impl Fn(&Row) -> Result<T>,
    ) -> Result<Vec<T>> {
        let q = bind(self.dialect.adapt(sql), params);
        let rows = q.fetch_all(&self.pool).await.map_err(db_error)?;
        rows.into_iter().map(|r| map(&Row(r))).collect()
    }

    pub async fn opt<T>(
        &self,
        sql: &str,
        params: Vec<Param>,
        map: impl Fn(&Row) -> Result<T>,
    ) -> Result<Option<T>> {
        let q = bind(self.dialect.adapt(sql), params);
        q.fetch_optional(&self.pool).await.map_err(db_error)?.map(|r| map(&Row(r))).transpose()
    }

    /// First column `n` as an integer, 0 when there is no row. Alias the expression `AS n`.
    pub async fn count(&self, sql: &str, params: Vec<Param>) -> Result<i64> {
        Ok(self.opt(sql, params, |r| r.opt_int("n")).await?.flatten().unwrap_or(0))
    }

    pub async fn ping(&self) -> Result<()> {
        self.count("SELECT 1 AS n", vec![]).await.map(drop)
    }

    pub async fn version(&self) -> Result<String> {
        let sql = match self.dialect {
            Dialect::Sqlite => "SELECT 'SQLite ' || sqlite_version() AS v",
            Dialect::Postgres => "SELECT split_part(version(), ' on ', 1) AS v",
            Dialect::Mysql => "SELECT CONCAT('MySQL/MariaDB ', VERSION()) AS v",
        };
        Ok(self.opt(sql, vec![], |r| r.text("v")).await?.unwrap_or_default())
    }

    pub async fn size_bytes(&self) -> Result<i64> {
        let sql = match self.dialect {
            Dialect::Sqlite => {
                "SELECT page_count * page_size AS n FROM pragma_page_count(), pragma_page_size()"
            }
            Dialect::Postgres => "SELECT pg_database_size(current_database()) AS n",
            Dialect::Mysql => {
                "SELECT CAST(COALESCE(SUM(data_length + index_length), 0) AS SIGNED) AS n \
                 FROM information_schema.tables WHERE table_schema = DATABASE()"
            }
        };
        self.count(sql, vec![]).await
    }

    /// Lets the engine refresh statistics and reclaim space after large deletions.
    pub async fn optimise(&self) -> Result<()> {
        if self.dialect == Dialect::Sqlite {
            self.exec("PRAGMA optimize", vec![]).await?;
            // Returns freed pages to the file system in steps, so that writers never wait long.
            for _ in 0..50 {
                let free =
                    self.count("SELECT freelist_count AS n FROM pragma_freelist_count()", vec![]).await?;
                if free < 2000 {
                    break;
                }
                self.exec("PRAGMA incremental_vacuum(2000)", vec![]).await?;
            }
        }
        Ok(())
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }
}

/// Creates the parent directory and asks SQLite to create the file.
fn prepare_sqlite(url: &str) -> Result<String> {
    let path = url.trim_start_matches("sqlite:").trim_start_matches("//");
    let (file, query) = path.split_once('?').unwrap_or((path, ""));
    if file.contains(":memory:") || query.contains("mode=memory") {
        return Ok("sqlite::memory:".into());
    }
    if file.is_empty() {
        return Err(Error::field("database_url", "is missing the SQLite file path"));
    }
    if let Some(dir) = std::path::Path::new(file).parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)
            .map_err(|e| Error::Unavailable(format!("cannot create {}: {e}", dir.display())))?;
    }
    let query = if query.contains("mode=") { query.to_owned() } else { format!("{query}&mode=rwc") };
    // The opaque form accepts Windows drive letters, which the authority form does not.
    let file = file.replace('\\', "/").replace('%', "%25").replace(' ', "%20").replace('#', "%23");
    Ok(format!("sqlite:{file}?{}", query.trim_start_matches('&')))
}

/// Connection failure text that is useful and free of credentials.
fn reason(e: &sqlx::Error) -> String {
    match e {
        sqlx::Error::Io(e) => e.to_string(),
        sqlx::Error::Database(d) => d.message().to_owned(),
        sqlx::Error::PoolTimedOut => "timed out".into(),
        sqlx::Error::Tls(e) => format!("TLS: {e}"),
        _ => "the server rejected the connection".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_are_numbered_outside_quotes() {
        assert_eq!(Dialect::Postgres.adapt("a = ? AND b = '?' AND c = ?"), "a = $1 AND b = '?' AND c = $2");
        assert_eq!(Dialect::Sqlite.adapt("a = ?"), "a = ?");
    }

    #[test]
    fn dialects() {
        assert!(Dialect::from_url("redis://x").is_err());
        assert_eq!(Dialect::from_url("mariadb://x").unwrap(), Dialect::Mysql);
        assert_eq!(
            Dialect::Sqlite.upsert("t", "id", &[("n", "{old} + {new}")]),
            " ON CONFLICT (id) DO UPDATE SET n = t.n + excluded.n"
        );
        assert_eq!(
            Dialect::Mysql.upsert("t", "id", &[("n", "{old} + {new}")]),
            " ON DUPLICATE KEY UPDATE n = t.n + VALUES(n)"
        );
    }

    #[test]
    fn clipping_respects_characters() {
        assert_eq!(clip("héllo", 5), "héllo");
        assert_eq!(clip("héllos", 5), "héll…");
    }
}
