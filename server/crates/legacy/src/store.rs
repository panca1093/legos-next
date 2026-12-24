use std::time::Duration;

use laravel::config::database::{ConnectionConfig, Database};
use laravel::db::{self, sqlx};
use serde_json::{Value, json};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqliteSynchronous};
use sqlx::{Sqlite, SqliteConnection};

use crate::http::{Error, Result};
use crate::node::Config;

pub async fn connection() -> Result<sqlx::pool::PoolConnection<Sqlite>> {
    Ok(db::default_connection_for::<Sqlite>()?.acquire().await?)
}

pub fn configure(data: &std::path::Path) -> Database {
    let options = SqliteConnectOptions::new()
        .filename(data.join("legos-rs.db"))
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5));
    let mut db = Database {
        default: "sqlite".into(),
        ..Default::default()
    };
    db.add_connection("sqlite", ConnectionConfig::sqlite(options));
    db
}

pub async fn migrate(config: &Config) -> Result<()> {
    let mut db = connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query("CREATE TABLE IF NOT EXISTS schema_migrations (version INTEGER PRIMARY KEY)")
        .execute(&mut *tx)
        .await?;
    for (version, migration) in [
        (
            1,
            include_str!("../../../database/migrations/0001_workspace.sql"),
        ),
        (
            2,
            include_str!("../../../database/migrations/0002_mcp_skills_routines.sql"),
        ),
        (
            3,
            include_str!("../../../database/migrations/0003_observability.sql"),
        ),
        (
            4,
            include_str!("../../../database/migrations/0004_packets.sql"),
        ),
        (
            5,
            include_str!("../../../database/migrations/0005_pair_requests.sql"),
        ),
        (
            6,
            include_str!("../../../database/migrations/0006_pair_request_peer.sql"),
        ),
        (
            7,
            include_str!("../../../database/migrations/0007_harness_sync.sql"),
        ),
        (
            8,
            include_str!("../../../database/migrations/0008_capability_scope.sql"),
        ),
        (
            9,
            include_str!("../../../database/migrations/0009_harness_ledger.sql"),
        ),
        (
            10,
            include_str!("../../../database/migrations/0010_external_sessions.sql"),
        ),
        (
            11,
            include_str!("../../../database/migrations/0011_import_baselines.sql"),
        ),
    ] {
        let applied = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM schema_migrations WHERE version = ?)",
        )
        .bind(version)
        .fetch_one(&mut *tx)
        .await?;
        if !applied {
            sqlx::raw_sql(migration).execute(&mut *tx).await?;
            sqlx::query("INSERT INTO schema_migrations VALUES (?)")
                .bind(version)
                .execute(&mut *tx)
                .await?;
        }
    }
    sqlx::query("INSERT OR IGNORE INTO settings VALUES ('node_id', ?)")
        .bind(id("nod"))
        .execute(&mut *tx)
        .await?;
    crate::identity::migrate(&mut tx, &config.data).await?;
    crate::mcp::migrate(&mut tx).await?;
    sqlx::query("DELETE FROM events WHERE at < unixepoch() - 604800")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    std::fs::set_permissions(
        config.data.join("legos-rs.db"),
        std::os::unix::fs::PermissionsExt::from_mode(0o600),
    )?;
    Ok(())
}

pub fn id(prefix: &str) -> String {
    format!("{prefix}_{}", ulid::Ulid::new())
}

pub fn now() -> String {
    time(0)
}

pub fn time(offset_seconds: i64) -> String {
    (chrono::Utc::now() + chrono::Duration::seconds(offset_seconds))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn parse(data: &str) -> Result<Value> {
    Ok(serde_json::from_str(data)?)
}

pub async fn get(db: &mut SqliteConnection, kind: &str, id: &str) -> Result<(Value, i64)> {
    let (data, version): (String, i64) =
        sqlx::query_as("SELECT data, version FROM entities WHERE id = ? AND kind = ?")
            .bind(id)
            .bind(kind)
            .fetch_optional(db)
            .await?
            .ok_or_else(Error::not_found)?;
    Ok((parse(&data)?, version))
}

pub async fn list(
    db: &mut SqliteConnection,
    kind: &str,
    parent: Option<&str>,
) -> Result<Vec<Value>> {
    let records: Vec<String> = sqlx::query_scalar(
        "SELECT data FROM entities WHERE kind = ? AND (? IS NULL OR parent = ?) ORDER BY id",
    )
    .bind(kind)
    .bind(parent)
    .bind(parent)
    .fetch_all(db)
    .await?;
    records.iter().map(|data| parse(data)).collect()
}

pub async fn add(db: &mut SqliteConnection, kind: &str, parent: &str, data: &Value) -> Result<()> {
    sqlx::query("INSERT INTO entities(id, kind, parent, data) VALUES (?, ?, ?, ?)")
        .bind(data["id"].as_str())
        .bind(kind)
        .bind(parent)
        .bind(data.to_string())
        .execute(db)
        .await?;
    Ok(())
}

pub async fn save(db: &mut SqliteConnection, data: &Value) -> Result<()> {
    sqlx::query("UPDATE entities SET data = ?, version = version + 1 WHERE id = ?")
        .bind(data.to_string())
        .bind(data["id"].as_str())
        .execute(db)
        .await?;
    Ok(())
}

pub fn field<'a>(data: &'a Value, key: &str) -> &'a str {
    data[key].as_str().unwrap_or_default()
}

