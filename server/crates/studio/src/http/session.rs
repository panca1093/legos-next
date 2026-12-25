//! What tests of old code need of sessions.

use std::path::Path;

use infrastructure::chat::worktrees;
use serde_json::Value;

pub(crate) async fn remove_new_worktree(source: &Path, tree: &Value, delete_branch: bool) {
    let tree = serde_json::from_value(tree.clone()).expect("a stored worktree");
    worktrees::remove_new_worktree(source, &tree, delete_branch).await
}
