//! `/engines/{id}/test` and the tree of a space, which move with chat, and what old code calls of spaces.

use std::path::Path;

use application::spaces::ports::Records;
use axum::http::StatusCode;
use domain::agents::Name;
use domain::spaces::Given;
use infrastructure::db::Session;
use infrastructure::spaces::{git as repos, read_agent};
use laravel::db::sqlx::{Connection, SqliteConnection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::{Error, Result, json_response, snapshot};
use crate::{
    Daemon, acp, agents, chat, engines,
    hub::ActivityLog,
    ops,
    store::{self, field},
};

pub fn routes(route: &mut Router) {
    route.post("/engines/{id}/test", test_engine);
    route.get("/spaces/{id}/tree", tree);
}

fn within(db: &mut SqliteConnection) -> Session<&mut SqliteConnection, ActivityLog> {
    Session::within(db, ActivityLog)
}

async fn test_engine(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    let input = req.json::<Value>().unwrap_or_else(|_| json!({}));
    if !input.is_object() {
        return Err(Error::invalid("Expected a JSON object"));
    }
    let engine = daemon.engine(&id)?;
    let (agent, space, skill_refs) = {
        let mut db = store::connection().await?;
        let agent = match input["agent_id"].as_str() {
            Some(id) => Some(store::get(&mut db, "agent", id).await?.0),
            None => None,
        };
        let space = match input["space_id"].as_str() {
            Some(id) => Some(store::get(&mut db, "space", id).await?.0),
            None => None,
        };
        let refs = match &agent {
            Some(a) => {
                crate::skills::agent_skills_for(
                    &mut db,
                    field(a, "id"),
                    crate::mcp::harness_of(&engine.key),
                )
                .await?
            }
            None => vec![],
        };
        (agent, space, refs)
    };
    let engine_auth = daemon.apikeys.engine_auth(&engine.key).map_err(|err| {
        Error::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "keychain_unavailable",
            err.to_string(),
        )
    })?;
    let skill_dirs = crate::skills::skill_dirs(&daemon.config.data, &skill_refs);
    let tmp = tempfile::tempdir_in(&daemon.config.data)?;
    let run = async {
        let (mut peer, caps, timings) =
            acp::probe_with_auth(engine, tmp.path(), &skill_dirs, engine_auth.as_ref()).await?;
        let supports_dirs = peer.supports_additional_directories();
        let commands = if supports_dirs && !skill_dirs.is_empty() {
            peer.collect_available_commands(std::time::Duration::from_secs(3))
                .await
        } else {
            vec![]
        };
        let listed = crate::skills::skill_listing(&skill_refs, &commands, supports_dirs);
        let agent_caps = caps["agentCapabilities"].clone();
        anyhow::Ok(json!({
            "ok": true,
            "protocol_version": 1,
            "agent_capabilities": agent_caps,
            "mcp_http": agent_caps["mcpCapabilities"]["http"] == true,
            "available_commands": commands,
            "models": peer.models.response(),
            "skills": listed,
            "timings_ms": timings,
            "welcome_started": false,
        }))
    }
    .await;
    let result = match &run {
        Ok(result) => result.clone(),
        Err(error) => json!({"ok":false,"detail":error.to_string()}),
    };
    {
        let mut db = store::connection().await?;
        engines::save_probe(&mut db, engine, &result).await?;
    }
    let mut result = run.map_err(|error| match error.downcast_ref::<acp::AuthRequired>() {
        Some(auth) => Error::new(StatusCode::BAD_GATEWAY, "auth_required", auth.to_string()),
        None => Error::engine(error.to_string()),
    })?;
    if let Some(agent) = agent.filter(|agent| field(agent, "engine_id") == id) {
        let started = match chat::welcome(&daemon, agent, space).await {
            Ok(started) => started,
            Err(error) if error.1 == "budget_exhausted" => false,
            Err(error) => return Err(error),
        };
        result["welcome_started"] = json!(started);
    }
    Ok(json_response(StatusCode::OK, result))
}

pub async fn get_space(db: &mut SqliteConnection, id: &str) -> Result<(Value, i64)> {
    let (space, version) = application::spaces::spaces::get(&mut within(db), id).await?;
    Ok((space.raw, version))
}

/// Picking a lead from outside the space adds it to the space.
pub(crate) async fn join_space(
    db: &mut SqliteConnection,
    space: &mut Value,
    agent: &str,
) -> Result<()> {
    let mut session = within(db);
    let (mut found, _) = session.space(field(space, "id")).await?;
    application::spaces::spaces::join(&mut session, &mut found, agent).await?;
    *space = Session::<&mut SqliteConnection, ActivityLog>::space_record(&found);
    Ok(())
}

pub(crate) async fn ensure_can_lead(db: &mut SqliteConnection, agent: &str) -> Result<()> {
    Ok(application::spaces::spaces::ensure_can_lead(&mut within(db), agent).await?)
}

pub(crate) async fn create_space_in(tx: &mut SqliteConnection, input: &Value) -> Result<Value> {
    Ok(application::spaces::spaces::create_in(&mut within(tx), input).await?)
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

pub(crate) fn worktree_live(worktree: &Value) -> bool {
    repos::worktree_live(worktree["external"] == true, field(worktree, "path"))
}

pub(crate) use repos::{
    parse_live_worktree_branches, prunable_worktree_paths, remove_stale_studio_worktree_entry,
};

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

async fn tree(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    _req: Request,
) -> Result<Response> {
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let (mut space, _) = get_space(&mut tx, &id).await?;
    space["spend"] = ops::spend(&mut tx, Some(&id), None).await?;
    let mut sessions = store::list(&mut tx, "session", Some(&id)).await?;
    for session in &mut sessions {
        *session = super::session::summary(&mut tx, &daemon, session.take()).await?;
    }
    let mut repos = vec![];
    let mut other = vec![];
    let mut attached_worktrees = std::collections::HashSet::new();
    for source in store::list(&mut tx, "source", Some(&id)).await? {
        if source["kind"] != "repo" {
            other.push(source);
            continue;
        }
        let mut worktrees = store::list(&mut tx, "worktree", Some(field(&source, "id"))).await?;
        // A folder removed outside Studio (an agent's `git worktree remove`) leaves its record behind.
        worktrees.retain(worktree_live);
        for worktree in &mut worktrees {
            let id = worktree["id"].clone();
            if let Some(id_str) = id.as_str() {
                attached_worktrees.insert(id_str.to_owned());
            }
            worktree["sessions"] = json!(
                sessions
                    .iter()
                    .filter(|session| session["worktree_id"] == id)
                    .collect::<Vec<_>>()
            );
        }
        repos.push(json!({"source":source,"worktrees":worktrees}));
    }
    let loose = sessions
        .into_iter()
        .filter(|session| {
            session["worktree_id"]
                .as_str()
                .is_none_or(|id| !attached_worktrees.contains(id))
        })
        .collect::<Vec<_>>();
    Ok(snapshot(
        json!({"space":space,"repos":repos,"other_sources":other,"loose_sessions":loose}),
        seq,
        None,
    ))
}
