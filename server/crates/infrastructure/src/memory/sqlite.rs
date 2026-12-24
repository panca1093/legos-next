//! The memory interfaces on one SQLite connection.

use std::future::Future;
use std::ops::DerefMut;

use application::memory::TOP_K;
use application::memory::ports::{Filter, Neighbours, Notes};
use domain::memory::{Draft, Event, Note};
use domain::{Error, Result};
use laravel::db::sqlx::{self, SqliteConnection};
use serde_json::{Value, json};

use super::{record, vectors};
use crate::db::{Session, internal, new_id, now};
use crate::events::{Activity, Stored};

/// What the old code still answers for memory, inside the same transaction.
pub trait Host: Activity {
    fn agent_memory_on(
        &self,
        db: &mut SqliteConnection,
        agent: &str,
    ) -> impl Future<Output = bool> + Send;
    fn require_agent(
        &self,
        db: &mut SqliteConnection,
        id: &str,
    ) -> impl Future<Output = Result<()>> + Send;
    fn require_archived_agent(
        &self,
        db: &mut SqliteConnection,
        id: &str,
    ) -> impl Future<Output = Result<()>> + Send;
    fn require_any_space(
        &self,
        db: &mut SqliteConnection,
        id: &str,
    ) -> impl Future<Output = Result<()>> + Send;
    fn require_space(
        &self,
        db: &mut SqliteConnection,
        id: &str,
    ) -> impl Future<Output = Result<()>> + Send;
    fn goal_status(
        &self,
        db: &mut SqliteConnection,
        id: &str,
    ) -> impl Future<Output = Result<String>> + Send;
}

impl<C, A> Neighbours for Session<C, A>
where
    C: DerefMut<Target = SqliteConnection> + Send,
    A: Host,
{
    async fn agent_memory_on(&mut self, agent: &str) -> bool {
        self.activity.agent_memory_on(&mut self.conn, agent).await
    }
    async fn require_agent(&mut self, id: &str) -> Result<()> {
        self.activity.require_agent(&mut self.conn, id).await
    }
    async fn require_archived_agent(&mut self, id: &str) -> Result<()> {
        self.activity
            .require_archived_agent(&mut self.conn, id)
            .await
    }
    async fn require_any_space(&mut self, id: &str) -> Result<()> {
        self.activity.require_any_space(&mut self.conn, id).await
    }
    async fn require_space(&mut self, id: &str) -> Result<()> {
        self.activity.require_space(&mut self.conn, id).await
    }
    async fn goal_status(&mut self, id: &str) -> Result<String> {
        self.activity.goal_status(&mut self.conn, id).await
    }
}

// A note a newer version wrote in a way this one cannot read is left out, not an error for all.
fn notes(rows: Vec<String>) -> Result<Vec<Note>> {
    Ok(rows
        .iter()
        .filter_map(|data| {
            record::read(data)
                .inspect_err(|_| eprintln!("memory: an unreadable note was left out"))
                .ok()
        })
        .collect())
}

async fn row(db: &mut SqliteConnection, id: &str) -> Result<(i64, String, String, i64)> {
    sqlx::query_as(
        "SELECT rowid, parent, data, version FROM entities WHERE id = ? AND kind = 'memory'",
    )
    .bind(id)
    .fetch_optional(db)
    .await
    .map_err(internal)?
    .ok_or_else(Error::not_found)
}

