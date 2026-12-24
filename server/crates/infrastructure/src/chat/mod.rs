//! Chats and sessions: what of them is files, git, engines and SQLite.

pub mod attachments;
pub mod external;
pub mod files;
pub mod worktrees;

use domain::{Error, Kind, Result};
use serde_json::Value;

/// The text of a field, empty when it is missing or not text.
fn field<'a>(data: &'a Value, key: &str) -> &'a str {
    data[key].as_str().unwrap_or("")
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
