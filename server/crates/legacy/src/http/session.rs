use axum::http::StatusCode;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};
use std::path::Path;

use infrastructure::chat::worktrees;

use super::{
    Error, Result, body, json_response, required, snapshot,
    workspace::{self, git},
};
use crate::{
    Daemon, hub,
    store::{self, field},
};

pub fn routes(route: &mut Router) {
    route.get("/spaces/{id}/sessions", list);
    route.post("/spaces/{id}/sessions", create);
    route.get("/sessions/{id}", get);
    route.patch("/sessions/{id}", update);
    route.post("/sessions/{id}/fork", fork);
}

pub(super) async fn summary(
    db: &mut SqliteConnection,
    daemon: &Daemon,
    mut row: Value,
) -> Result<Value> {
    let id = field(&row, "id").to_owned();
    let (count,snippet,time): (i64, Option<String>, Option<String>) = sqlx::query_as(
        "WITH shown AS (SELECT seq,data FROM messages WHERE chat_id=? AND json_extract(data,'$.withdrawn') IS NOT 1)
         SELECT count(*),(SELECT json_extract(data,'$.parts[0].text') FROM shown ORDER BY seq DESC LIMIT 1),
         (SELECT json_extract(data,'$.created_at') FROM shown ORDER BY seq DESC LIMIT 1) FROM shown")
        .bind(&id).fetch_one(&mut *db).await?;
    row["session_id"] = row["id"].clone();
    row["messages"] = json!(count);
    row["snippet"] = json!(snippet.map(|text| text.chars().take(240).collect::<String>()));
    row["last_message_at"] = json!(time);
    if let Some(worktree_id) = row["worktree_id"].as_str() {
        let live = match store::get(db, "worktree", worktree_id).await {
            Ok((tree, _)) => workspace::worktree_live(&tree),
            Err(_) => false,
        };
        if !live {
            row["in_history"] = json!(true);
        }
    }
    let needs: i64 = sqlx::query_scalar("SELECT count(*) FROM entities WHERE kind='permission' AND parent=? AND json_extract(data,'$.state')='pending'")
        .bind(&id).fetch_one(db).await?;
    row["needs"] = json!(needs);
    row["busy"] = json!(daemon.turns.busy(&id));
    if row["in_history"].is_null() {
        row["in_history"] = json!(false);
    }
    Ok(row)
}

async fn list(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    let (_, limit, _) = super::page(&req)?;
    let cursor = crate::http::query(&req, "cursor");
    let worktree = crate::http::query(&req, "worktree_id");
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    workspace::get_space(&mut tx, &id).await?;
    let rows: Vec<String> = sqlx::query_scalar("SELECT data FROM entities WHERE kind='session' AND parent=?
        AND (? IS NULL OR id>?) AND (? IS NULL OR json_extract(data,'$.worktree_id')=?) ORDER BY id LIMIT ?")
        .bind(&id).bind(&cursor).bind(&cursor).bind(&worktree).bind(&worktree).bind(limit+1).fetch_all(&mut *tx).await?;
    let mut items = vec![];
    for row in rows.iter().take(limit as usize) {
        items.push(summary(&mut tx, &daemon, store::parse(row)?).await?);
    }
    let next = if rows.len() > items.len() {
        items.last().map(|item| item["id"].clone())
    } else {
        None
    };
    Ok(snapshot(
        json!({"items":items,"next_cursor":next}),
        seq,
        None,
    ))
}

async fn get(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    _req: Request,
) -> Result<Response> {
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let (data, _) = store::get(&mut tx, "session", &id).await?;
    workspace::get_space(&mut tx, field(&data, "space_id")).await?;
    Ok(snapshot(summary(&mut tx, &daemon, data).await?, seq, None))
}

fn lead(space: &Value, explicit: Option<&str>) -> Result<String> {
    let lead = explicit.unwrap_or_else(|| field(space, "lead_agent_id"));
    if lead.is_empty() {
        return Err(Error::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "outside_space",
            "Pick a lead agent",
        ));
    }
    Ok(lead.into())
}

async fn create(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    let input = body(&req)?;
    let mode = required(&input, "mode", 12)?;
    if !matches!(mode, "none" | "branch" | "existing" | "reuse" | "checkout") {
        return Err(Error::invalid("Unknown session mode"));
    }
    let title = field(&input, "title").trim();
    if title.chars().count() > 120 {
        return Err(Error::invalid("Title is limited to 120 characters"));
    }
    let session = laravel::task::spawn(async move { create_session(&daemon, &id, &input).await })
        .await
        .map_err(|_| Error::internal())??;
    Ok(json_response(StatusCode::CREATED, session))
}

async fn create_session(daemon: &Daemon, space_id: &str, input: &Value) -> Result<Value> {
    let session_id = store::id("ses");
    let mode = field(input, "mode");
    let source = if mode == "none" {
        None
    } else {
        let mut db = store::connection().await?;
        let (space, _) = workspace::get_space(&mut db, space_id).await?;
        workspace::ensure_can_lead(&mut db, &lead(&space, input["lead_agent_id"].as_str())?)
            .await?;
        let source_id = required(input, "source_id", 64)?;
        Some(repository(&mut db, space_id, source_id).await?)
    };
    let prepared = match source.as_ref() {
        Some(source) => Some(prepare_worktree(daemon, source, input, &session_id, mode).await?),
        None => None,
    };

    let result = {
        let _paths = daemon.terminal_paths.lock().await;
        commit_session(
            space_id,
            &session_id,
            input,
            source.as_ref(),
            prepared.as_ref(),
        )
        .await
    };
    if result.is_err() {
        discard_worktree(source.as_ref(), prepared.as_ref()).await;
    }
    if result.is_ok() {
        hub::notify(daemon);
    }
    result
}

pub(crate) async fn repository(
    db: &mut SqliteConnection,
    space: &str,
    source: &str,
) -> Result<Value> {
    let (source, _) = store::get(db, "source", source).await?;
    if source["space_id"] != space || source["kind"] != "repo" {
        return Err(Error::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "outside_space",
            "Pick a repository attached to this space",
        ));
    }
    Ok(source)
}

