//! Agents, spaces and their folders: the records, git, the files of a worktree and the shells.

mod commands;
mod files;
pub mod git;
pub mod host;
mod record;
mod repos;
mod sqlite;
mod terminals;

pub use record::agent as read_agent;
pub use repos::Folders;
pub use sqlite::Host;
pub use terminals::{SessionView, Shell, Terminals};
