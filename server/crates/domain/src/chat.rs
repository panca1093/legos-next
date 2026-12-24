//! What is said in chats, and what comes with it.

use serde::Serialize;

/// The files one attachment of a message holds: a file, or a folder of them.
pub struct Attachment {
    pub name: String,
    pub kind: String,
    /// Path below the attachment, and content.
    pub files: Vec<(String, Vec<u8>)>,
}

/// A session that an engine's own tool ran on this machine.
#[derive(Debug, Clone, Serialize)]
pub struct ExternalSession {
    pub id: String,
    pub engine: String,
    pub title: String,
    pub snippet: String,
    pub cwd: String,
    pub messages: i64,
    pub created_at: String,
    pub updated_at: String,
    pub space_id: Option<String>,
    pub worktree_id: Option<String>,
    pub resume_command: String,
}

#[derive(Debug, Default)]
pub struct ExternalFilter {
    pub space_id: Option<String>,
    pub worktree_id: Option<String>,
    pub text: String,
}
