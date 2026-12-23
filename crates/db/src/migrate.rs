//! Schema migrations.
//!
//! Applied migrations are recorded with a checksum. A changed or unknown migration stops the server
//! instead of guessing: it means the database belongs to a different or newer build.

use monitorly_core::{Error, Result, now_ms};
use sha2::{Digest, Sha256};

use crate::{Db, Dialect, params};

const MIGRATIONS: &[(i64, &str, &str)] = &[(1, "initial", include_str!("../migrations/0001_initial.sql"))];

/// Newest migration known to this build.
pub const LATEST: i64 = MIGRATIONS[MIGRATIONS.len() - 1].0;

fn render(sql: &str, dialect: Dialect) -> Vec<String> {
    let (text, blob, double, rowid, engine) = match dialect {
        Dialect::Sqlite => ("TEXT", "BLOB", "REAL", " WITHOUT ROWID", ""),
        Dialect::Postgres => ("TEXT", "BYTEA", "DOUBLE PRECISION", "", ""),
        Dialect::Mysql => (
            "LONGTEXT",
            "LONGBLOB",
            "DOUBLE",
            "",
            " ENGINE=InnoDB DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_bin",
        ),
    };
    let sql: String =
        sql.lines().filter(|l| !l.trim_start().starts_with("--")).collect::<Vec<_>>().join("\n");
    sql.replace("{{TEXT}}", text)
        .replace("{{BLOB}}", blob)
        .replace("{{DOUBLE}}", double)
        .replace("{{ROWID}}", rowid)
        .replace("{{ENGINE}}", engine)
        .split(';')
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Line endings must not affect the checksum of a checkout on Windows.
fn checksum(sql: &str) -> String {
    hex::encode(Sha256::digest(sql.replace('\r', "").as_bytes()))
}

impl Db {
    pub async fn migrate(&self) -> Result<()> {
        self.exec(
            "CREATE TABLE IF NOT EXISTS schema_migrations (version BIGINT NOT NULL PRIMARY KEY, \
             name VARCHAR(80) NOT NULL, checksum VARCHAR(64) NOT NULL, applied_at BIGINT NOT NULL)",
            vec![],
        )
        .await?;
        let applied = self
            .all("SELECT version, checksum FROM schema_migrations ORDER BY version", vec![], |r| {
                Ok((r.int("version")?, r.text("checksum")?))
            })
            .await?;
        for (version, sum) in &applied {
            match MIGRATIONS.iter().find(|m| m.0 == *version) {
                None => {
                    return Err(Error::Conflict(format!(
                        "the database was created by a newer Monitorly version (migration {version}); upgrade the server"
                    )));
                }
                Some(m) if checksum(m.2) != *sum => {
                    return Err(Error::Conflict(format!(
                        "migration {version} differs from the one that was applied; restore a matching build or backup"
                    )));
                }
                _ => {}
            }
        }
        for (version, name, sql) in MIGRATIONS.iter().filter(|m| !applied.iter().any(|a| a.0 == m.0)) {
            tracing::info!(version, name, "applying database migration");
            // PostgreSQL and SQLite roll back failed DDL. MySQL commits it implicitly, which is why
            // the upgrade guide asks for a backup first.
            let mut tx = self.begin().await?;
            if self.dialect == Dialect::Postgres {
                // Serialises concurrent starts of several instances.
                tx.raw("LOCK TABLE schema_migrations IN EXCLUSIVE MODE".into()).await?;
                let done = tx
                    .opt("SELECT version FROM schema_migrations WHERE version = ?", params![*version], |r| {
                        r.int("version")
                    })
                    .await?;
                if done.is_some() {
                    continue;
                }
            }
            for statement in render(sql, self.dialect) {
                tx.raw(statement).await.map_err(|e| Error::Internal(format!("migration {version}: {e}")))?;
            }
            tx.exec(
                "INSERT INTO schema_migrations (version, name, checksum, applied_at) VALUES (?, ?, ?, ?)",
                params![*version, *name, checksum(sql), now_ms()],
            )
            .await?;
            tx.commit().await?;
        }
        Ok(())
    }

    /// Table names in creation order.
    pub(crate) fn tables() -> Vec<&'static str> {
        MIGRATIONS
            .iter()
            .flat_map(|m| m.2.lines())
            .filter_map(|l| l.strip_prefix("CREATE TABLE "))
            .filter_map(|l| l.split_whitespace().next())
            .collect()
    }
}
