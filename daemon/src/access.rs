use laravel::db::sqlx::SqliteConnection;
use laravel::prelude::*;

use crate::{chat::Chat, http::Result};

pub fn routes(_route: &mut Router) {}

pub async fn level(db: &mut SqliteConnection, _chat: &Chat) -> Result<&'static str> {
    crate::budget::level(db).await
}
