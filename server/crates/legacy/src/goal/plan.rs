
use super::*;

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
