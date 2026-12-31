use std::sync::Arc;
use std::sync::atomic::Ordering;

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
use application::work::ending;
use application::work::ports::{Admission, Records};
use domain::Kind as ErrorKind;
use domain::chat::turn::{Ended, TurnState};
use domain::work::blocker::Cause;

pub mod handoff;
mod plan;

pub use plan::{propose, report};

pub fn spawn(daemon: Arc<Daemon>, id: String) {
    laravel::task::spawn(async move {
        // It fails only when the daemon is gone.
        let _ = daemon
            .starting
            .subscribe()
            .wait_for(|starting| !starting)
            .await;
        let Some(mut driver) = daemon.drivers.claim(&id) else {
            return;
        };
        loop {
            let driven = work_area::cases(daemon.clone()).drive(&id).await;
            stand_still_on_error(&daemon, &id, driven).await;
            if !driver.again() {
                return;
            }
        }
    });
}

async fn stand_still_on_error(daemon: &Arc<Daemon>, goal: &str, driven: domain::Result<()>) {
    let Err(error) = driven else {
        return;
    };
    // A server that stops changes no goal.
    if error.kind == ErrorKind::ShuttingDown || daemon.shutting_down.load(Ordering::Acquire) {
        return;
    }
    let cases = work_area::cases(daemon.clone());
    let _ = cases
        .block(goal, Cause::Unexpected, &error.to_string())
        .await;
}

/// The driver of a job's turn that an earlier server began: it waits for the turn, finishes what
/// follows it and lets the goal go on.
pub(crate) async fn taken_up(
    daemon: Arc<Daemon>,
    goal: String,
    issue: String,
    turn: impl Future<Output = f64>,
) {
    // Held meanwhile, as by the driver that was waiting: nobody else commits or starts a job.
    let driver = daemon.drivers.claim(&goal);
    let minutes = turn.await;
    let done = work_area::cases(daemon.clone())
        .taken_up(&issue, minutes)
        .await;
    drop(driver);
    let failed = done.is_err();
    stand_still_on_error(&daemon, &goal, done).await;
    if !failed {
        spawn(daemon, goal);
    }
}

/// Repairs what the last server left. Names the goals that may go on by themselves.
pub async fn recover() -> Result<Vec<String>> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let goals = work_area::within(&mut tx).repair_after_restart().await?;
    tx.commit().await?;
    Ok(goals)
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
            Box::pin(async { None })
        }
    }))
}

/// Settles the job of a turn that broke before it could record its own end.
pub(crate) async fn issue_broke(daemon: &Daemon, chat: &Chat, error: &str) -> Result<()> {
    let end = Ended {
        state: TurnState::Failed,
        error: Some(error.to_owned()),
        usage: None,
    };
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let run = field(&chat.data, "run_id");
    let stopping = daemon.shutting_down.load(Ordering::Acquire);
    let mut within = work_area::within(&mut tx);
    ending::on_issue_turn(&mut within, chat.id(), run, &end, stopping).await?;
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
