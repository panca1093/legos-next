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

pub async fn propose(daemon: &Arc<Daemon>, scope: &Scope, args: &Value) -> Result<Value> {
    let chat = chat_area::info(&scope.chat);
    Ok(work_area::cases(daemon.clone())
        .propose(&chat, &scope.agent, args)
        .await?)
}

pub async fn report(daemon: &Arc<Daemon>, scope: &Scope, args: &Value) -> Result<Value> {
    Ok(work_area::cases(daemon.clone())
        .report(scope.chat.id(), args)
        .await?)
}
