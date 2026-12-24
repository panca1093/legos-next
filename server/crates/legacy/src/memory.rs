//! Memory's use cases live in the new crates; this wires them to the code that has not moved.

use std::path::Path;
use std::sync::Arc;

use application::memory::ports::{Adapters, Proof};
use application::memory::{Caller, Memory, Turn};
use application::ports::Changes;
use domain::memory::{Draft, Note};
use domain::{Error, Result};
use infrastructure::db::{Session, SqliteDatabase};
use infrastructure::memory::{Host, Model};
use laravel::db::sqlx::{self, SqliteConnection};
use laravel::prelude::Router;
use serde_json::Value;
use tokio::sync::watch;

use crate::{Daemon, embed, http, hub::ActivityLog, mcp, store, store::field};

pub struct Legacy;

impl Adapters for Legacy {
    type Db = SqliteDatabase<ActivityLog>;
    type Model = Model;
    type Proof = Repository;
    type Changes = Stream;
}

pub struct Stream(watch::Sender<()>);

impl Changes for Stream {
    fn notify(&self) {
        self.0.send_replace(());
    }
}

pub fn cases(embedder: Arc<embed::Embedder>, changed: watch::Sender<()>) -> Memory<Legacy> {
    Memory {
        db: SqliteDatabase {
            activity: ActivityLog,
        },
        model: Model(embedder),
        proof: Repository,
        changes: Stream(changed),
    }
}

pub fn of(daemon: &Daemon) -> Memory<Legacy> {
    cases(daemon.embedder.clone(), daemon.changed.clone())
}

pub fn routes(route: &mut Router) {
    api::memory::routes::<Legacy>(route);
}

fn failed(error: http::Error) -> Error {
    match error.0.as_u16() {
        404 => Error::not_found(),
        _ => Error::internal(),
    }
}

impl Host for ActivityLog {
    async fn agent_memory_on(&self, db: &mut SqliteConnection, agent: &str) -> bool {
        memory_on(db, agent).await
    }
    async fn require_agent(&self, db: &mut SqliteConnection, id: &str) -> Result<()> {
        store::get(db, "agent", id).await.map_err(failed)?;
        Ok(())
    }
    async fn require_archived_agent(&self, db: &mut SqliteConnection, id: &str) -> Result<()> {
        store::get(db, "archived_agent", id).await.map_err(failed)?;
        Ok(())
    }
    async fn require_any_space(&self, db: &mut SqliteConnection, id: &str) -> Result<()> {
        store::get(db, "space", id).await.map_err(failed)?;
        Ok(())
    }
    async fn require_space(&self, db: &mut SqliteConnection, id: &str) -> Result<()> {
        http::workspace::get_space(db, id).await.map_err(failed)?;
        Ok(())
    }
    async fn goal_status(&self, db: &mut SqliteConnection, id: &str) -> Result<String> {
        let (goal, _) = store::get(db, "goal", id).await.map_err(failed)?;
        Ok(field(&goal, "status").into())
    }
}

pub struct Repository;

impl Proof for Repository {
    async fn owner_message(&self, chat: &str, message: &str) -> Result<Vec<String>> {
        let mut db = store::connection().await.map_err(failed)?;
        let found: Option<String> =
            sqlx::query_scalar("SELECT data FROM messages WHERE chat_id=? AND id=?")
                .bind(chat)
                .bind(message)
                .fetch_optional(&mut *db)
                .await
                .map_err(|_| Error::internal())?;
        let Some(found) = found else {
            return Ok(vec![]);
        };
        let message = store::parse(&found).map_err(failed)?;
        if message["author"]["kind"] != "user" {
            return Ok(vec![]);
        }
        Ok(message["parts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|part| part["type"] == "text")
            .map(|part| field(part, "text").to_owned())
            .collect())
    }

    async fn committed_file(
        &self,
        space: &str,
        source: &str,
        path: &str,
        max_bytes: usize,
    ) -> Result<Option<(String, String)>> {
        let source = {
            let mut db = store::connection().await.map_err(failed)?;
            store::list(&mut db, "source", Some(space))
                .await
                .map_err(failed)?
                .into_iter()
                .find(|found| found["id"] == source && found["kind"] == "repo")
        };
        let Some(source) = source else {
            return Ok(None);
        };
        let cwd = Path::new(field(&source, "path"));
        let branch = format!("refs/heads/{}", field(&source, "base_branch"));
        let Ok(revision) =
            http::workspace::git_for(cwd, &["rev-parse", "--verify", &branch], 2).await
        else {
            return Ok(None);
        };
        let object = format!("{}:{path}", revision.trim());
        let small = http::workspace::git_for(cwd, &["cat-file", "-s", &object], 2)
            .await
            .ok()
            .and_then(|size| size.trim().parse::<usize>().ok())
            .is_some_and(|size| size <= max_bytes);
        if !small {
            return Ok(None);
        }
        let content = http::workspace::git_for(cwd, &["show", &object], 2).await;
        Ok(content.ok().map(|content| (object, content)))
    }
}

pub async fn memory_on(db: &mut SqliteConnection, agent: &str) -> bool {
    store::get(db, "agent", agent)
        .await
        .is_ok_and(|(agent, _)| agent["memory_on"] != false)
}

/// Stores a note in a transaction of the old code.
pub async fn insert(tx: &mut SqliteConnection, draft: Draft) -> Result<Note> {
    application::memory::insert(&mut Session::within(tx, ActivityLog), draft).await
}

/// Removes a note in a transaction of the old code.
pub async fn remove(tx: &mut SqliteConnection, id: &str) -> Result<()> {
    application::memory::remove(&mut Session::within(tx, ActivityLog), id).await
}

fn caller<'a>(scope: &'a mcp::Scope, plan_mode: Result<bool>) -> Caller<'a> {
    Caller {
        agent: &scope.agent,
        chat_id: scope.chat.id(),
        chat_kind: match scope.chat.kind {
            crate::chat::Kind::Agent => "agent",
            kind => kind.name(),
        },
        space: scope.chat.space(),
        goal_id: scope.chat.data["goal_id"].as_str(),
        source_id: scope.chat.data["source_id"].as_str(),
        plan_mode,
    }
}

