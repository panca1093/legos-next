//! The use cases of spaces live in the new crates; this wires them to old code.

use infrastructure::across;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use application::spaces::Spaces;
use application::spaces::ports::{Adapters, Candidate, Node};
use domain::engines::Engine;
use domain::{Error, Kind, Result};
use infrastructure::agents::AgentFolders;
use infrastructure::db::SqliteDatabase;
use infrastructure::security::SqliteDevices;
use infrastructure::spaces::{Folders, Host, Terminals};
use laravel::db::sqlx::SqliteConnection;
use laravel::prelude::{Inject, Router};
use serde_json::Value;

use crate::{
    Daemon, acp, agents, chat, engines, http,
    hub::{ActivityLog, Running},
    ops,
    store::{self, field},
    turn,
};

pub struct Wired;

impl Adapters for Wired {
    type Db = SqliteDatabase<ActivityLog>;
    type Node = Running;
    type Files = AgentFolders;
    type Repos = Folders;
    type Shells = Terminals;
    type Devices = SqliteDevices;
}

pub fn cases(daemon: Arc<Daemon>) -> Spaces<Wired> {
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
    api::spaces::public_routes::<Wired>(route);
}

pub fn routes(route: &mut Router) {
    api::spaces::routes::<Wired>(route);
}

/// Takes over the terminals that a host kept. What fails here must not keep the server from starting.
pub async fn resume(daemon: &Arc<Daemon>) {
    take_over().await;
    if daemon.terminals.host_is_silent().await {
        eprintln!("terminal host: it does not answer yet");
        let daemon = daemon.clone();
        laravel::task::spawn(async move {
            while daemon.terminals.host_is_silent().await {
                tokio::time::sleep(Duration::from_secs(2)).await;
                // A server that stops could not hand the terminals back any more.
                if daemon.shutting_down.load(Ordering::Acquire) {
                    return;
                }
                if !daemon.asked_to_stop.load(Ordering::Acquire) {
                    take_over().await;
                }
            }
        });
    }
}

/// Does nothing when the host was taken over already, or none is there.
pub async fn take_over() {
    match current().await {
        Ok(spaces) => api::spaces::resume::<Wired>(Arc::from(spaces)).await,
        Err(_) => eprintln!("terminals: could not be taken over"),
    }
}

/// The use cases of the running application, for old code that only has the daemon.
pub async fn current() -> http::Result<Inject<Spaces<Wired>>> {
    Ok(laravel::container::resolve::<Spaces<Wired>>().await?)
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

impl Host for ActivityLog {
    type Choice = Choice;
    type Reservation = turn::Reservation;

    fn check_budget(&self, record: &Value) -> Result<()> {
        api::ops::amount(record, "budget_monthly_usd").map(drop)
    }

    async fn is_home_agent(&self, db: &mut SqliteConnection, agent: &str) -> Result<bool> {
        across::is_home_agent(db, agent).await
    }

    async fn leads_session(&self, db: &mut SqliteConnection, agent: &str) -> Result<bool> {
        across::leads_session(db, agent).await
    }

    async fn owns_routines(&self, db: &mut SqliteConnection, agent: &str) -> Result<bool> {
        across::owns_routines(db, agent).await
    }

    async fn sessions_in(
        &self,
        db: &mut SqliteConnection,
        worktree: &str,
    ) -> Result<Vec<(String, bool)>> {
        across::sessions_in(db, worktree).await
    }

    async fn session_start(
        &self,
        db: &mut SqliteConnection,
        session: &str,
    ) -> Result<(String, Option<String>)> {
        let (session, _) = store::get(db, "session", session).await?;
        let (tree, _) = store::get(db, "worktree", field(&session, "worktree_id")).await?;
        let start = session["commit_start"].as_str().map(str::to_owned);
        Ok((field(&tree, "path").to_owned(), start))
    }

    async fn goal_runs_on(&self, db: &mut SqliteConnection, worktree: &str) -> Result<bool> {
        across::goal_runs_on(db, worktree).await
    }

    async fn candidate(&self, db: &mut SqliteConnection, goal: &str) -> Result<Candidate> {
        let (goal, _) = store::get(db, "goal", goal).await?;
        let candidate = &goal["candidate"];
        Ok(Candidate {
            worktree_id: candidate["worktree_id"].as_str().map(str::to_owned),
            sha: candidate["sha"].as_str().map(str::to_owned),
            opened: goal["outcome"] == "pr_opened",
        })
    }

    async fn start_with(&self, db: &mut SqliteConnection, agent: &str, level: &str) -> Result<()> {
        let chat = chat::ensure(db, chat::Kind::Agent, agent)
            .await
            .map_err(known)?;
        infrastructure::chat::set_access(db, &chat.data, level).await
    }

    async fn use_model(
        &self,
        db: &mut SqliteConnection,
        agent: &str,
        choice: Choice,
    ) -> Result<turn::Reservation> {
        let (data, _) = store::get(db, "agent", agent).await?;
        let chat = chat::ensure(db, chat::Kind::Agent, field(&data, "id"))
            .await
            .map_err(known)?;
        let reservation = choice
            .daemon
            .turns
            .reserve(&chat, &data, &choice.engine)
            .map_err(known)?;
        crate::chat::save_selection(db, &chat, &data, &choice.model, &choice.offered)
            .await
            .map_err(known)?;
        Ok(reservation)
    }
}
