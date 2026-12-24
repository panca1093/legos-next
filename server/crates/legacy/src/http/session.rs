//! What old code needs of sessions; their routes are in `api`.

#[cfg(test)]
use std::path::Path;

use application::chat::sessions::{self, Draft};
use domain::chat::WorktreeAsk;
use infrastructure::chat::worktrees;
use laravel::db::sqlx::SqliteConnection;
use serde_json::Value;

use super::{Error, Result};
use crate::{
    Daemon,
    chat_area::{self, SpaceGit, repo},
    store::{self, field},
};

pub(crate) use domain::chat::PreparedWorktree;

pub(super) async fn summary(
    db: &mut SqliteConnection,
    daemon: &Daemon,
    row: Value,
) -> Result<Value> {
    let id = field(&row, "id").to_owned();
    let worktree = row["worktree_id"].as_str().map(str::to_owned);
    let mut summary =
        sessions::summary(&mut chat_area::within(db), &id, worktree.as_deref()).await?;
    summary.busy = daemon.turns.busy(&id);
    Ok(api::chat::with_summary(row, &summary))
}

pub(crate) async fn repository(
    db: &mut SqliteConnection,
    space: &str,
    source: &str,
) -> Result<Value> {
    let (source, _) = store::get(db, "source", source).await?;
    if source["space_id"] != space || source["kind"] != "repo" {
        return Err(Error::from(domain::Error::new(
            domain::Kind::OutsideSpace,
            "Pick a repository attached to this space",
        )));
    }
    Ok(source)
}

pub(crate) async fn prepare_worktree(
    daemon: &Daemon,
    source: &Value,
    input: &Value,
    session: &str,
    mode: &str,
) -> Result<PreparedWorktree> {
    let text = |key: &str| input[key].as_str().map(Into::into);
    let ask = WorktreeAsk {
        branch: text("branch"),
        from_branch: text("from_branch"),
        worktree_id: text("worktree_id"),
    };
    let data = &daemon.config.data;
    Ok(worktrees::prepare_worktree(&SpaceGit, data, &repo(source), &ask, session, mode).await?)
}

/// Undoes `prepare_worktree` when the session was not committed.
pub(crate) async fn discard_worktree(source: Option<&Value>, prepared: Option<&PreparedWorktree>) {
    let source = source.map(repo);
    worktrees::discard_worktree(&SpaceGit, source.as_ref(), prepared).await
}

#[cfg(test)]
pub(crate) async fn remove_new_worktree(source: &Path, tree: &Value, delete_branch: bool) {
    let tree = serde_json::from_value(tree.clone()).expect("a stored worktree");
    worktrees::remove_new_worktree(&SpaceGit, source, &tree, delete_branch).await
}

/// Writes a session inside the caller's transaction; `extra` fields are stored on it.
pub(crate) async fn insert_session(
    tx: &mut SqliteConnection,
    id: &str,
    session_id: &str,
    input: &Value,
    source: Option<&Value>,
    prepared: Option<&PreparedWorktree>,
    extra: &Value,
) -> Result<Value> {
    let draft = Draft {
        mode: field(input, "mode").into(),
        title: field(input, "title").trim().into(),
        lead_agent_id: input["lead_agent_id"].as_str().map(Into::into),
        source_id: None,
        worktree: WorktreeAsk::default(),
    };
    let source = source.map(repo);
    let extra = (!extra.is_null()).then(|| extra.to_string());
    let mut within = chat_area::within(tx);
    let data = sessions::insert(
        &mut within,
        id,
        session_id,
        &draft,
        source.as_ref(),
        prepared,
        extra,
    )
    .await?;
    store::parse(&data)
}
