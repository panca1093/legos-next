//! The use cases of spaces live in the new crates; this wires them to old code.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use application::spaces::Spaces;
use application::spaces::ports::{Adapters, Candidate, Node};
use domain::engines::Engine;
use domain::{Error, Kind, Result};
use infrastructure::agents::AgentFolders;
use infrastructure::db::SqliteDatabase;
use infrastructure::security::SqliteDevices;
use infrastructure::spaces::{Folders, Host, Terminals};
use laravel::db::sqlx::{self, SqliteConnection};
use laravel::prelude::{Inject, Router};
use serde_json::{Value, json};

use crate::{
    Daemon, acp, agents, chat, engines, http,
    hub::{ActivityLog, Running},
    ops,
    store::{self, field},
    turn,
};

pub struct Legacy;

impl Adapters for Legacy {
    type Db = SqliteDatabase<ActivityLog>;
    type Node = Running;
    type Files = AgentFolders;
    type Repos = Folders;
    type Shells = Terminals;
    type Devices = SqliteDevices;
}

pub fn cases(daemon: Arc<Daemon>) -> Spaces<Legacy> {
    Spaces {
        db: SqliteDatabase {
            activity: ActivityLog,
        },
        files: agents::folders(&daemon.config.data),
        repos: Folders(daemon.config.data.clone()),
        shells: daemon.terminals.clone(),
        devices: SqliteDevices,
        node: Running(daemon),
    }
}

pub fn public_routes(route: &mut Router) {
    api::spaces::public_routes::<Legacy>(route);
}

pub fn routes(route: &mut Router) {
    api::spaces::routes::<Legacy>(route);
}

/// The use cases of the running application, for old code that only has the daemon.
pub async fn current() -> http::Result<Inject<Spaces<Legacy>>> {
    Ok(laravel::container::resolve::<Spaces<Legacy>>().await?)
}

pub async fn record_closed(closed: Vec<(String, String)>) -> Result<()> {
    if closed.is_empty() {
        return Ok(());
    }
    current()
        .await
        .map_err(|_| Error::internal())?
        .record_closed(closed)
        .await
}

/// A model that a running engine has offered, waiting to be saved with the agent's chat.
pub struct Choice {
    daemon: Arc<Daemon>,
    engine: Engine,
    model: String,
    offered: Value,
}

impl Node for Running {
    type Choice = Choice;
    type Reservation = turn::Reservation;
    type Paths<'a> = tokio::sync::MutexGuard<'a, ()>;
    type Switch<'a> = tokio::sync::MutexGuard<'a, crate::node::Config>;

    fn engines(&self) -> &[Engine] {
        &self.0.engines
    }

    fn is_installed(&self, engine: &Engine) -> bool {
        engines::is_installed(engine)
    }

    fn identity_folder(&self, agent: &str) -> Result<String> {
        let root = agents::folders(&self.0.config.data).root()?;
        Ok(root.join(agent).to_string_lossy().into_owned())
    }

    fn status(&self, agent: &str) -> &'static str {
        self.0.turns.status(agent)
    }

    fn is_busy(&self, chat: &str) -> bool {
        self.0.turns.busy(chat)
    }

    fn restart_engines(&self) {
        self.0.invalidate_peers();
    }

    fn resume_waiting(&self) {
        ops::wake_waiting(self.0.clone());
    }

    async fn check_model(&self, engine: &Engine, model: &str) -> Result<Choice> {
        let auth = self
            .0
            .apikeys
            .engine_auth(&engine.key)
            .map_err(|error| Error::new(Kind::KeychainUnavailable, error.to_string()))?;
        let tmp = tempfile::tempdir_in(&self.0.config.data).map_err(|_| Error::internal())?;
        let (mut peer, _, _) = acp::probe_with_auth(engine, tmp.path(), &[], auth.as_ref())
            .await
            .map_err(|error| Error::new(Kind::Engine, error.to_string()))?;
        infrastructure::engines::models::select(&mut peer, model).await?;
        Ok(Choice {
            daemon: self.0.clone(),
            engine: engine.clone(),
            model: model.to_owned(),
            offered: peer.models.response(),
        })
    }

    fn evict(&self, reservation: turn::Reservation) {
        self.0.peers.evict(reservation.key());
    }

    async fn hold_paths(&self) -> Self::Paths<'_> {
        self.0.terminal_paths.lock().await
    }

    async fn hold_switch(&self) -> Self::Switch<'_> {
        self.0.settings.lock().await
    }

    fn terminals_enabled(switch: &Self::Switch<'_>) -> bool {
        switch.terminal.enabled
    }

    fn is_stopping(&self) -> bool {
        self.0.shutting_down.load(Ordering::Acquire)
    }
}

