use axum::http::StatusCode;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};
use std::path::Path;

use super::{
    Error, Result, body,
    device::auth,
    json_response, required, snapshot,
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
}

async fn summary(db: &mut SqliteConnection, daemon: &Daemon, mut row: Value) -> Result<Value> {
    let id = field(&row, "id").to_owned();
    let (count,snippet,time): (i64, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT count(*),(SELECT json_extract(data,'$.parts[0].text') FROM messages WHERE chat_id=? ORDER BY seq DESC LIMIT 1),
         (SELECT json_extract(data,'$.created_at') FROM messages WHERE chat_id=? ORDER BY seq DESC LIMIT 1) FROM messages WHERE chat_id=?")
        .bind(&id).bind(&id).bind(&id).fetch_one(db).await?;
    row["session_id"] = row["id"].clone();
    row["messages"] = json!(count);
    row["snippet"] = json!(snippet.map(|text| text.chars().take(240).collect::<String>()));
    row["last_message_at"] = json!(time);
    row["busy"] = json!(daemon.turns.busy(&id));
    Ok(row)
}

async fn list(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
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

async fn get(daemon: Inject<Daemon>, Params(id): Params<String>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let (data, _) = store::get(&mut tx, "session", &id).await?;
    workspace::get_space(&mut tx, field(&data, "space_id")).await?;
    Ok(snapshot(summary(&mut tx, &daemon, data).await?, seq, None))
}

fn lead(space: &Value, explicit: Option<&str>) -> Result<String> {
    let lead = explicit.unwrap_or_else(|| field(space, "lead_agent_id"));
    if lead.is_empty()
        || !space["agent_ids"]
            .as_array()
            .is_some_and(|ids| ids.iter().any(|id| id == lead))
    {
        return Err(Error::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "outside_space",
            "Pick a lead agent from this space",
        ));
    }
    Ok(lead.into())
}

async fn create(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let input = body(&req)?;
    let mode = required(&input, "mode", 12)?;
    if !matches!(mode, "none" | "branch" | "reuse" | "checkout") {
        return Err(Error::invalid("Unknown session mode"));
    }
    let title = field(&input, "title").trim();
    if title.chars().count() > 120 {
        return Err(Error::invalid("Title is limited to 120 characters"));
    }
    let session_id = store::id("ses");
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (space, _) = workspace::get_space(&mut tx, &id).await?;
    let mut session = json!({"id":session_id,"space_id":id,"mode":mode,"lead_agent_id":lead(&space,input["lead_agent_id"].as_str())?,
        "worktree_id":null,"participants":space["agent_ids"],"goal_id":null,"updated_at":store::now(),
        "title":if title.is_empty() {"New session"} else {title},"derived_title":title.is_empty()});
    let mut cleanup = None;
    let result = async {
        if mode != "none" {
            let (worktree, created) =
                worktree(&mut tx, &daemon, &input, &id, &session_id, mode).await?;
            cleanup = created;
            session["worktree_id"] = worktree["id"].clone();
            session["source_id"] = worktree["source_id"].clone();
        }
        store::add(&mut tx, "session", &id, &session).await?;
        hub::emit(&mut tx, &format!("space:{id}"), "session.created", &session).await?;
        tx.commit().await?;
        Ok::<_, Error>(())
    }
    .await;
    if let (Err(_), Some((repo, path, branch))) = (&result, cleanup) {
        let _ = git(Path::new(&repo), &["worktree", "remove", "--", &path]).await;
        let _ = git(Path::new(&repo), &["branch", "-D", "--", &branch]).await;
    }
    result?;
    hub::notify(&daemon);
    Ok(json_response(StatusCode::CREATED, session))
}

type Cleanup = Option<(String, String, String)>;

async fn worktree(
    db: &mut SqliteConnection,
    daemon: &Daemon,
    input: &Value,
    space: &str,
    session: &str,
    mode: &str,
) -> Result<(Value, Cleanup)> {
    let source_id = required(input, "source_id", 64)?;
    let (source, _) = store::get(db, "source", source_id).await?;
    if source["space_id"] != space || source["kind"] != "repo" {
        return Err(Error::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "outside_space",
            "Pick a repository attached to this space",
        ));
    }
    if mode == "reuse" {
        let (worktree, _) = store::get(db, "worktree", required(input, "worktree_id", 64)?).await?;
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
        return Ok((worktree, None));
    }
    let repo = field(&source, "path");
    let repo_path = Path::new(repo);
    let id = store::id("wt");
    let (branch, path, base, cleanup) = if mode == "checkout" {
        let branch = required(input, "branch", 255)?.to_owned();
        if git(repo_path, &["branch", "--show-current"]).await? != branch {
            return Err(Error::conflict("Switch to the requested branch first"));
        }
        for tree in store::list(db, "worktree", Some(source_id)).await? {
            if tree["external"] == true && tree["branch"] == branch {
                return Ok((tree, None));
            }
        }
        (
            branch,
            repo.to_owned(),
            git(repo_path, &["rev-parse", "HEAD"]).await?,
            None,
        )
    } else {
        let branch = input["branch"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("legos/{session}"));
        git(repo_path, &["check-ref-format", "--branch", &branch]).await?;
        let base = input["from_branch"]
            .as_str()
            .unwrap_or_else(|| field(&source, "base_branch"));
        let reference = if base.is_empty() {
            "HEAD".to_owned()
        } else {
            format!("refs/heads/{base}")
        };
        let sha = git(
            repo_path,
            &[
                "rev-parse",
                "--verify",
                "--end-of-options",
                &format!("{reference}^{{commit}}"),
            ],
        )
        .await?;
        let parent = daemon.config.data.join("worktrees");
        tokio::fs::create_dir_all(&parent).await?;
        let path = parent.join(&id).to_string_lossy().into_owned();
        git(
            repo_path,
            &["worktree", "add", "-b", &branch, "--", &path, &sha],
        )
        .await?;
        let cleanup = Some((repo.to_owned(), path.clone(), branch.clone()));
        (branch, path, sha, cleanup)
    };
    let tree = json!({"id":id,"source_id":source_id,"kind":"session","session_id":session,"branch":branch,
        "path":path,"external":mode=="checkout","state":"active","base_sha":base,"changed_files":0});
    if let Err(error) = store::add(db, "worktree", source_id, &tree).await {
        if let Some((repo, path, branch)) = cleanup {
            let _ = git(Path::new(&repo), &["worktree", "remove", "--", &path]).await;
            let _ = git(Path::new(&repo), &["branch", "-D", "--", &branch]).await;
        }
        return Err(error);
    }
    Ok((tree, cleanup))
}

async fn update(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let input = body(&req)?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut data, _) = store::get(&mut tx, "session", &id).await?;
    let space_id = field(&data, "space_id").to_owned();
    let (space, _) = workspace::get_space(&mut tx, &space_id).await?;
    if let Some(agent) = input["lead_agent_id"].as_str() {
        if daemon.turns.busy(&id) {
            return Err(Error::conflict(
                "Stop the current turn before changing the lead",
            ));
        }
        data["lead_agent_id"] = json!(lead(&space, Some(agent))?);
    }
    if input.get("title").is_some() {
        data["title"] = json!(required(&input, "title", 120)?);
        data["derived_title"] = json!(false);
    }
    data["updated_at"] = json!(store::now());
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
