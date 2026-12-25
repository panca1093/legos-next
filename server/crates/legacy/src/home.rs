use application::work::home;
use laravel::db::sqlx::SqliteConnection;
use serde_json::Value;

use crate::{chat::Chat, chat_area, http::Result, work_area};

pub(crate) async fn load(tx: &mut SqliteConnection) -> Result<Option<Value>> {
    Ok(home::load(&mut work_area::within(tx)).await?)
}

pub(crate) async fn is_home(db: &mut SqliteConnection, chat: &Chat) -> bool {
    home::is_home(&mut work_area::within(db), &chat_area::info(chat)).await
}

pub(crate) async fn typed(tx: &mut SqliteConnection, chat: &Chat) -> Result<()> {
    Ok(home::typed(&mut work_area::within(tx), &chat_area::info(chat)).await?)
}

pub(crate) async fn directive(db: &mut SqliteConnection, chat: &Chat) -> Result<Option<String>> {
    Ok(home::directive(&mut work_area::within(db), &chat_area::info(chat)).await?)
}
