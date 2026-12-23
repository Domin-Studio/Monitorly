//! Runs against SQLite by default. CI repeats it with MONITORLY_TEST_DATABASE_URL pointing at
//! PostgreSQL, MySQL and MariaDB; that database must be disposable.

use monitorly_core::{Error, new_id, now_ms};
use monitorly_db::{Db, Dialect, PoolConfig, params};

async fn database() -> (Db, Option<tempfile::TempDir>) {
    match std::env::var("MONITORLY_TEST_DATABASE_URL") {
        Ok(url) => (Db::open(&url, PoolConfig::default()).await.unwrap(), None),
        Err(_) => {
            let dir = tempfile::tempdir().unwrap();
            let url = format!("sqlite://{}/nested/test.db", dir.path().display());
            (Db::open(&url, PoolConfig::default()).await.unwrap(), Some(dir))
        }
    }
}

#[tokio::test]
async fn types_upserts_and_constraints() {
    let (db, _dir) = database().await;
    db.migrate().await.unwrap(); // idempotent
    db.ping().await.unwrap();
    assert!(!db.version().await.unwrap().is_empty());
    assert!(db.size_bytes().await.unwrap() > 0);

    let id = new_id("org");
    let insert = "INSERT INTO orgs (id, name, slug, settings, created_at) VALUES (?, ?, ?, ?, ?)";
    db.exec(insert, params![&id, "Zażółć 🚀", &id, "{\"a\":1}", now_ms()]).await.unwrap();
    let dup = db.exec(insert, params![new_id("org"), "x", &id, "{}", 1i64]).await;
    assert!(matches!(dup, Err(Error::Conflict(_))), "{dup:?}");
    let (name, a) = db
        .opt("SELECT name, settings FROM orgs WHERE id = ?", params![&id], |r| {
            Ok((r.text("name")?, r.json::<serde_json::Value>("settings")?))
        })
        .await
        .unwrap()
        .unwrap();
    assert_eq!((name.as_str(), a["a"].as_i64()), ("Zażółć 🚀", Some(1)));

    // Nullable columns of every type, and a blob.
    let ast = new_id("ast");
    let blob: Vec<u8> = (0..=255).collect();
    db.exec(
        "INSERT INTO assets (id, org_id, name, content_type, size, data, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
        params![&ast, &id, "x", "image/png", 256i64, blob.clone(), 1i64],
    )
    .await
    .unwrap();
    assert_eq!(
        db.opt("SELECT data FROM assets WHERE id = ?", params![&ast], |r| r.blob("data")).await.unwrap(),
        Some(blob)
    );

    let d = db.dialect();
    let mon = new_id("mon");
    for (ms, failures) in [(Some(10.5), 0i64), (None, 1), (Some(30.0), 0)] {
        let sql = format!(
            "INSERT INTO rollups (monitor_id, bucket_secs, at, location, checks, failures, measured, sum_ms, min_ms, max_ms) \
             VALUES (?, 3600, 0, 'server', 1, ?, ?, ?, ?, ?){}",
            d.upsert(
                "rollups",
                "monitor_id, bucket_secs, at, location",
                &[
                    ("checks", "{old} + {new}"),
                    ("failures", "{old} + {new}"),
                    ("measured", "{old} + {new}"),
                    ("sum_ms", "{old} + {new}"),
                    ("min_ms", "CASE WHEN {old} IS NULL OR {new} < {old} THEN {new} ELSE {old} END"),
                ]
            )
        );
        db.exec(&sql, params![&mon, failures, i64::from(ms.is_some()), ms.unwrap_or(0.0), ms, ms])
            .await
            .unwrap();
    }
    let sql = format!(
        "SELECT {} AS checks, {} AS failures, SUM(sum_ms) AS total, MIN(min_ms) AS low FROM rollups WHERE monitor_id = ?",
        d.int("SUM(checks)"),
        d.int("SUM(failures)")
    );
    let row = db
        .opt(&sql, params![&mon], |r| {
            Ok((r.int("checks")?, r.int("failures")?, r.opt_float("total")?, r.opt_float("low")?))
        })
        .await
        .unwrap();
    assert_eq!(row, Some((3, 1, Some(40.5), Some(10.5))));

    // Duplicates are ignored without an error.
    let ignore = format!(
        "INSERT INTO check_results (monitor_id, at, location, status, latency_ms, failure, message, details) \
         VALUES (?, 5, 'server', 0, ?, ?, '', '{{}}'){}",
        d.or_ignore("monitor_id")
    );
    for _ in 0..2 {
        db.exec(&ignore, params![&mon, None::<f64>, None::<String>]).await.unwrap();
    }
    assert_eq!(
        db.count("SELECT COUNT(*) AS n FROM check_results WHERE monitor_id = ?", params![&mon])
            .await
            .unwrap(),
        1
    );

    // Dropping a transaction rolls it back.
    {
        let mut tx = db.begin().await.unwrap();
        tx.exec("DELETE FROM orgs WHERE id = ?", params![&id]).await.unwrap();
    }
    assert_eq!(db.count("SELECT COUNT(*) AS n FROM orgs WHERE id = ?", params![&id]).await.unwrap(), 1);
}

