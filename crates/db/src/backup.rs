//! Logical backup: gzip-free JSON lines, one object per row, independent of the database engine.
//! The same file moves an installation from SQLite to PostgreSQL or MySQL.

use std::io::{BufRead, Write};

use base64::{Engine, engine::general_purpose::STANDARD as B64};
use monitorly_core::{Error, Result, now_ms};
use serde_json::{Map, Value, json};

use crate::{Db, LATEST_MIGRATION, Param, params};

const FORMAT: i64 = 1;
/// Can be rebuilt or expired, so `include_history = false` skips them.
const HISTORY: &[&str] = &["check_results", "agent_metrics", "events", "plugin_logs"];

fn io(e: std::io::Error) -> Error {
    Error::Internal(format!("backup file: {e}"))
}

impl Db {
    /// Writes every table. Secrets stay encrypted, so the master key must be backed up separately.
    /// Returns the number of rows.
    pub async fn backup(&self, out: &mut impl Write, include_history: bool) -> Result<u64> {
        let header = json!({
            "format": FORMAT, "schema": LATEST_MIGRATION, "created_at": now_ms(), "history": include_history,
        });
        writeln!(out, "{header}").map_err(io)?;
        let mut rows = 0;
        for table in Db::tables() {
            if !include_history && HISTORY.contains(&table) {
                continue;
            }
            let keys = self.key_columns(table);
            let order = keys.join(", ");
            let mut last: Option<Vec<Param>> = None;
            loop {
                // Keyset pagination keeps memory flat for tables with millions of rows.
                let (filter, args) = match &last {
                    None => (String::new(), vec![]),
                    Some(k) => keyset(&keys, k),
                };
                let page = self
                    .all(&format!("SELECT * FROM {table}{filter} ORDER BY {order} LIMIT 1000"), args, |r| {
                        r.values()
                    })
                    .await?;
                let Some(tail) = page.last() else { break };
                last = Some(
                    keys.iter()
                        .filter_map(|k| tail.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()))
                        .collect(),
                );
                let full = page.len() == 1000;
                for row in page {
                    let mut o = Map::new();
                    for (name, v) in row {
                        o.insert(
                            name,
                            match v {
                                Param::Int(v) => v.into(),
                                Param::Float(v) => v.into(),
                                Param::Text(v) => v.into(),
                                Param::Blob(v) => json!({ "$blob": B64.encode(v) }),
                            },
                        );
                    }
                    writeln!(out, "{}", json!({ "t": table, "r": o })).map_err(io)?;
                    rows += 1;
                }
                if !full {
                    break;
                }
            }
        }
        writeln!(out, "{}", json!({ "end": rows })).map_err(io)?;
        out.flush().map_err(io)?;
        Ok(rows)
    }

    /// Restores into an empty, migrated database. Everything happens in one transaction.
    pub async fn restore(&self, input: impl BufRead) -> Result<u64> {
        if self.count("SELECT COUNT(*) AS n FROM users", vec![]).await? > 0 {
            return Err(Error::Conflict(
                "the target database is not empty; restore into a new database".into(),
            ));
        }
        let mut lines = input.lines();
        let bad = |m: &str| Error::invalid(format!("not a valid Monitorly backup: {m}"));
        let header: Value =
            serde_json::from_str(&lines.next().ok_or_else(|| bad("empty file"))?.map_err(io)?)
                .map_err(|_| bad("unreadable header"))?;
        if header["format"] != FORMAT {
            return Err(bad("unknown format"));
        }
        if header["schema"].as_i64().unwrap_or(i64::MAX) > LATEST_MIGRATION {
            return Err(Error::Conflict("the backup comes from a newer Monitorly version".into()));
        }
        let tables = Db::tables();
        let mut tx = self.begin().await?;
        let (mut rows, mut complete) = (0u64, false);
        for line in lines {
            let v: Value = serde_json::from_str(&line.map_err(io)?).map_err(|_| bad("unreadable row"))?;
            if let Some(n) = v["end"].as_u64() {
                complete = n == rows;
                break;
            }
            let table = v["t"].as_str().and_then(|t| tables.iter().find(|x| **x == t));
            let (Some(table), Some(row)) = (table, v["r"].as_object()) else {
                return Err(bad("unknown table"));
            };
            if !row.keys().all(|k| k.chars().all(|c| c.is_ascii_lowercase() || c == '_')) {
                return Err(bad("invalid column name"));
            }
            // NULLs are omitted: the column default is NULL and a typed NULL would need the schema.
            let present: Vec<_> = row.iter().filter(|(_, v)| !v.is_null()).collect();
            let args = present.iter().map(|(_, v)| from_json(v)).collect::<Option<Vec<_>>>();
            let args = args.ok_or_else(|| bad("unsupported value"))?;
            let columns = present.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>().join(", ");
            let marks = vec!["?"; present.len()].join(", ");
            tx.exec(&format!("INSERT INTO {table} ({columns}) VALUES ({marks})"), args).await?;
            rows += 1;
        }
        if !complete {
            return Err(bad("the file is truncated"));
        }
        tx.commit().await?;
        Ok(rows)
    }

    /// Consistent copy of a SQLite database file while the server is running.
    pub async fn snapshot_sqlite(&self, path: &str) -> Result<()> {
        self.exec("VACUUM INTO ?", params![path]).await.map(drop)
    }

    fn key_columns(&self, table: &str) -> Vec<&'static str> {
        match table {
            "settings" => vec!["name"],
            "recovery_codes" => vec!["user_id", "code_hash"],
            "user_links" => vec!["token_hash"],
            "members" => vec!["org_id", "user_id"],
            "location_states" => vec!["monitor_id", "location"],
            "check_results" => vec!["monitor_id", "at", "location"],
            "rollups" => vec!["monitor_id", "bucket_secs", "at", "location"],
            "agent_metrics" => vec!["agent_id", "at"],
            "status_page_versions" => vec!["page_id", "version"],
            "provider_subscriptions" => vec!["org_id", "provider_id"],
            "provider_state" => vec!["provider_id"],
            "plugin_storage" => vec!["plugin_id", "name"],
            _ => vec!["id"],
        }
    }
}

/// `(a > ?) OR (a = ? AND b > ?) ...`, which every engine supports, unlike row comparison.
fn keyset(keys: &[&str], values: &[Param]) -> (String, Vec<Param>) {
    let (mut parts, mut args) = (Vec::new(), Vec::new());
    for i in 0..keys.len() {
        let mut p: Vec<String> = keys[..i].iter().map(|k| format!("{k} = ?")).collect();
        p.push(format!("{} > ?", keys[i]));
        parts.push(format!("({})", p.join(" AND ")));
        args.extend_from_slice(&values[..=i]);
    }
    (format!(" WHERE {}", parts.join(" OR ")), args)
}

fn from_json(v: &Value) -> Option<Param> {
    Some(match v {
        Value::Number(n) if n.is_f64() => Param::Float(n.as_f64()),
        Value::Number(n) => Param::Int(Some(n.as_i64()?)),
        Value::String(s) => Param::Text(Some(s.clone())),
        Value::Object(o) => Param::Blob(B64.decode(o.get("$blob")?.as_str()?).ok()?),
        _ => return None,
    })
}
