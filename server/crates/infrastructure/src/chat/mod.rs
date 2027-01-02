//! Chats and sessions: what of them is files, git, engines and SQLite.

pub mod attachments;
pub mod external;
pub mod files;
pub mod listen;
pub mod peers;
pub mod permissions;
mod record;
pub mod running;
pub mod runs;
mod sqlite;
pub mod turns;
pub mod worktrees;

pub use sqlite::{
    Host, ensure, keep, lookup, message, messages, replay, repository_of, save_message,
    write_message,
};

use crate::db::{connection, internal, now, save};
use crate::events::{Activity, emit};
use application::chat::send::{AgentFacts, Post};
use domain::chat::{ChatInfo, ChatKind, Quote, Repo};
use domain::ops::Level;
use domain::{Error, Kind, Result};
use laravel::db::sqlx::{Connection, SqliteConnection};
use serde_json::Value;
use serde_json::json;

/// The text of a field, empty when it is missing or not text.
fn field<'a>(data: &'a Value, key: &str) -> &'a str {
    data[key].as_str().unwrap_or("")
}

/// The repository of a stored source.
pub fn repo(source: &Value) -> Repo {
    Repo {
        id: field(source, "id").into(),
        path: field(source, "path").into(),
        base_branch: field(source, "base_branch").into(),
    }
}

/// What the rules of chats need to know of a stored one.
pub fn info(kind: ChatKind, data: &Value) -> ChatInfo {
    ChatInfo {
        kind,
        id: field(data, "id").into(),
        agent_id: field(data, "agent_id").into(),
        space_id: field(data, "space_id").into(),
        source_id: data["source_id"].as_str().map(Into::into),
        goal_id: field(data, "goal_id").into(),
        access: access(data),
        read_only: domain::chat::read_only(kind, field(data, "kind")),
    }
}

/// What the rules need to know of a stored agent.
pub fn agent_facts(agent: &Value) -> AgentFacts {
    AgentFacts {
        id: field(agent, "id").into(),
        name: field(agent, "name").into(),
        engine_id: field(agent, "engine_id").into(),
        soul: field(agent, "soul").into(),
        skills: agent["skills"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(Into::into)
            .collect(),
    }
}

/// The level a stored chat says for itself.
pub fn access(chat: &Value) -> Option<Level> {
    Level::named(field(chat, "access")).ok()
}

fn required<'a>(data: &'a Value, key: &str, max: usize) -> Result<&'a str> {
    data[key]
        .as_str()
        .map(str::trim)
        .filter(|v| !v.is_empty() && v.chars().count() <= max)
        .ok_or_else(|| {
            Error::new(
                Kind::Validation,
                format!("{key} must contain 1–{max} characters"),
            )
        })
}

/// Gives a session the title its first message suggests.
pub async fn name_session(
    db: &mut SqliteConnection,
    activity: &impl Activity,
    data: &Value,
    title: &str,
) -> Result<()> {
    let mut data = data.clone();
    data["title"] = json!(title);
    data["derived_title"] = json!(false);
    data["updated_at"] = json!(now());
    save(db, &data).await?;
    let topic = format!("space:{}", field(&data, "space_id"));
    emit(db, activity, &topic, "session.updated", &data).await?;
    Ok(())
}

pub async fn change_engine(
    db: &mut SqliteConnection,
    activity: &impl Activity,
    agent: &Value,
    engine_id: &str,
) -> Result<()> {
    let mut updated = agent.clone();
    updated["engine_id"] = json!(engine_id);
    save(db, &updated).await?;
    emit(db, activity, "node", "agent.updated", &updated).await?;
    Ok(())
}

pub async fn set_access(db: &mut SqliteConnection, chat: &Value, level: &str) -> Result<()> {
    let mut data = chat.clone();
    data["access"] = json!(level);
    save(db, &data).await
}

