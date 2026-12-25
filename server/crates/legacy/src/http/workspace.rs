//! What old code calls of spaces.

use std::path::Path;

use application::spaces::ports::Records;
use infrastructure::db::Session;
use infrastructure::spaces::git as repos;
use laravel::db::sqlx::SqliteConnection;
use serde_json::{Value, json};

use super::Result;
use crate::{Daemon, acp, agents, hub::ActivityLog};

fn within(db: &mut SqliteConnection) -> Session<&mut SqliteConnection, ActivityLog> {
    Session::within(db, ActivityLog)
}

pub async fn get_space(db: &mut SqliteConnection, id: &str) -> Result<(Value, i64)> {
    let (space, version) = application::spaces::space::get(&mut within(db), id).await?;
    Ok((space.raw, version))
}

pub(crate) async fn ensure_engine_agent(
    db: &mut SqliteConnection,
    daemon: &Daemon,
    engine: &acp::Engine,
) -> Result<Value> {
    let files = agents::folders(&daemon.config.data);
    let mut session = within(db);
    let agent = application::spaces::agents::of_engine(&mut session, &files, engine).await?;
    Ok(Session::<&mut SqliteConnection, ActivityLog>::record(
        &agent,
    ))
}

/// Path, base branch and redacted origin of the git repo that contains `path`.
pub async fn local_repo(raw: &str) -> Result<Value> {
    Ok(json!(repos::local_repo(raw).await?))
}

pub async fn git(path: &Path, args: &[&str]) -> Result<String> {
    Ok(repos::git(path, args).await?)
}

pub async fn git_for(path: &Path, args: &[&str], seconds: u64) -> Result<String> {
    Ok(repos::git_for(path, args, seconds).await?)
}

#[cfg(test)]
pub(crate) use repos::{
    common_dir, lock_worktrees, redact_credentials, redact_url, validate_clone_url,
};

#[cfg(test)]
pub(crate) async fn checked_out_branches(path: &Path) -> Result<std::collections::HashSet<String>> {
    Ok(repos::checked_out_branches(path).await?)
}

#[cfg(test)]
pub(crate) async fn guarded_git_clone(
    url: &str,
    dest: &Path,
    timeout_secs: u64,
    max_bytes: u64,
) -> Result<()> {
    Ok(repos::guarded_git_clone(url, dest, timeout_secs, max_bytes).await?)
}