/// An error of old code as the new crates know it, with the same status and code.
fn known(error: http::Error) -> Error {
    let kind = [
        Kind::Validation,
        Kind::Unprocessable,
        Kind::NotFound,
        Kind::InvalidTransition,
        Kind::Engine,
        Kind::RateLimited,
        Kind::EngineUnsupported,
        Kind::KeychainUnavailable,
    ]
    .into_iter()
    .find(|kind| api::error::status(*kind) == (error.0, error.1));
    match kind {
        Some(kind) => Error::new(kind, error.2),
        None => Error::internal(),
    }
}

async fn exists(db: &mut SqliteConnection, sql: &'static str, id: &str) -> Result<bool> {
    sqlx::query_scalar(sql)
        .bind(id)
        .fetch_one(db)
        .await
        .map_err(|_| Error::internal())
}

impl Host for ActivityLog {
    type Choice = Choice;
    type Reservation = turn::Reservation;

    fn check_budget(&self, record: &Value) -> Result<()> {
        api::ops::amount(record, "budget_monthly_usd").map(drop)
    }

    async fn is_home_agent(&self, db: &mut SqliteConnection, agent: &str) -> Result<bool> {
        let sql = "SELECT EXISTS (SELECT 1 FROM entities WHERE kind = 'home' AND json_extract(data, '$.agent_id') = ?)";
        exists(db, sql, agent).await
    }

    async fn leads_session(&self, db: &mut SqliteConnection, agent: &str) -> Result<bool> {
        let sql = "SELECT EXISTS (
            SELECT 1 FROM entities s WHERE s.kind='session' AND json_extract(s.data,'$.lead_agent_id')=?
            AND NOT EXISTS (SELECT 1 FROM entities r WHERE r.kind='routine' AND json_extract(r.data,'$.session_id')=s.id))";
        exists(db, sql, agent).await
    }

    async fn owns_routines(&self, db: &mut SqliteConnection, agent: &str) -> Result<bool> {
        let sql = "SELECT EXISTS (SELECT 1 FROM entities WHERE kind='routine' AND json_extract(data,'$.agent_id')=?)";
        exists(db, sql, agent).await
    }

    async fn sessions_in(
        &self,
        db: &mut SqliteConnection,
        worktree: &str,
    ) -> Result<Vec<(String, bool)>> {
        let rows: Vec<(String, i64)> = sqlx::query_as(
            "SELECT id, COALESCE(json_extract(data, '$.in_history'), 0)
             FROM entities WHERE kind = 'session' AND json_extract(data, '$.worktree_id') = ?",
        )
        .bind(worktree)
        .fetch_all(db)
        .await
        .map_err(|_| Error::internal())?;
        Ok(rows
            .into_iter()
            .map(|(id, history)| (id, history != 0))
            .collect())
    }

    async fn goal_runs_on(&self, db: &mut SqliteConnection, worktree: &str) -> Result<bool> {
        let sql = "SELECT EXISTS (SELECT 1 FROM entities WHERE
            kind = 'goal' AND json_extract(data, '$.candidate.worktree_id') = ?
            AND json_extract(data, '$.status') NOT IN ('done', 'discarded'))";
        exists(db, sql, worktree).await
    }

    async fn candidate(&self, db: &mut SqliteConnection, goal: &str) -> Result<Candidate> {
        let (goal, _) = store::get(db, "goal", goal).await.map_err(known)?;
        let candidate = &goal["candidate"];
        Ok(Candidate {
            worktree_id: candidate["worktree_id"].as_str().map(str::to_owned),
            sha: candidate["sha"].as_str().map(str::to_owned),
            opened: goal["outcome"] == "pr_opened",
        })
    }

    async fn start_with(&self, db: &mut SqliteConnection, agent: &str, level: &str) -> Result<()> {
        let mut chat = chat::ensure(db, chat::Kind::Agent, agent)
            .await
            .map_err(known)?;
        chat.data["access"] = json!(level);
        store::save(db, &chat.data).await.map_err(known)
    }

    async fn use_model(
        &self,
        db: &mut SqliteConnection,
        agent: &str,
        choice: Choice,
    ) -> Result<turn::Reservation> {
        let (data, _) = store::get(db, "agent", agent).await.map_err(known)?;
        let chat = chat::ensure(db, chat::Kind::Agent, field(&data, "id"))
            .await
            .map_err(known)?;
        let reservation = choice
            .daemon
            .turns
            .reserve(&chat, &data, &choice.engine)
            .map_err(known)?;
        crate::model::save_selection(db, &chat, &data, &choice.model, &choice.offered)
            .await
            .map_err(known)?;
        Ok(reservation)
    }
}
