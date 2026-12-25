use std::sync::Arc;

use application::work::packets;
use laravel::db::sqlx::SqliteConnection;
use serde_json::Value;

use crate::{Daemon, chat_area, http::Result, mcp::Scope, work_area};

pub async fn call(
    daemon: &Arc<Daemon>,
    scope: &Scope,
    name: &str,
    args: &Value,
) -> Option<Result<Value>> {
    match name {
        "a2a_send" | "issue_create" => {}
        _ => return None,
    }
    let cases = work_area::cases(daemon.clone());
    let chat = chat_area::info(&scope.chat);
    let sent = if name == "a2a_send" {
        cases.send(&chat, &scope.agent, args).await
    } else {
        cases.delegate(&chat, &scope.agent, args).await
    };
    Some(sent.map_err(Into::into))
}

pub(crate) async fn pending_human_packets(tx: &mut SqliteConnection) -> Result<Vec<Value>> {
    Ok(packets::asked(&mut work_area::within(tx)).await?)
}

