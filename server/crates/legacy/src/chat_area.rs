//! The chat use cases live in the new crates; this wires them to old code.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use application::chat::Chats;
use application::chat::ports::{Adapters, Node};
use domain::chat::{ChatInfo, ChatKind, Repo};
use domain::{Error, Kind, Result};
use infrastructure::chat::external::LocalTranscripts;
use infrastructure::chat::worktrees::{self, Worktrees};
use infrastructure::chat::{self as stored, Host};
use infrastructure::db::{Session, SqliteDatabase};
use laravel::db::sqlx::SqliteConnection;
use laravel::prelude::Router;
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::time::Instant;

use crate::{
    Daemon,
    chat::{self, Chat},
    http::{self, workspace},
    hub::{ActivityLog, Running},
    store::{self, field},
};

pub struct Legacy;

impl Adapters for Legacy {
    type Db = SqliteDatabase<ActivityLog>;
    type Node = Running;
    type Git = Worktrees<SpaceGit>;
    type Transcripts = LocalTranscripts;
}

pub fn cases(daemon: Arc<Daemon>) -> Chats<Legacy> {
    Chats {
        db: SqliteDatabase {
            activity: ActivityLog,
        },
        transcripts: LocalTranscripts {
            data: daemon.config.data.clone(),
        },
        git: Worktrees {
            forge: SpaceGit,
            data: daemon.config.data.clone(),
        },
        node: Running(daemon),
    }
}

pub fn routes(route: &mut Router) {
    api::chat::routes::<Legacy>(route);
}

/// The stores of chat inside a transaction of old code.
pub fn within(db: &mut SqliteConnection) -> Session<&mut SqliteConnection, ActivityLog> {
    Session::within(db, ActivityLog)
}

/// Git of `spaces`, as chat asks for it.
pub struct SpaceGit;

impl worktrees::Git for SpaceGit {
    async fn git(&self, repo: &Path, args: &[&str]) -> Result<String> {
        workspace::git(repo, args)
            .await
            .map_err(|error| Error::new(Kind::Validation, error.2))
    }
    fn live_branches(&self, porcelain: &str) -> HashSet<String> {
        workspace::parse_live_worktree_branches(porcelain)
    }
    fn prunable(&self, porcelain: &str, branch: &str) -> Vec<PathBuf> {
        workspace::prunable_worktree_paths(porcelain, branch)
    }
    async fn remove_stale(&self, repo: &Path, worktree: &Path) {
        workspace::remove_stale_studio_worktree_entry(repo, worktree).await
    }
}

pub fn repo(source: &Value) -> Repo {
    Repo {
        id: field(source, "id").into(),
        path: field(source, "path").into(),
        base_branch: field(source, "base_branch").into(),
    }
}

impl Node for Running {
    type Held<'a> = tokio::sync::MutexGuard<'a, ()>;
    async fn hold_paths(&self) -> Self::Held<'_> {
        self.0.terminal_paths.lock().await
    }
    fn turn_busy(&self, chat: &str) -> bool {
        self.0.turns.busy(chat)
    }

    type Watch = (watch::Receiver<()>, Instant);

    fn engine_reads_only(&self, engine_id: &str) -> Result<bool> {
        Ok(self.0.engine(engine_id).map_err(failed)?.read_only())
    }
    fn turn_waiting(&self, chat: &str, agent: &str, waiting: bool) {
        self.0.turns.waiting(chat, agent, waiting);
    }
    fn watch(&self, seconds: i64) -> Self::Watch {
        let deadline = Instant::now() + Duration::from_secs(seconds as u64);
        (self.0.changed.subscribe(), deadline)
    }
    async fn changed(&self, (changes, deadline): &mut Self::Watch) -> bool {
        tokio::select! {
            _ = changes.changed() => true,
            _ = tokio::time::sleep_until(*deadline) => false,
        }
    }
}

pub fn failed(error: http::Error) -> Error {
    match error.1 {
        "not_found" => Error::not_found(),
        "invalid_transition" => Error::new(Kind::InvalidTransition, error.2),
        "outside_space" => Error::new(Kind::OutsideSpace, error.2),
        "validation_failed" => Error::new(Kind::Validation, error.2),
        _ => Error::internal(),
    }
}

fn kind_of(kind: ChatKind) -> chat::Kind {
    match kind {
        ChatKind::Session => chat::Kind::Session,
        ChatKind::Agent => chat::Kind::Agent,
        ChatKind::Issue => chat::Kind::Issue,
    }
}