pub fn items(items: Vec<Value>) -> Value {
    json!({"items":items,"next_cursor":null})
}

pub async fn head(db: &mut SqliteConnection) -> Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT coalesce((SELECT seq FROM sqlite_sequence WHERE name = 'events'), 0)",
    )
    .fetch_one(db)
    .await?)
}

use sqlx::Connection;

pub async fn record_activity(
    db: &mut SqliteConnection,
    space_id: &str,
    actor: &str,
    action: &str,
    entity: &str,
    entity_id: &str,
    data: Option<&Value>,
) -> Result<()> {
    let encoded = data.map(ToString::to_string);
    sqlx::query(
        "INSERT INTO activity(id, space_id, actor, action, entity, entity_id, at, data)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(id("act"))
    .bind(space_id)
    .bind(actor)
    .bind(action)
    .bind(entity)
    .bind(entity_id)
    .bind(now())
    .bind(encoded)
    .execute(db)
    .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn save_run(
    db: &mut SqliteConnection,
    issue_id: Option<&str>,
    session_id: Option<&str>,
    agent_id: &str,
    wake_reason: &str,
    engine: &str,
    stop_reason: Option<&str>,
    usage: Option<&Value>,
    skills: &[Value],
    elapsed_ms: i64,
) -> Result<String> {
    let run_id = id("run");
    let now = now();
    let state = match stop_reason {
        Some("end_turn") => "ended",
        Some("cancelled") => "cancelled",
        _ => "failed",
    };
    let parent = issue_id.or(session_id).unwrap_or(agent_id);
    let record = json!({
        "id": run_id,
        "issue_id": issue_id,
        "goal_id": Value::Null,
        "space_id": Value::Null,
        "session_id": session_id,
        "agent_id": agent_id,
        "state": state,
        "wake_reason": wake_reason,
        "engine": engine,
        "stop_reason": stop_reason,
        "usage": usage.cloned().unwrap_or(Value::Null),
        "skills": skills,
        "elapsed_ms": elapsed_ms,
        "started_at": now,
        "created_at": now,
    });
    add(db, "run", parent, &record).await?;
    Ok(run_id)
}

pub async fn recover() -> Result<()> {
    let mut db = connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query("UPDATE entities SET data = json_set(data, '$.state', 'resolved', '$.outcome', 'cancelled') WHERE kind = 'permission' AND json_extract(data, '$.state') = 'pending'").execute(&mut *tx).await?;
    sqlx::query("UPDATE messages SET data = json_set(data, '$.state', 'cancelled') WHERE json_extract(data, '$.state') IN ('streaming','queued')")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

// Runs a test body inside an application context with a fresh migrated database.
#[cfg(test)]
pub async fn in_app<F: std::future::Future<Output = ()>>(body: impl FnOnce() -> F) {
    use laravel::prelude::Application;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let config = Config {
        data: path.clone(),
        port: 0,
        bind: "loopback".into(),
        addr: None,
        allowed_hosts: vec![],
        web_dir: None,
        name: None,
        kind: None,
        terminal: crate::node::Terminal { enabled: false },
        detected: vec![],
    };
    crate::vecmem::register();
    let app = Application::configure()
        .with_config(move |config, _| config.database = configure(&path))
        .try_create()
        .unwrap();
    app.boot().await.unwrap();
    app.scope(async || {
        migrate(&config).await.unwrap();
        body().await
    })
    .await;
}

#[cfg(test)]
mod recover_tests {
    use super::*;

    #[tokio::test]
    async fn recover_cancels_streaming_and_queued_messages() {
        in_app(async || {
            let mut db = connection().await.unwrap();
            add(&mut db, "session", "", &json!({"id": "ses_r"}))
                .await
                .unwrap();
            for (id, state) in [
                ("msg_s", "streaming"),
                ("msg_q", "queued"),
                ("msg_c", "completed"),
            ] {
                sqlx::query("INSERT INTO messages(id,chat_id,data) VALUES (?,?,?)")
                    .bind(id)
                    .bind("ses_r")
                    .bind(json!({"id": id, "state": state}).to_string())
                    .execute(&mut *db)
                    .await
                    .unwrap();
            }
            recover().await.unwrap();
            let rows: Vec<(String, String)> = sqlx::query_as(
                "SELECT id, json_extract(data,'$.state') FROM messages ORDER BY seq",
            )
            .fetch_all(&mut *db)
            .await
            .unwrap();
            assert_eq!(
                rows,
                vec![
                    ("msg_s".into(), "cancelled".into()),
                    ("msg_q".into(), "cancelled".into()),
                    ("msg_c".into(), "completed".into())
                ]
            );
        })
        .await;
    }
}
