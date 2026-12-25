use std::sync::Arc;

use axum::http::StatusCode;
use domain::work::goal as rules;
use laravel::db::sqlx::{Connection, SqliteConnection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::{
    Daemon,
    chat::{self, Chat, Kind},
    chat_area,
    http::{Error, Result, json_response, snapshot, workspace},
    hub,
    mcp::Scope,
    store::{self, field},
    turn, work_area,
};
use application::chat::run::IssueChat;
use application::work::ports::{Admitted, Records};
use application::work::{self, state};

mod api;
pub mod handoff;
mod plan;

pub use plan::{propose, report};

pub fn routes(route: &mut Router) {
    route.get("/issues/{id}/runs", api::runs);
    handoff::routes(route);
}

pub(crate) use work::state::plan_locked;

pub fn spawn(daemon: Arc<Daemon>, id: String) {
    laravel::task::spawn(async move {
        {
            let Ok(mut live) = daemon.drivers.lock() else {
                return;
            };
            if let Some(again) = live.get_mut(&id) {
                *again = true;
                return;
            }
            live.insert(id.clone(), false);
        }
        let release = Release(daemon.clone(), id.clone());
        loop {
            let cases = work_area::cases(daemon.clone());
            if let Err(error) = cases.drive(&id).await {
                let _ = cases.block(&id, &error.to_string()).await;
            }
            let Ok(mut live) = daemon.drivers.lock() else {
                return;
            };
            match live.get_mut(&id) {
                Some(again) if *again => *again = false,
                _ => {
                    live.remove(&id);
                    // The entry is gone under the lock; a later spawn may own the id, so Release must not run.
                    std::mem::forget(release);
                    return;
                }
            }
        }
    });
}

pub(super) struct Release(Arc<Daemon>, String);
impl Drop for Release {
    fn drop(&mut self) {
        if let Ok(mut live) = self.0.drivers.lock() {
            live.remove(&self.1);
        }
    }
}

pub(crate) async fn begin(db: &mut SqliteConnection, goal: Value) -> Result<Value> {
    Ok(state::begin(&mut work_area::within(db), goal).await?)
}

pub enum AnswerText {
    Started(String),
    Ambiguous(String),
}

pub async fn answer_text(
    db: &mut SqliteConnection,
    chat: &Chat,
    text: &str,
) -> Result<Option<AnswerText>> {
    if !rules::says_go(text) {
        return Ok(None);
    }
    let mut open: Vec<Value> = store::list(db, "goal", Some(chat.space()))
        .await?
        .into_iter()
        .filter(|goal| {
            goal["status"] == "proposed"
                && !plan_locked(goal)
                && match chat.kind {
                    Kind::Session => field(goal, "session_id") == chat.id(),
                    _ => false,
                }
        })
        .collect();
    match open.len() {
        0 => Ok(None),
        1 => {
            let goal = open.remove(0);
            Ok(Some(AnswerText::Started(
                field(&begin(db, goal).await?, "id").to_owned(),
            )))
        }
        n => Ok(Some(AnswerText::Ambiguous(format!(
            "There are {n} proposed goals — press Start goal on the card you want to start."
        )))),
    }
}

pub async fn recover() -> Result<()> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    work_area::within(&mut tx).repair_after_restart().await?;
    tx.commit().await?;
    Ok(())
}

/// The turn of an issue, admitted inside the driver's transaction.
pub(crate) async fn admit(
    daemon: &Arc<Daemon>,
    db: &mut SqliteConnection,
    chat: &IssueChat,
    agent: &Value,
) -> domain::Result<Admitted> {
    let data = json!({"id":chat.issue_id,"space_id":chat.space_id,"goal_id":chat.goal_id,
        "session_id":chat.session_id,"cwd":chat.cwd,"kind":chat.kind,"source_id":chat.source_id,
        "run_id":chat.run_id,"wake_reason":chat.wake_reason,"wake":chat.wake});
    let chat = Chat {
        kind: Kind::Issue,
        data,
    };
    let failed = |error: Error| domain::Error::new(domain::Kind::Internal, error.to_string());
    let engine = daemon.engine(field(agent, "engine_id")).map_err(failed)?;
    match daemon.turns.admit(db, &chat, agent, engine).await {
        Ok(reservation) => {
            let daemon = daemon.clone();
            Ok(Admitted::Turn(Box::new(move |prompt| {
                Box::pin(async move { turn::run(&daemon, chat, reservation, &prompt, "").await })
            })))
        }
        Err(error) if error.1 == "budget_exhausted" => Ok(Admitted::NoMoney),
        Err(error) if matches!(error.1, "rate_limited" | "invalid_transition") => {
            Ok(Admitted::Busy(failed(error)))
        }
        Err(error) => Err(failed(error)),
    }
}