pub(crate) use infrastructure::chat::worktrees::PreparedWorktree;

/// Git of `spaces`, as chat asks for it.
struct SpaceGit;

impl worktrees::Git for SpaceGit {
    async fn git(&self, repo: &Path, args: &[&str]) -> domain::Result<String> {
        git(repo, args)
            .await
            .map_err(|error| domain::Error::new(domain::Kind::Validation, error.2))
    }
    fn live_branches(&self, porcelain: &str) -> std::collections::HashSet<String> {
        workspace::parse_live_worktree_branches(porcelain)
    }
    fn prunable(&self, porcelain: &str, branch: &str) -> Vec<std::path::PathBuf> {
        workspace::prunable_worktree_paths(porcelain, branch)
    }
    async fn remove_stale(&self, repo: &Path, worktree: &Path) {
        workspace::remove_stale_studio_worktree_entry(repo, worktree).await
    }
}

pub(crate) async fn prepare_worktree(
    daemon: &Daemon,
    source: &Value,
    input: &Value,
    session: &str,
    mode: &str,
) -> Result<PreparedWorktree> {
    let data = &daemon.config.data;
    Ok(worktrees::prepare_worktree(&SpaceGit, data, source, input, session, mode).await?)
}

/// Undoes `prepare_worktree` when the session was not committed.
pub(crate) async fn discard_worktree(source: Option<&Value>, prepared: Option<&PreparedWorktree>) {
    worktrees::discard_worktree(&SpaceGit, source, prepared).await
}

#[cfg(test)]
pub(crate) async fn remove_new_worktree(repo: &Path, tree: &Value, delete_branch: bool) {
    worktrees::remove_new_worktree(&SpaceGit, repo, tree, delete_branch).await
}