#[tokio::test]
async fn backup_restores_into_another_database() {
    let dir = tempfile::tempdir().unwrap();
    let source =
        Db::open(&format!("sqlite://{}/a.db", dir.path().display()), PoolConfig::default()).await.unwrap();
    for i in 0..2500i64 {
        source
            .exec(
                "INSERT INTO agent_metrics (agent_id, at, metrics) VALUES (?, ?, '{}')",
                params![format!("agt_{}", i % 2), i],
            )
            .await
            .unwrap();
    }
    source
        .exec(
            "INSERT INTO assets (id, org_id, name, content_type, size, data, created_at) VALUES ('ast', 'o', 'n', 'c', 1, ?, 1)",
            params![vec![0u8, 255]],
        )
        .await
        .unwrap();
    let mut file = Vec::new();
    let rows = source.backup(&mut file, true).await.unwrap();
    assert_eq!(rows, 2501);

    let (target, _dir) = database().await;
    if target.dialect() != Dialect::Sqlite {
        for t in ["assets", "agent_metrics"] {
            target.exec(&format!("DELETE FROM {t}"), vec![]).await.unwrap();
        }
    }
    let truncated = &file[..file.len() / 2];
    let cut = truncated.iter().rposition(|b| *b == b'\n').unwrap() + 1;
    assert!(target.restore(&truncated[..cut]).await.is_err());
    assert_eq!(target.count("SELECT COUNT(*) AS n FROM agent_metrics", vec![]).await.unwrap(), 0);
    assert_eq!(target.restore(&file[..]).await.unwrap(), rows);
    assert_eq!(target.count("SELECT COUNT(*) AS n FROM agent_metrics", vec![]).await.unwrap(), 2500);

    let mut small = Vec::new();
    assert_eq!(source.backup(&mut small, false).await.unwrap(), 1);
}

#[tokio::test]
async fn concurrent_writers_do_not_fail() {
    let (db, _dir) = database().await;
    let tasks: Vec<_> = (0..20)
        .map(|_| {
            let db = db.clone();
            tokio::spawn(async move {
                for _ in 0..10 {
                    let mut tx = db.begin().await.unwrap();
                    let id = new_id("aud");
                    tx.exec(
                        "INSERT INTO audit_log (id, at, actor, action, target, ip, details) VALUES (?, 1, 'a', 'concurrency', '', '', '{}')",
                        params![&id],
                    )
                    .await
                    .unwrap();
                    tx.commit().await.unwrap();
                }
            })
        })
        .collect();
    for t in tasks {
        t.await.unwrap();
    }
    assert_eq!(
        db.count("SELECT COUNT(*) AS n FROM audit_log WHERE action = 'concurrency'", vec![]).await.unwrap()
            % 200,
        0
    );
}

#[tokio::test]
async fn unreachable_database_is_reported_without_credentials() {
    let e = Db::connect(
        "postgres://user:hunter2@127.0.0.1:1/x",
        PoolConfig { max_connections: 1, acquire_timeout: std::time::Duration::from_secs(3) },
    )
    .await
    .err()
    .unwrap()
    .to_string();
    assert!(!e.contains("hunter2"), "{e}");
}

#[tokio::test]
async fn sqlite_gives_space_back() {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}/test.db", dir.path().display());
    let db = Db::open(&url, PoolConfig::default()).await.unwrap();
    db.migrate().await.unwrap();
    let blob = "x".repeat(20_000_000);
    db.exec("INSERT INTO settings (name, value) VALUES ('big', ?)", params![&blob]).await.unwrap();
    let full = db.size_bytes().await.unwrap();
    db.exec("DELETE FROM settings WHERE name = 'big'", vec![]).await.unwrap();
    db.optimise().await.unwrap();
    let left = db.size_bytes().await.unwrap();
    assert!(full > 20_000_000 && left < full / 2, "{full} -> {left}");
}

/// A row that somebody else changed after this transaction began can still be changed.
#[tokio::test]
async fn transactions_see_changes_made_meanwhile() {
    let (db, _dir) = database().await;
    if db.dialect() == Dialect::Sqlite {
        return; // One writer at a time.
    }
    let id = new_id("org");
    let insert = "INSERT INTO orgs (id, name, slug, settings, created_at) VALUES (?, 'a', ?, '{}', 1)";
    db.exec(insert, params![&id, &id]).await.unwrap();
    let mut tx = db.begin().await.unwrap();
    let name = "SELECT name FROM orgs WHERE id = ?";
    tx.opt(name, params![&id], |r| r.text("name")).await.unwrap();
    db.exec("UPDATE orgs SET name = 'b' WHERE id = ?", params![&id]).await.unwrap();
    tx.exec("UPDATE orgs SET slug = ? WHERE id = ?", params![new_id("org"), &id]).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(db.opt(name, params![&id], |r| r.text("name")).await.unwrap().unwrap(), "b");
}
