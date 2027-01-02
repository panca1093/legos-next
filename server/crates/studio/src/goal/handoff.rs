use application::work::handoff as rules;
use application::work::ports::Harness;

use super::*;
use crate::{chat_area, work_area};

/// The engines of this computer, as the rules of handoffs know them.
pub(crate) fn engines(daemon: &Daemon) -> Vec<Harness> {
    daemon
        .engines
        .iter()
        .map(|engine| Harness {
            id: engine.id().to_string(),
            key: engine.key.to_string(),
            name: engine.name.to_string(),
            installed: crate::engines::is_installed(engine),
            read_only: engine.read_only(),
        })
        .collect()
}

pub async fn offer_from_mcp(daemon: &Arc<Daemon>, scope: &Scope, args: &Value) -> Result<Value> {
    let chat = chat_area::info(&scope.chat);
    Ok(work_area::cases(daemon.clone())
        .offer(&chat, &scope.agent, args)
        .await?)
}

/// Ends a handoff's turn in its session.
pub(crate) async fn on_turn(
    db: &mut SqliteConnection,
    chat: &Chat,
    agent_id: &str,
    stop: &str,
    error: Option<&str>,
    reply: &str,
) -> Result<()> {
    let (Kind::Session, Some(id)) = (chat.kind, chat.data["handoff_id"].as_str()) else {
        return Ok(());
    };
    let info = chat_area::info(chat);
    let mut tx = work_area::within(db);
    Ok(rules::on_turn(&mut tx, &info, id, agent_id, stop, error, reply).await?)
}

/// For a turn that broke before it could record its own end.
pub(crate) async fn turn_failed(
    daemon: &Daemon,
    chat: &Chat,
    agent_id: &str,
    error: &str,
) -> Result<()> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    if let Some(run) = chat.data["report_run"].as_str() {
        application::work::reports::clear(&mut work_area::within(&mut tx), chat.id(), run).await?;
    }
    on_turn(&mut tx, chat, agent_id, "failed", Some(error), "").await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(())
}

pub(crate) async fn roster(
    db: &mut SqliteConnection,
    daemon: &Daemon,
    chat: &Chat,
    agent_id: &str,
) -> Result<String> {
    let info = chat_area::info(chat);
    let from_handoff = !chat.data["handoff_id"].is_null();
    let mut tx = work_area::within(db);
    Ok(rules::roster(&mut tx, &engines(daemon), &info, from_handoff, agent_id).await?)
}

pub(crate) async fn outcomes(db: &mut SqliteConnection, chat_id: &str) -> Result<String> {
    Ok(rules::outcomes(&mut work_area::within(db), chat_id).await?)
}