/// What the rules of chats need to know of one.
pub fn info(chat: &Chat) -> ChatInfo {
    let data = &chat.data;
    ChatInfo {
        kind: match chat.kind {
            chat::Kind::Session => ChatKind::Session,
            chat::Kind::Agent => ChatKind::Agent,
            chat::Kind::Issue => ChatKind::Issue,
        },
        id: chat.id().into(),
        agent_id: field(data, "agent_id").into(),
        space_id: chat.space().into(),
        source_id: data["source_id"].as_str().map(Into::into),
        goal_id: field(data, "goal_id").into(),
        access: stored::access(data),
        read_only: chat.read_only(),
    }
}

impl Host for ActivityLog {
    async fn ensure(
        &self,
        db: &mut SqliteConnection,
        kind: ChatKind,
        external: &str,
    ) -> Result<ChatInfo> {
        let chat = chat::ensure(db, kind_of(kind), external)
            .await
            .map_err(failed)?;
        Ok(info(&chat))
    }

    async fn find(
        &self,
        db: &mut SqliteConnection,
        kind: ChatKind,
        external: &str,
    ) -> Result<Option<ChatInfo>> {
        let data = chat::lookup(db, kind_of(kind), external)
            .await
            .map_err(failed)?;
        Ok(data.map(|data| {
            info(&Chat {
                kind: kind_of(kind),
                data,
            })
        }))
    }

    async fn goal_chat(
        &self,
        db: &mut SqliteConnection,
        goal: &str,
    ) -> Option<Option<(ChatKind, String)>> {
        let (goal, _) = store::get(db, "goal", goal).await.ok()?;
        let agent = field(&goal, "agent_chat_agent_id");
        let session = field(&goal, "session_id");
        Some(if !agent.is_empty() {
            Some((ChatKind::Agent, agent.into()))
        } else if !session.is_empty() {
            Some((ChatKind::Session, session.into()))
        } else {
            None
        })
    }

    async fn lead_engine(&self, db: &mut SqliteConnection, info: &ChatInfo) -> Result<String> {
        let chat = chat::lookup(db, kind_of(info.kind), external(info))
            .await
            .map_err(failed)?
            .ok_or_else(Error::not_found)?;
        let chat = Chat {
            kind: kind_of(info.kind),
            data: chat,
        };
        let agent: Value = chat::pick_targets(db, &chat, "")
            .await
            .map_err(failed)?
            .into_iter()
            .next()
            .ok_or_else(Error::not_found)?;
        Ok(field(&agent, "engine_id").into())
    }

    async fn space_lead(&self, db: &mut SqliteConnection, space: &str) -> Result<String> {
        let (space, _) = workspace::get_space(db, space).await.map_err(failed)?;
        Ok(field(&space, "lead_agent_id").into())
    }

    async fn ensure_can_lead(&self, db: &mut SqliteConnection, agent: &str) -> Result<()> {
        workspace::ensure_can_lead(db, agent).await.map_err(failed)
    }

    async fn join_space(
        &self,
        db: &mut SqliteConnection,
        space: &str,
        agent: &str,
    ) -> Result<Vec<String>> {
        let (mut space, _) = workspace::get_space(db, space).await.map_err(failed)?;
        workspace::join_space(db, &mut space, agent)
            .await
            .map_err(failed)?;
        Ok(space["agent_ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|id| id.as_str().map(Into::into))
            .collect())
    }

    async fn repository(
        &self,
        db: &mut SqliteConnection,
        space: &str,
        source: &str,
    ) -> Result<Repo> {
        let source = http::session::repository(db, space, source)
            .await
            .map_err(failed)?;
        Ok(repo(&source))
    }

    async fn worktree_live(&self, db: &mut SqliteConnection, id: &str) -> bool {
        store::get(db, "worktree", id)
            .await
            .is_ok_and(|(tree, _)| workspace::worktree_live(&tree))
    }

    async fn worktree_usable(&self, db: &mut SqliteConnection, id: &str) -> Result<bool> {
        let (tree, _) = store::get(db, "worktree", id).await.map_err(failed)?;
        Ok(tree["state"] == "active" && workspace::worktree_live(&tree))
    }

    async fn card(
        &self,
        db: &mut SqliteConnection,
        info: &ChatInfo,
        card: &str,
        reference: &str,
    ) -> Result<()> {
        let chat = Chat {
            kind: kind_of(info.kind),
            data: json!({"id":info.id,"space_id":info.space_id,"agent_id":info.agent_id}),
        };
        chat::write_message(
            db,
            &chat,
            json!({"kind":"system"}),
            json!([{"type":"card","card":card,"ref":reference}]),
            "completed",
        )
        .await
        .map_err(failed)?;
        Ok(())
    }
}

/// The id a chat is looked up by.
fn external(info: &ChatInfo) -> &str {
    match info.kind {
        ChatKind::Agent => &info.agent_id,
        _ => &info.id,
    }
}
