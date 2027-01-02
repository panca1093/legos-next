//! Turns whose engine outlives the server: what the next server needs to go on with them.

use std::collections::HashSet;
use std::path::Path;

use domain::Result;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use serde_json::Value;

use super::listen::{Progress, RunStats};
use crate::db::{connection, internal};

pub struct Begun {
    pub data: Value,
    pub message: Value,
    pub run_created_at: String,
    pub heard: u64,
    pub stats: RunStats,
}

impl Begun {
    /// Tools that worked when the message was saved. While one does, the engine may be silent.
    pub fn active_tools(&self) -> HashSet<String> {
        let parts = self.message["parts"].as_array().into_iter().flatten();
        let ended = ["completed", "failed", "cancelled", "error"];
        parts
            .filter(|part| part["type"] == "tool")
            .filter(|part| !part["status"].as_str().is_some_and(|s| ended.contains(&s)))
            .filter_map(|part| part["tool_call_id"].as_str().map(str::to_owned))
            .collect()
    }
}

/// Before the engine hears its task. Atomically hands a reserved task report to `running_turns`.
pub async fn begin(message: &str, data: &Value, at: &Progress) -> Result<()> {
    let mut db = connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await.map_err(internal)?;
    sqlx::query(
        "INSERT OR REPLACE INTO running_turns (message_id,data,heard,stats) VALUES (?,?,?,?)",
    )
    .bind(message)
    .bind(data.to_string())
    .bind(at.heard as i64)
    .bind(&at.stats)
    .execute(&mut *tx)
    .await
    .map_err(internal)?;
    if let (Some(chat), Some(run)) = (
        data["chat"]["id"].as_str(),
        data["chat"]["report_run"].as_str(),
    ) {
        sqlx::query(
            "DELETE FROM entities WHERE kind='task_report' AND parent=?1 AND json_extract(data,'$.run_id')=?2",
        )
        .bind(chat)
        .bind(run)
        .execute(&mut *tx)
        .await
        .map_err(internal)?;
    }
    tx.commit().await.map_err(internal)?;
    Ok(())
}

/// Together with the message that holds these lines.
pub async fn advance(db: &mut SqliteConnection, message: &str, at: &Progress) -> Result<()> {
    sqlx::query("UPDATE running_turns SET heard = ?, stats = ? WHERE message_id = ?")
        .bind(at.heard as i64)
        .bind(&at.stats)
        .bind(message)
        .execute(db)
        .await
        .map_err(internal)?;
    Ok(())
}

/// The turn of this message, if it is not over.
pub async fn find(message: &str) -> Result<Option<Begun>> {
    let mut db = connection().await?;
    let row: Option<(String, i64, String, String, String)> = sqlx::query_as(
        "SELECT t.data, t.heard, t.stats, m.data, json_extract(r.data,'$.created_at') FROM running_turns t
         JOIN messages m ON m.id = t.message_id AND json_extract(m.data,'$.state') = 'streaming'
         JOIN entities r ON r.id = json_extract(t.data,'$.run_id') AND r.kind = 'run'
         WHERE t.message_id = ?",
    )
    .bind(message)
    .fetch_optional(&mut *db)
    .await
    .map_err(internal)?;
    let Some((data, heard, stats, message, run_created_at)) = row else {
        return Ok(None);
    };
    let read = |text: &str| serde_json::from_str::<Value>(text).map_err(internal);
    Ok(Some(Begun {
        data: read(&data)?,
        message: read(&message)?,
        run_created_at,
        heard: heard as u64,
        stats: RunStats::read(&read(&stats)?),
    }))
}

/// Drops what no server goes on with.
pub async fn keep_only(messages: &[&str]) -> Result<()> {
    let mut db = connection().await?;
    let kept = serde_json::to_string(messages).map_err(internal)?;
    sqlx::query(
        "DELETE FROM running_turns WHERE message_id NOT IN (SELECT value FROM json_each(?))",
    )
    .bind(kept)
    .execute(&mut *db)
    .await
    .map_err(internal)?;
    Ok(())
}

/// Removes the skill copies in `home` that no engine uses any more.
pub async fn drop_copies(home: &Path) {
    let query = "SELECT json_extract(data,'$.skills') FROM running_turns";
    let Ok(mut db) = connection().await else {
        return;
    };
    // Not knowing is no reason to take a copy away from an engine.
    let Ok(used) = sqlx::query_scalar::<_, Option<String>>(query)
        .fetch_all(&mut *db)
        .await
    else {
        return;
    };
    for copy in std::fs::read_dir(home).into_iter().flatten().flatten() {
        let path = copy.path();
        if !used.iter().flatten().any(|used| Path::new(used) == path) {
            let _ = std::fs::remove_dir_all(path);
        }
    }
    // Goes only when it is empty.
    let _ = std::fs::remove_dir(home);
}