pub fn source(scope: &mcp::Scope, turn: &Turn) -> domain::memory::Source {
    caller(scope, Ok(false)).source(turn)
}

pub async fn call(
    daemon: &Daemon,
    scope: &mcp::Scope,
    turn: &Turn,
    name: &str,
    args: &Value,
) -> Option<http::Result<Value>> {
    if !matches!(name, "memory_search" | "memory_save") {
        return None;
    }
    let plan = async {
        if name != "memory_save" {
            return Ok(false);
        }
        let mut db = store::connection().await.map_err(failed)?;
        let level = crate::access::level(&mut db, &scope.chat).await;
        Ok(level.map_err(failed)? == "plan")
    };
    let plan = plan.await;
    let done = api::memory::call(&of(daemon), &caller(scope, plan), turn, name, args).await?;
    Some(done.map_err(Into::into))
}

pub async fn receipt(
    db: &mut SqliteConnection,
    turn: Option<&Turn>,
    reading: Value,
    learning: &str,
) -> Result<Value> {
    let mut session = Session::within(db, ActivityLog);
    let (learning, writes) = application::memory::receipt(&mut session, turn, learning).await?;
    Ok(api::memory::activity(reading, learning, &writes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{store::in_app, vecmem};
    use application::memory::ports::Notes;
    use application::memory::{TOP_K, settle_in};
    use domain::memory::Goal;

    fn unit(axis: usize) -> Vec<f32> {
        let mut v = vec![0.0; embed::DIMS];
        v[axis] = 1.0;
        v
    }

    fn goal(id: &str) -> Goal {
        Goal {
            id: id.into(),
            done: false,
        }
    }

    async fn rowid_of(db: &mut SqliteConnection, id: &str) -> Result<(Note, i64, i64)> {
        let rowid: Option<i64> = sqlx::query_scalar("SELECT rowid FROM entities WHERE id = ?")
            .bind(id)
            .fetch_optional(&mut *db)
            .await
            .unwrap();
        let rowid = rowid.ok_or_else(Error::not_found)?;
        let (note, version) = Session::within(db, ActivityLog).get(id).await?;
        Ok((note, rowid, version))
    }

    async fn add(
        db: &mut SqliteConnection,
        scope_key: &str,
        title: &str,
        pinned: bool,
        axis: Option<usize>,
        goal: Option<Goal>,
    ) -> String {
        let mut draft = Draft::new(scope_key, title, "body", "you").unwrap();
        draft.pinned = pinned;
        draft.goal = goal;
        let note = insert(db, draft).await.unwrap();
        if let (Some(axis), domain::memory::State::Saved) = (axis, note.state) {
            let (_, rowid, _) = rowid_of(db, &note.id).await.unwrap();
            vecmem::index(db, rowid, scope_key, &unit(axis))
                .await
                .unwrap();
        }
        note.id
    }

    async fn retrieve(
        db: &mut SqliteConnection,
        scopes: &[String],
        query: Option<&[f32]>,
        k: usize,
    ) -> Vec<Note> {
        Session::within(db, ActivityLog)
            .retrieve(scopes, query, k)
            .await
            .unwrap()
    }

    fn titles(notes: &[Note]) -> Vec<&str> {
        notes.iter().map(|n| n.title.as_str()).collect()
    }

    async fn events(db: &mut SqliteConnection, kind: &str) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM events WHERE type = ?")
            .bind(kind)
            .fetch_one(db)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn retrieval_keeps_pinned_in_and_stays_in_scope() {
        in_app(|| async {
            let mut db = store::connection().await.unwrap();
            add(&mut db, "space:a", "pinned", true, None, None).await;
            add(&mut db, "space:a", "near", false, Some(0), None).await;
            add(&mut db, "space:a", "far", false, Some(5), None).await;
            add(&mut db, "space:b", "other space", false, Some(0), None).await;
            add(&mut db, "user", "user note", false, Some(1), None).await;
            let scopes = ["user".to_string(), "space:a".to_string()];
            let notes = retrieve(&mut db, &scopes, Some(&unit(0)), 2).await;
            assert_eq!(titles(&notes), ["pinned", "near", "user note"]);
            let one = retrieve(&mut db, &scopes, Some(&unit(0)), 0).await;
            assert_eq!(titles(&one), ["pinned", "near"], "k below 1 clamps to 1");
            let down = retrieve(&mut db, &scopes, None, 8).await;
            assert_eq!(
                titles(&down),
                ["pinned"],
                "no embedder returns pinned notes only"
            );
        })
        .await;
    }

    #[tokio::test]
    async fn pinned_notes_do_not_use_semantic_slots() {
        in_app(|| async {
            let mut db = store::connection().await.unwrap();
            for i in 0..TOP_K {
                add(
                    &mut db,
                    "space:a",
                    &format!("pinned {i}"),
                    true,
                    Some(0),
                    None,
                )
                .await;
            }
            for i in 0..TOP_K {
                add(
                    &mut db,
                    "space:a",
                    &format!("close {i}"),
                    false,
                    Some(1),
                    None,
                )
                .await;
            }
            add(&mut db, "agent:a", "farther", false, Some(2), None).await;
            let query: Vec<f32> = unit(0)
                .into_iter()
                .zip(unit(1))
                .map(|(a, b)| a * 0.8 + b * 0.6)
                .collect();
            let scopes = ["space:a".into(), "agent:a".into()];
            let notes = retrieve(&mut db, &scopes, Some(&query), TOP_K).await;
            let (pinned, semantic) = notes.split_at(TOP_K);
            assert_eq!(pinned.len(), TOP_K);
            assert!(pinned.iter().all(|note| note.pinned));
            assert_eq!(semantic.len(), TOP_K);
            assert!(
                titles(semantic)
                    .iter()
                    .all(|title| title.starts_with("close "))
            );
        })
        .await;
    }

    #[tokio::test]
    async fn pending_never_returned_and_uses_count_without_staling_the_etag() {
        in_app(|| async {
            let mut db = store::connection().await.unwrap();
            let goal = goal("gol_1");
            let pending = add(&mut db, "space:a", "pending", true, Some(0), Some(goal)).await;
            let saved = add(&mut db, "space:a", "saved", false, Some(0), None).await;
            let scopes = ["space:a".to_string()];
            let notes = retrieve(&mut db, &scopes, Some(&unit(0)), 8).await;
            assert_eq!(titles(&notes), ["saved"]);
            let (note, _, version) = rowid_of(&mut db, &saved).await.unwrap();
            assert_eq!((note.uses, version), (1, 1));
            assert_eq!(
                rowid_of(&mut db, &pending)
                    .await
                    .unwrap()
                    .0
                    .goal_id
                    .as_deref(),
                Some("gol_1")
            );
            assert_eq!(
                events(&mut db, "memory.saved").await,
                1,
                "a pending note emits no saved event"
            );
        })
        .await;
    }

    #[tokio::test]
    async fn goal_done_saves_and_any_other_end_deletes() {
        in_app(|| async {
            let mut db = store::connection().await.unwrap();
            let done = add(
                &mut db,
                "space:a",
                "kept",
                false,
                None,
                Some(goal("gol_done")),
            )
            .await;
            let dropped = add(
                &mut db,
                "space:a",
                "dropped",
                false,
                None,
                Some(goal("gol_cancel")),
            )
            .await;
            assert_eq!(
                settle_in(&mut Session::within(&mut db, ActivityLog), "gol_done", true)
                    .await
                    .unwrap(),
                std::slice::from_ref(&done)
            );
            let (note, ..) = rowid_of(&mut db, &done).await.unwrap();
            assert_eq!(
                (note.state.name(), note.goal_id.as_deref()),
                ("saved", Some("gol_done"))
            );
            assert_eq!(events(&mut db, "memory.saved").await, 1);
            assert_eq!(
                settle_in(
                    &mut Session::within(&mut db, ActivityLog),
                    "gol_cancel",
                    false
                )
                .await
                .unwrap(),
                std::slice::from_ref(&dropped)
            );
            assert!(rowid_of(&mut db, &dropped).await.is_err());
            assert_eq!(events(&mut db, "memory.deleted").await, 1);
            let orphans: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM memory_vec WHERE note_id NOT IN (SELECT rowid FROM entities)",
            )
            .fetch_one(&mut *db)
            .await
            .unwrap();
            assert_eq!(orphans, 0);
        })
        .await;
    }
}
