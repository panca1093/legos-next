use std::sync::Arc;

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
use application::work::ending::{self, EndOfTurn};
use application::work::ports::{Admission, Records};
use domain::work::blocker::Cause;

pub mod handoff;
mod plan;

pub use plan::{propose, report};

pub fn spawn(daemon: Arc<Daemon>, id: String) {
    laravel::task::spawn(async move {
        let Some(mut driver) = daemon.drivers.claim(&id) else {
            return;
        };
        loop {
            let cases = work_area::cases(daemon.clone());
            if let Err(error) = cases.drive(&id).await {
                let _ = cases
                    .block(&id, Cause::Unexpected, &error.to_string())
                    .await;
            }
            if !driver.again() {
                return;
            }
        }
    });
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

/// Settles the job of a turn that broke before it could record its own end.
pub(crate) async fn issue_broke(daemon: &Daemon, chat: &Chat, error: &str) -> Result<()> {
    let end = EndOfTurn {
        state: "failed",
        error: Some(error),
        usage: None,
    };
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let run = field(&chat.data, "run_id");
    ending::on_issue_turn(&mut work_area::within(&mut tx), chat.id(), run, &end).await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(())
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
