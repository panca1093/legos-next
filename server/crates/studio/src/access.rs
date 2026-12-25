//! What applies in a chat, for the code that has not moved.

use laravel::db::sqlx::SqliteConnection;

use crate::{chat::Chat, chat_area, http::Result};

pub async fn level(db: &mut SqliteConnection, chat: &Chat) -> Result<&'static str> {
    let info = chat_area::info(chat);
    Ok(application::chat::level(&mut chat_area::within(db), &info)
        .await?
        .name())
}