impl<C, A> Notes for Session<C, A>
where
    C: DerefMut<Target = SqliteConnection> + Send,
    A: Send,
{
    async fn head(&mut self) -> Result<i64> {
        sqlx::query_scalar(
            "SELECT coalesce((SELECT seq FROM sqlite_sequence WHERE name = 'events'), 0)",
        )
        .fetch_one(self.conn())
        .await
        .map_err(internal)
    }

    fn now(&self) -> String {
        now()
    }

    async fn get(&mut self, id: &str) -> Result<(Note, i64)> {
        let (_, _, data, version) = row(self.conn(), id).await?;
        Ok((record::read(&data)?, version))
    }

    async fn add(&mut self, draft: Draft) -> Result<Note> {
        let note = draft.into_note(new_id("mem"), now());
        sqlx::query("INSERT INTO entities(id, kind, parent, data) VALUES (?, 'memory', ?, ?)")
            .bind(&note.id)
            .bind(&note.scope_key)
            .bind(record::write(&note, None)?)
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(note)
    }

    async fn save(&mut self, note: &Note) -> Result<()> {
        let (_, _, stored, _) = row(self.conn(), &note.id).await?;
        sqlx::query("UPDATE entities SET parent = ?, data = ?, version = version + 1 WHERE id = ?")
            .bind(&note.scope_key)
            .bind(record::write(note, Some(&stored))?)
            .bind(&note.id)
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(())
    }

    async fn scope_of(&mut self, id: &str) -> Result<String> {
        Ok(row(self.conn(), id).await?.1)
    }

    async fn delete(&mut self, id: &str) -> Result<()> {
        self.drop_vector(id).await?;
        sqlx::query("DELETE FROM entities WHERE id = ?")
            .bind(id)
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(())
    }

    async fn find(&mut self, filter: &Filter) -> Result<Vec<Note>> {
        let like = filter.text.as_ref().map(|text| {
            let text = text
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            format!("%{text}%")
        });
        let rows = sqlx::query_scalar(
            "SELECT data FROM entities WHERE kind = 'memory' AND (?1 IS NULL OR parent = ?1) \
             AND (?2 IS NULL OR (json_extract(data, '$.title') || ' ' || json_extract(data, '$.body')) LIKE ?2 ESCAPE '\\') \
             AND ((?3 AND json_extract(data, '$.review') = 'pending') OR \
                  (NOT ?3 AND json_extract(data, '$.state') IN ('pending','saved') AND coalesce(json_extract(data, '$.review'), '') != 'pending')) \
             AND (?4 IS NULL OR json_extract(data, '$.saved_by') = ?4) ORDER BY id",
        )
        .bind(&filter.scope_key)
        .bind(like)
        .bind(filter.awaiting_review)
        .bind(&filter.saved_by)
        .fetch_all(self.conn())
        .await
        .map_err(internal)?;
        notes(rows)
    }

    async fn pending_of_goal(&mut self, goal: &str) -> Result<Vec<Note>> {
        let rows = sqlx::query_scalar("SELECT data FROM entities WHERE kind = 'memory' AND json_extract(data, '$.state') = 'pending' AND json_extract(data, '$.goal_id') = ? ORDER BY id")
            .bind(goal)
            .fetch_all(self.conn())
            .await
            .map_err(internal)?;
        notes(rows)
    }

    async fn saved_like(
        &mut self,
        scope_key: &str,
        title: &str,
        body: &str,
    ) -> Result<Option<Note>> {
        let found: Option<String> = sqlx::query_scalar("SELECT data FROM entities WHERE kind = 'memory' AND parent = ? AND json_extract(data,'$.title') = ? AND json_extract(data,'$.body') = ? AND json_extract(data,'$.state') = 'saved' LIMIT 1")
            .bind(scope_key)
            .bind(title)
            .bind(body)
            .fetch_optional(self.conn())
            .await
            .map_err(internal)?;
        found.map(|data| record::read(&data)).transpose()
    }

    async fn written_in(&mut self, turn: &str) -> Result<Vec<Note>> {
        let rows = sqlx::query_scalar("SELECT data FROM entities WHERE kind='memory' AND json_extract(data, '$.source.turn_id') = ? AND json_extract(data, '$.state') IN ('saved','pending') ORDER BY id")
            .bind(turn)
            .fetch_all(self.conn())
            .await
            .map_err(internal)?;
        notes(rows)
    }

    async fn unembedded(&mut self) -> Result<Vec<String>> {
        sqlx::query_scalar("SELECT id FROM entities WHERE kind = 'memory' AND json_extract(data, '$.state') = 'saved' AND rowid NOT IN (SELECT note_id FROM memory_vec)")
            .fetch_all(self.conn())
            .await
            .map_err(internal)
    }

    async fn set_vector(&mut self, id: &str, vector: &[f32]) -> Result<()> {
        let (rowid, scope_key, ..) = row(self.conn(), id).await?;
        vectors::index(self.conn(), rowid, &scope_key, vector).await
    }

    async fn drop_vector(&mut self, id: &str) -> Result<()> {
        let (rowid, ..) = row(self.conn(), id).await?;
        vectors::unindex(self.conn(), rowid).await
    }

    async fn move_vector(&mut self, id: &str) -> Result<()> {
        let (rowid, scope_key, ..) = row(self.conn(), id).await?;
        vectors::move_scope(self.conn(), rowid, &scope_key).await
    }

    async fn retrieve(
        &mut self,
        scopes: &[String],
        query: Option<&[f32]>,
        k: usize,
    ) -> Result<Vec<Note>> {
        let rows = vectors::retrieve(self.conn(), scopes, query, k.clamp(1, TOP_K)).await?;
        notes(rows)
    }
}

impl Stored for Event {
    fn topic(&self) -> String {
        match self {
            Event::Changed { topic, .. } | Event::Removed { topic, .. } => topic.clone(),
            Event::SettlementFailed { .. } => "node".into(),
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Event::Changed { name, .. } => name,
            Event::Removed { .. } => "memory.deleted",
            Event::SettlementFailed { .. } => "memory.settlement_failed",
        }
    }

    fn payload(&self) -> Value {
        match self {
            Event::Changed {
                note_id,
                scope_key,
                state,
                ..
            } => json!({"note_id":note_id,"scope_key":scope_key,"state":state.name()}),
            Event::Removed { note_id, .. } => json!({"note_id":note_id}),
            Event::SettlementFailed { goal_id } => json!({"goal_id":goal_id}),
        }
    }
}
