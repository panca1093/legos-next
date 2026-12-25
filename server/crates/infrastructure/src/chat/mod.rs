//! Chats and sessions: what of them is files, git, engines and SQLite.

pub mod attachments;
pub mod external;
pub mod files;
pub mod listen;
pub mod peers;
pub mod permissions;
mod record;
pub mod runs;
mod sqlite;
pub mod turns;
pub mod worktrees;

pub use sqlite::{
    Host, ensure, keep, lookup, message, messages, replay, repository_of, save_message,
    write_message,
};

use application::chat::send::AgentFacts;
use domain::chat::{ChatInfo, ChatKind, Repo};
use domain::ops::Level;
use domain::{Error, Kind, Result};
use serde_json::Value;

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
        read_only: match kind {
            ChatKind::Issue => data["kind"] != "edit",
            ChatKind::Agent => true,
            ChatKind::Session => false,
        },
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
