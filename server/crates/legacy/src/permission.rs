//! The questions of engines, for the code that has not moved.

use std::sync::Arc;

use laravel::db::sqlx::SqliteConnection;
use serde_json::Value;

use crate::{Daemon, acp, chat::Chat, chat_area, http::Result, store::field};

pub async fn request(
    daemon: &Arc<Daemon>,
    chat: &Chat,
    agent: &Value,
    engine: &acp::Engine,
    params: &Value,
) -> Result<Value> {
    let info = chat_area::info(chat);
    let agent = field(agent, "id");
    let question = infrastructure::chat::permissions::question(params, &info, agent, engine);
    let chats = chat_area::cases(daemon.clone());
    let option = chats
        .ask(&info, agent, engine.read_only(), question)
        .await?;
    Ok(acp::outcome(option.as_deref()))
}

pub async fn answer_text(
    db: &mut SqliteConnection,
    device: &str,
    chat: &Chat,
    text: &str,
) -> Result<Option<String>> {
    let mut tx = chat_area::within(db);
    Ok(application::chat::answer_text(&mut tx, device, chat.id(), text).await?)
}

pub async fn cancel_pending(daemon: &Arc<Daemon>, chat: &Chat, agent: &str) -> Result<()> {
    Ok(chat_area::cases(daemon.clone())
        .cancel_pending(chat.id(), agent)
        .await?)
}
