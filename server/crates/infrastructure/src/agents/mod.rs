//! The identity of agents: files on disk, and what the database remembers of them.

mod files;
mod record;
mod sqlite;

pub use files::AgentFolders;
pub use record::{read, write};
pub use sqlite::Host;
