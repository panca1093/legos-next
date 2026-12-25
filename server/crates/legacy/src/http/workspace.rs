//! What old code calls of spaces.

use std::path::Path;

use application::spaces::ports::Records;
use domain::agents::Name;
use domain::spaces::Given;
use infrastructure::db::Session;
use infrastructure::spaces::{git as repos, read_agent};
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

pub(crate) async fn create_space_in(tx: &mut SqliteConnection, input: &Value) -> Result<Value> {
    Ok(application::spaces::space::create_in(&mut within(tx), input).await?)
}

pub(crate) async fn create_agent_in(
    tx: &mut SqliteConnection,
    daemon: &Daemon,
    input: &Value,
) -> Result<Value> {
    let soul = match input.get("soul") {
        None => Given::Absent,
        Some(text) => {
            Name::Soul.check(text.as_str())?;
            Given::Is(text.as_str().unwrap_or_default().to_owned())
        }
    };
    let files = agents::folders(&daemon.config.data);
    let mut session = within(tx);
    let agent =
        application::spaces::agents::create_in(&mut session, &daemon.engines, &files, input, &soul)
            .await?;
    Ok(Session::<&mut SqliteConnection, ActivityLog>::record(
        &agent,
    ))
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

pub(crate) async fn link_agent(
    db: &mut SqliteConnection,
    agent: &Value,
    previous: Option<&Value>,
) -> Result<()> {
    let previous = previous.map(|agent| read_agent(agent.clone()));
    let agent = read_agent(agent.clone());
    Ok(application::spaces::agents::link(&mut within(db), &agent, previous.as_ref()).await?)
}

/// Path, base branch and redacted origin of the git repo that contains `path`.
pub async fn local_repo(raw: &str) -> Result<Value> {
    Ok(json!(repos::local_repo(raw).await?))
}

pub async fn save_source(tx: &mut SqliteConnection, space: &str, data: &Value) -> Result<()> {
    Ok(application::spaces::sources::save(&mut within(tx), space, data).await?)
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
