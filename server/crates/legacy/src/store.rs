use std::time::Duration;

use laravel::config::database::{ConnectionConfig, Database};
use laravel::db::{self, sqlx};
use serde_json::{Value, json};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqliteSynchronous};
use sqlx::{Sqlite, SqliteConnection};

use crate::http::Result;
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
    schema::migrate(&mut tx).await?;
    crate::agents::migrate(&mut tx, &config.data).await?;
    crate::mcp::migrate(&mut tx).await?;
    schema::prune_events(&mut tx).await?;
    tx.commit().await?;
    std::fs::set_permissions(
        config.data.join("legos-rs.db"),
        std::os::unix::fs::PermissionsExt::from_mode(0o600),
    )?;
    Ok(())
}

#[cfg(test)]
pub use infrastructure::db::time;
pub use infrastructure::db::{add, get, head, list, new_id as id, now, save};
use infrastructure::schema;

pub fn parse(data: &str) -> Result<Value> {
    Ok(serde_json::from_str(data)?)
}

pub use api::http::field;

use sqlx::Connection;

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
    schema::recover(&mut tx).await?;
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
