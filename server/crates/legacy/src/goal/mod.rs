use std::sync::Arc;

use domain::work::goal as rules;
use laravel::db::sqlx::{Connection, SqliteConnection};
use serde_json::{Value, json};

use crate::{
    Daemon,
    chat::{Chat, Kind},
    chat_area,
    http::Result,
    hub,
    mcp::Scope,
    store::{self, field},
    turn, work_area,
};
use application::chat::run::IssueChat;
use application::work::ports::{Admission, Records};
use application::work::{self, state};

pub mod handoff;
mod plan;

pub use plan::{propose, report};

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

/// The place of a turn, admitted inside the caller's transaction.
pub(crate) async fn admit(
    daemon: &Arc<Daemon>,
    db: &mut SqliteConnection,
    chat: Chat,
    agent: &Value,
) -> Admission {
    let engine = daemon
        .engine(field(agent, "engine_id"))
        .map_err(|_| domain::Error::not_found())?;
    let reservation =
        application::chat::send::admit(&daemon.turns, db, &chat, agent, engine).await?;
    let daemon = daemon.clone();
    Ok(Box::new(move |text, trigger| {
        // A chat's turn runs on by itself; an issue's is what the driver waits for.
        if chat.kind == Kind::Issue {
            Box::pin(async move { turn::run(&daemon, chat, reservation, &text, &trigger).await })
        } else {
            turn::start(daemon, chat, reservation, text, trigger);
            Box::pin(async { Value::Null })
        }
    }))
}

pub(crate) fn issue_chat(chat: &IssueChat) -> Chat {
    let data = json!({"id":chat.issue_id,"space_id":chat.space_id,"goal_id":chat.goal_id,
        "session_id":chat.session_id,"cwd":chat.cwd,"kind":chat.kind,"source_id":chat.source_id,
        "run_id":chat.run_id,"wake_reason":chat.wake_reason,"wake":chat.wake});
    Chat {
        kind: Kind::Issue,
        data,
    }
}