/// Takes back a queued message of this chat; the answer is the message as it is after.
pub async fn withdraw(
    db: &mut SqliteConnection,
    activity: &impl Activity,
    chat: &str,
    topic: &str,
    id: &str,
) -> Result<Option<String>> {
    let Some(mut msg) = message(db, id, Some(chat)).await? else {
        return Ok(None);
    };
    application::chat::take_back(&mut msg);
    save_message(db, &msg).await?;
    emit(db, activity, topic, "message.completed", &msg).await?;
    Ok(Some(msg.to_string()))
}

/// Records how waiting messages ended. A message that cannot be written is skipped.
pub async fn end_queued(
    db: &mut SqliteConnection,
    activity: &impl Activity,
    topic: &str,
    ids: &[&str],
    state: &str,
    error: Option<&str>,
) {
    for id in ids {
        if let Ok(Some(mut msg)) = message(db, id, None).await {
            msg["state"] = json!(state);
            if let Some(error) = error {
                msg["error"] = json!(error);
            }
            let _ = save_message(db, &msg).await;
            let _ = emit(db, activity, topic, "message.completed", &msg).await;
        }
    }
}

/// Says that an agent changed; when its files did, also in the chat, the agent chat if none is named.
pub async fn announce(
    db: &mut SqliteConnection,
    activity: &impl sqlite::SpaceHosts,
    agent: &Value,
    changed: &[&str],
    chat: Option<ChatInfo>,
) -> Result<()> {
    let mut event = agent.clone();
    if !changed.is_empty() {
        event["changed_files"] = json!(changed);
    }
    emit(db, activity, "node", "agent.updated", &event).await?;
    if let Some(text) = application::agents::applied(changed) {
        let chat = match chat {
            Some(chat) => chat,
            None => {
                let kind = application::chat::AGENT_NEWS;
                let data = ensure(db, activity, kind, field(agent, "id")).await?;
                info(kind, &data)
            }
        };
        let parts = json!([{"type":"text","text":text}]);
        let author = json!({"kind":"system"});
        write_message(db, activity, &chat, author, parts, "completed").await?;
    }
    Ok(())
}

fn quote_part(quote: &Quote) -> Value {
    let mut part = json!({"type":"quote","text":quote.text});
    if let Some(id) = &quote.message_id {
        part["message_id"] = json!(id);
    }
    part
}

/// Writes what was sent to a chat; the answer is the message's id and the message.
pub async fn post(
    db: &mut SqliteConnection,
    activity: &impl Activity,
    chat: &ChatInfo,
    post: Post<'_>,
) -> Result<(String, String)> {
    let (author, state) = (post.author(), post.state());
    let parts = match post {
        Post::User {
            text,
            quotes,
            files,
            ..
        } => {
            // What was quoted stands above the words.
            let mut parts: Vec<Value> = quotes.iter().map(quote_part).collect();
            parts.extend(
                attachments::parts(text, files)
                    .as_array()
                    .into_iter()
                    .flatten()
                    .cloned(),
            );
            json!(parts)
        }
        Post::System(text) => json!([{"type":"text","text":text}]),
    };
    let message = write_message(db, activity, chat, author, parts, state).await?;
    Ok((field(&message, "id").into(), message.to_string()))
}

/// Keeps a piece of an answer as it grows and tells it, in one transaction.
pub async fn delta(
    activity: &impl Activity,
    topic: &str,
    msg: &Value,
    delta: &Value,
    at: &listen::Progress,
) -> Result<()> {
    let mut db = connection().await?;
    let mut tx = (*db)
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(internal)?;
    let id = field(msg, "id");
    let mut to_save = msg.clone();
    if let Some(stored) = message(&mut tx, id, None).await? {
        let cards: Vec<Value> = stored["parts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|part| part["type"] == "card")
            .cloned()
            .collect();
        if !cards.is_empty() {
            let mut parts = to_save["parts"].as_array().cloned().unwrap_or_default();
            application::chat::append_unique_parts(&mut parts, &cards);
            to_save["parts"] = Value::Array(parts);
        }
    }
    save_message(&mut tx, &to_save).await?;
    running::advance(&mut tx, id, at).await?;
    emit(&mut tx, activity, topic, "message.delta", delta).await?;
    tx.commit().await.map_err(internal)?;
    Ok(())
}
