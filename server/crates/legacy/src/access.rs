//! What applies in a chat, for the code that has not moved.

use laravel::db::sqlx::SqliteConnection;
use serde_json::Value;

use crate::{chat::Chat, chat_area, http::Result};

pub(crate) fn parse_level(value: &Value) -> Result<&'static str> {
    Ok(domain::chat::parse_level(value.as_str())?.name())
}

pub async fn level(db: &mut SqliteConnection, chat: &Chat) -> Result<&'static str> {
    let info = chat_area::info(chat);
    Ok(application::chat::level(&mut chat_area::within(db), &info)
        .await?
        .name())
}
