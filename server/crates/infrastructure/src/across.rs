//! Reads that cross areas: what one area, or the node itself, asks about another's records.

use domain::Result;
use laravel::db::sqlx::{self, SqliteConnection};

use crate::db::internal;

async fn exists(db: &mut SqliteConnection, sql: &'static str, id: &str) -> Result<bool> {
    sqlx::query_scalar(sql)
        .bind(id)
        .fetch_one(db)
        .await
        .map_err(internal)
}

pub async fn is_home_agent(db: &mut SqliteConnection, agent: &str) -> Result<bool> {
    let sql = "SELECT EXISTS (SELECT 1 FROM entities WHERE kind = 'home' AND json_extract(data, '$.agent_id') = ?)";
    exists(db, sql, agent).await
}

pub async fn leads_session(db: &mut SqliteConnection, agent: &str) -> Result<bool> {
    let sql = "SELECT EXISTS (
            SELECT 1 FROM entities s WHERE s.kind='session' AND json_extract(s.data,'$.lead_agent_id')=?
            AND NOT EXISTS (SELECT 1 FROM entities r WHERE r.kind='routine' AND json_extract(r.data,'$.session_id')=s.id))";
    exists(db, sql, agent).await
}

pub async fn owns_routines(db: &mut SqliteConnection, agent: &str) -> Result<bool> {
    let sql = "SELECT EXISTS (SELECT 1 FROM entities WHERE kind='routine' AND json_extract(data,'$.agent_id')=?)";
    exists(db, sql, agent).await
}

pub async fn goal_runs_on(db: &mut SqliteConnection, worktree: &str) -> Result<bool> {
    let sql = "SELECT EXISTS (SELECT 1 FROM entities WHERE
            kind = 'goal' AND json_extract(data, '$.candidate.worktree_id') = ?
            AND json_extract(data, '$.status') NOT IN ('done', 'discarded'))";
    exists(db, sql, worktree).await
}

pub async fn sessions_in(db: &mut SqliteConnection, worktree: &str) -> Result<Vec<(String, bool)>> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT id, COALESCE(json_extract(data, '$.in_history'), 0)
         FROM entities WHERE kind = 'session' AND json_extract(data, '$.worktree_id') = ?",
    )
    .bind(worktree)
    .fetch_all(db)
    .await
    .map_err(internal)?;
    Ok(rows
        .into_iter()
        .map(|(id, history)| (id, history != 0))
        .collect())
}

pub async fn goals_done(db: &mut SqliteConnection, from: &str, space: Option<&str>) -> Result<i64> {
    sqlx::query_scalar(
        "SELECT count(*) FROM entities WHERE kind='goal' AND json_extract(data,'$.status')='done'
        AND json_extract(data,'$.closed_at')>=?1 AND (?2 IS NULL OR parent=?2)",
    )
    .bind(from)
    .bind(space)
    .fetch_one(db)
    .await
    .map_err(internal)
}

/// Agent, space, status and last change of the issues changed since `from`.
pub async fn issues_changed(
    db: &mut SqliteConnection,
    from: &str,
) -> Result<Vec<(String, String, String, String)>> {
    sqlx::query_as(
        "SELECT coalesce(json_extract(data,'$.agent_id'),''), coalesce(json_extract(data,'$.space_id'),''),
             coalesce(json_extract(data,'$.status'),''), json_extract(data,'$.updated_at')
             FROM entities WHERE kind='issue' AND json_extract(data,'$.look') IS NOT 1 AND json_extract(data,'$.updated_at')>=?",
    )
    .bind(from)
    .fetch_all(db)
    .await
    .map_err(internal)
}

pub async fn node_id(db: &mut SqliteConnection) -> sqlx::Result<String> {
    sqlx::query_scalar("SELECT value FROM settings WHERE key = 'node_id'")
        .fetch_one(db)
        .await
}

pub async fn engines_ready(db: &mut SqliteConnection) -> Result<i64> {
    sqlx::query_scalar("SELECT count(*) FROM engine_probes WHERE json_extract(result,'$.ok') = 1")
        .fetch_one(db)
        .await
        .map_err(internal)
}

pub async fn count(db: &mut SqliteConnection, kind: &str) -> Result<i64> {
    sqlx::query_scalar("SELECT count(*) FROM entities WHERE kind = ?")
        .bind(kind)
        .fetch_one(db)
        .await
        .map_err(internal)
}

/// The repositories of the spaces that are not archived, as stored. `doctor` shows why it failed.
pub async fn repositories(db: &mut SqliteConnection) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar(
        "SELECT s.data FROM entities s JOIN entities p ON s.parent = p.id \
         WHERE s.kind = 'source' AND json_extract(s.data, '$.kind') = 'repo' \
         AND json_extract(p.data, '$.archived') IS NOT 1",
    )
    .fetch_all(db)
    .await
}

/// The version of the vector extension; its absence says why in words.
pub async fn vec_version(db: &mut SqliteConnection) -> std::result::Result<String, String> {
    sqlx::query_scalar("SELECT vec_version()")
        .fetch_one(db)
        .await
        .map_err(|error| error.to_string())
}

pub async fn engine_probe(db: &mut SqliteConnection, engine: &str) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar("SELECT result FROM engine_probes WHERE engine_id = ?")
        .bind(engine)
        .fetch_optional(db)
        .await
}
