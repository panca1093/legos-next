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

pub use sqlite::{Host, messages, repository_of};

use domain::chat::Repo;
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