async fn commit_session(
    id: &str,
    session_id: &str,
    input: &Value,
    source: Option<&Value>,
    prepared: Option<&PreparedWorktree>,
) -> Result<Value> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let session = insert_session(
        &mut tx,
        id,
        session_id,
        input,
        source,
        prepared,
        &Value::Null,
    )
    .await?;
    tx.commit().await?;
    Ok(session)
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
    let (mut space, _) = workspace::get_space(tx, id).await?;
    let lead_agent_id = lead(&space, input["lead_agent_id"].as_str())?;
    workspace::join_space(tx, &mut space, &lead_agent_id).await?;
    let title = field(input, "title").trim();
    let mode = field(input, "mode");
    let mut session = json!({"id":session_id,"space_id":id,"mode":mode,"lead_agent_id":lead_agent_id,
        "worktree_id":null,"participants":space["agent_ids"],"goal_id":null,"updated_at":store::now(),
        "title":if title.is_empty() {"New session"} else {title},"derived_title":title.is_empty(),"in_history":false});
    if let (Some(source), Some(prepared)) = (source, prepared) {
        let source_id = field(source, "id");
        let current = repository(tx, id, source_id).await?;
        if current["path"] != source["path"] {
            return Err(Error::conflict(
                "The repository path changed during session creation",
            ));
        }
        let tree = persist_worktree(tx, source_id, prepared).await?;
        session["worktree_id"] = tree["id"].clone();
        session["source_id"] = tree["source_id"].clone();
    }
    for (key, value) in extra.as_object().into_iter().flatten() {
        session[key] = value.clone();
    }
    store::add(tx, "session", id, &session).await?;
    hub::emit(tx, &format!("space:{id}"), "session.created", &session).await?;
    Ok(session)
}

async fn persist_worktree(
    db: &mut SqliteConnection,
    source_id: &str,
    prepared: &PreparedWorktree,
) -> Result<Value> {
    let new = match prepared {
        PreparedWorktree::Reuse(id) => {
            let (worktree, _) = store::get(db, "worktree", id).await?;
            if worktree["source_id"] != source_id
                || worktree["external"] == true
                || worktree["state"] != "active"
            {
                return Err(Error::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "outside_space",
                    "Pick an active worktree from this repository",
                ));
            }
            if !Path::new(field(&worktree, "path")).is_dir() {
                return Err(Error::conflict("The worktree is no longer available"));
            }
            return Ok(worktree);
        }
        PreparedWorktree::Checkout(tree) => {
            if let Some(existing) = store::list(db, "worktree", Some(source_id))
                .await?
                .into_iter()
                .find(|item| {
                    item["external"] == true
                        && item["branch"] == tree["branch"]
                        && item["state"] == "active"
                })
            {
                return Ok(existing);
            }
            tree
        }
        PreparedWorktree::Branch(tree) | PreparedWorktree::Existing(tree) => tree,
    };
    store::add(db, "worktree", source_id, new).await?;
    Ok(new.clone())
}

