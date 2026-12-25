use application::work;

use super::*;

pub(super) async fn agent_for(
    db: &mut SqliteConnection,
    space: &Value,
    name: &str,
    needs_mcp: bool,
) -> Result<String> {
    let mut tx = work_area::within(db);
    Ok(work::plan::agent_for(&mut tx, space, name, needs_mcp).await?)
}

pub async fn normalize(db: &mut SqliteConnection, space_id: &str, input: &Value) -> Result<Value> {
    Ok(work::plan::normalize(&mut work_area::within(db), space_id, input).await?)
}

pub async fn propose(daemon: &Arc<Daemon>, scope: &Scope, args: &Value) -> Result<Value> {
    let chat = chat_area::info(&scope.chat);
    Ok(work_area::cases(daemon.clone())
        .propose(&chat, &scope.agent, args)
        .await?)
}

pub(crate) async fn create_goal(
    tx: &mut SqliteConnection,
    space: &str,
    session_id: Option<&str>,
    proposed_by: &str,
    origin: Value,
    plan: &Value,
) -> Result<Value> {
    let from = work::create::Proposal {
        space_id: space,
        session_id,
        proposed_by,
        origin,
    };
    Ok(work::create::goal(&mut work_area::within(tx), from, plan).await?)
}

pub async fn report(daemon: &Arc<Daemon>, scope: &Scope, args: &Value) -> Result<Value> {
    Ok(work_area::cases(daemon.clone())
        .report(scope.chat.id(), args)
        .await?)
}