async fn fork(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    let input = body(&req)?;
    let message_id = required(&input, "message_id", 64)?;
    let _paths = daemon.terminal_paths.lock().await;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (source, _) = store::get(&mut tx, "session", &id).await?;
    let space_id = field(&source, "space_id").to_owned();
    workspace::get_space(&mut tx, &space_id).await?;
    if let Some(worktree_id) = source["worktree_id"].as_str() {
        let (tree, _) = store::get(&mut tx, "worktree", worktree_id).await?;
        if tree["state"] != "active" || !workspace::worktree_live(&tree) {
            return Err(Error::conflict(
                "This session's worktree is no longer available",
            ));
        }
    }
    let last: i64 = sqlx::query_scalar("SELECT seq FROM messages WHERE id=? AND chat_id=?")
        .bind(message_id)
        .bind(&id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(Error::not_found)?;
    let fork_id = store::id("ses");
    let title: String = field(&source, "title").chars().take(113).collect();
    let mut session = json!({"id":fork_id,"space_id":space_id,"mode":source["mode"],"lead_agent_id":source["lead_agent_id"],
        "worktree_id":source["worktree_id"],"participants":source["participants"],"goal_id":null,"updated_at":store::now(),
        "title":format!("{title} (fork)"),"derived_title":false,"in_history":false});
    // Named one by one: a link to other work on the source, such as a handoff, must not follow the copy.
    for key in ["source_id", "model", "effort", "access"] {
        if !source[key].is_null() {
            session[key] = source[key].clone();
        }
    }
    store::add(&mut tx, "session", &space_id, &session).await?;
    let rows: Vec<String> =
        sqlx::query_scalar("SELECT data FROM messages WHERE chat_id=? AND seq<=? ORDER BY seq")
            .bind(&id)
            .bind(last)
            .fetch_all(&mut *tx)
            .await?;
    for row in rows {
        let mut message = store::parse(&row)?;
        if message["withdrawn"] == true
            || matches!(field(&message, "state"), "queued" | "streaming")
        {
            continue;
        }
        // A copied card would let the same proposal or permission be answered from two chats.
        if let Some(parts) = message["parts"].as_array_mut() {
            parts.retain(|part| part["type"] != "card");
            if parts.is_empty() {
                continue;
            }
        }
        message["id"] = json!(store::id("msg"));
        message["session_id"] = json!(fork_id);
        sqlx::query("INSERT INTO messages(id,chat_id,data) VALUES (?,?,?)")
            .bind(field(&message, "id"))
            .bind(&fork_id)
            .bind(message.to_string())
            .execute(&mut *tx)
            .await?;
    }
    hub::emit(
        &mut tx,
        &format!("space:{space_id}"),
        "session.created",
        &session,
    )
    .await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(json_response(StatusCode::CREATED, session))
}

async fn update(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    let input = body(&req)?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut data, _) = store::get(&mut tx, "session", &id).await?;
    let space_id = field(&data, "space_id").to_owned();
    let (mut space, _) = workspace::get_space(&mut tx, &space_id).await?;
    let mut bump_updated = false;
    if let Some(agent) = input["lead_agent_id"].as_str() {
        if daemon.turns.busy(&id) {
            return Err(Error::conflict(
                "Stop the current turn before changing the lead",
            ));
        }
        let agent = lead(&space, Some(agent))?;
        workspace::join_space(&mut tx, &mut space, &agent).await?;
        data["lead_agent_id"] = json!(agent);
        bump_updated = true;
    }
    if input.get("title").is_some() {
        data["title"] = json!(required(&input, "title", 120)?);
        data["derived_title"] = json!(false);
        bump_updated = true;
    }
    if let Some(in_history) = input.get("in_history") {
        let flag = in_history
            .as_bool()
            .ok_or_else(|| Error::invalid("in_history must be a boolean"))?;
        if flag && daemon.turns.busy(&id) {
            return Err(Error::conflict(
                "A running session stays in the sidebar until it finishes",
            ));
        }
        if !flag && let Some(worktree_id) = data["worktree_id"].as_str() {
            let live = match store::get(&mut tx, "worktree", worktree_id).await {
                Ok((tree, _)) => workspace::worktree_live(&tree),
                Err(_) => false,
            };
            if !live {
                return Err(Error::conflict(
                    "This session's worktree is no longer available",
                ));
            }
        }
        data["in_history"] = json!(flag);
    }
    if bump_updated {
        data["updated_at"] = json!(store::now());
    }
    store::save(&mut tx, &data).await?;
    hub::emit(
        &mut tx,
        &format!("space:{space_id}"),
        "session.updated",
        &data,
    )
    .await?;
    hub::emit(&mut tx, &format!("session:{id}"), "session.updated", &data).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(json_response(StatusCode::OK, data))
}
