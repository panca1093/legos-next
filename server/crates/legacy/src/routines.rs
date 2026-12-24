use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use chrono::{DateTime, Datelike, Local, Timelike, Utc};
use domain::work::cron;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::http::{IntoResponse, Response};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::{
    Daemon,
    http::{Error, Result, assert_etag, body, etag, json_response, snapshot, workspace},
    store::{self, field, items},
};

pub fn routes(route: &mut Router) {
    route.get("/spaces/{space_id}/routines", list_routines);
    route.post("/spaces/{space_id}/routines", create_routine);
    route.get("/routines/{routine_id}", get_routine);
    route.patch("/routines/{routine_id}", update_routine);
    route.delete("/routines/{routine_id}", delete_routine);
}

fn matches<Tz: chrono::TimeZone>(spec: &cron::CronSpec, at: &DateTime<Tz>) -> bool {
    spec.matches(cron::When {
        minute: at.minute(),
        hour: at.hour(),
        day: at.day(),
        month: at.month(),
        weekday: at.weekday().num_days_from_sunday(),
    })
}

fn agent_allowed(space: &Value, agent: &Value) -> bool {
    fn ids(list: &Value) -> Option<Vec<&str>> {
        list.as_array()
            .map(|ids| ids.iter().filter_map(Value::as_str).collect())
    }
    cron::routine_may_use(
        field(space, "id"),
        field(agent, "id"),
        ids(&agent["space_ids"]).as_deref(),
        ids(&space["agent_ids"]).as_deref(),
    )
}

async fn validate_routine(db: &mut SqliteConnection, mut v: Value) -> Result<Value> {
    let title = field(&v, "title").trim().to_owned();
    let brief = field(&v, "brief").to_owned();
    cron::routine_text(&title, &brief)?;
    cron::parse(field(&v, "cron"))?;
    let agent_id = field(&v, "agent_id").to_owned();
    let (agent, _) = store::get(db, "agent", &agent_id)
        .await
        .map_err(|_| Error::invalid("agent_id must identify an existing agent"))?;
    let (space, _) = workspace::get_space(db, field(&v, "space_id")).await?;
    if !agent_allowed(&space, &agent) {
        return Err(Error::invalid(
            "agent_id must identify an agent allowed in this space",
        ));
    }
    let session_id = field(&v, "session_id").to_owned();
    if !session_id.is_empty() {
        let (mut session, _) = store::get(db, "session", &session_id).await?;
        session["lead_agent_id"] = json!(agent_id);
        session["participants"] = json!([agent_id]);
        store::save(db, &session).await?;
    }
    if !v["enabled"].is_boolean() {
        v["enabled"] = json!(true);
    }
    v["title"] = json!(title);
    v["brief"] = json!(brief);
    Ok(v)
}

async fn list_routines(Params(space_id): Params<String>, _req: Request) -> Result<Response> {
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    workspace::get_space(&mut tx, &space_id).await?;
    let rows = store::list(&mut tx, "routine", Some(&space_id)).await?;
    Ok(snapshot(items(rows), seq, None))
}

async fn create_routine(Params(space_id): Params<String>, req: Request) -> Result<Response> {
    let input = body(&req)?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (space, _) = store::get(&mut tx, "space", &space_id).await?;
    if space["archived"] == true {
        return Err(Error::conflict("Space is archived"));
    }
    let now = store::now();
    let id = store::id("rtn");
    let raw = json!({
        "id": id,
        "space_id": space_id,
        "agent_id": input["agent_id"],
        "title": input["title"],
        "brief": input.get("brief").and_then(Value::as_str).unwrap_or(""),
        "cron": input["cron"],
        "enabled": input["enabled"],
        "last_run_at": Value::Null,
        "created_at": now,
    });
    let mut routine = validate_routine(&mut tx, raw).await?;
    let session_id = store::id("ses");
    routine["session_id"] = json!(session_id);
    let session = json!({
        "id": session_id,
        "space_id": space_id,
        "title": routine["title"],
        "mode": "none",
        "lead_agent_id": routine["agent_id"],
        "worktree_id": Value::Null,
        "participants": [routine["agent_id"]],
        "busy": false,
        "updated_at": store::now(),
    });
    store::add(&mut tx, "session", &space_id, &session).await?;
    store::add(&mut tx, "routine", &space_id, &routine).await?;
    store::record_activity(
        &mut tx,
        &space_id,
        "you",
        "routine.created",
        "routine",
        &id,
        Some(&json!({"name": routine["title"]})),
    )
    .await?;
    tx.commit().await?;
    let mut res = json_response(StatusCode::CREATED, routine);
    if let Ok(val) = axum::http::HeaderValue::from_str(&etag(1)) {
        res.headers_mut().insert("etag", val);
    }
    Ok(res)
}

async fn get_routine(Params(routine_id): Params<String>, _req: Request) -> Result<Response> {
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let (data, version) = store::get(&mut tx, "routine", &routine_id).await?;
    Ok(snapshot(data, seq, Some(version)))
}

async fn update_routine(Params(routine_id): Params<String>, req: Request) -> Result<Response> {
    let input = body(&req)?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut current, version) = store::get(&mut tx, "routine", &routine_id).await?;
    assert_etag(req.headers(), version)?;
    for key in ["agent_id", "title", "brief", "cron", "enabled"] {
        if let Some(val) = input.get(key) {
            current[key] = val.clone();
        }
    }
    let updated = validate_routine(&mut tx, current).await?;
    store::save(&mut tx, &updated).await?;
    let seq = store::head(&mut tx).await?;
    tx.commit().await?;
    Ok(snapshot(updated, seq, Some(version + 1)))
}

async fn delete_routine(Params(routine_id): Params<String>, _req: Request) -> Result<Response> {
    let mut db = store::connection().await?;
    let res = sqlx::query("DELETE FROM entities WHERE id = ? AND kind = 'routine'")
        .bind(&routine_id)
        .execute(&mut *db)
        .await?;
    if res.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

pub fn spawn_ticker(daemon: Arc<Daemon>) {
    laravel::task::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(15));
        interval.tick().await;
        loop {
            interval.tick().await;
            if daemon
                .shutting_down
                .load(std::sync::atomic::Ordering::Acquire)
            {
                break;
            }
            let _ = fire_routines(&daemon, Local::now()).await;
        }
    });
}

pub async fn fire_routines<Tz: chrono::TimeZone>(
    daemon: &Arc<Daemon>,
    now: DateTime<Tz>,
) -> Result<()> {
    let occurrence = now
        .with_second(0)
        .and_then(|t| t.with_nanosecond(0))
        .unwrap_or(now);
    let at = occurrence
        .with_timezone(&Utc)
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let routines = {
        let mut db = store::connection().await?;
        store::list(&mut db, "routine", None).await?
    };
    for rt in routines {
        if rt["enabled"] != true {
            continue;
        }
        let Ok(spec) = cron::parse(field(&rt, "cron")) else {
            continue;
        };
        if !matches(&spec, &occurrence) {
            continue;
        }
        let _ = fire_routine(daemon, &rt, &at).await;
    }
    Ok(())
}

async fn fire_routine(daemon: &Arc<Daemon>, rt: &Value, at: &str) -> Result<()> {
    let space_id = field(rt, "space_id");
    let agent_id = field(rt, "agent_id");
    let routine_id = field(rt, "id");
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (space, _) = match store::get(&mut tx, "space", space_id).await {
        Ok(found) if found.0["archived"] != true => found,
        _ => return Ok(()),
    };
    let Ok((agent, _)) = store::get(&mut tx, "agent", agent_id).await else {
        return Ok(());
    };
    if !agent_allowed(&space, &agent) {
        return Ok(());
    }
    let res = sqlx::query(
        "UPDATE entities
         SET data = json_set(data, '$.last_run_at', ?)
         WHERE id = ? AND kind = 'routine' AND COALESCE(json_extract(data, '$.last_run_at'), '') < ?",
    )
    .bind(at)
    .bind(routine_id)
    .bind(at)
    .execute(&mut *tx)
    .await?;
    if res.rows_affected() == 0 {
        return Ok(());
    }
    let goal_id = store::id("gol");
    let now = store::now();
    let goal = json!({
        "id": goal_id,
        "space_id": space_id,
        "session_id": rt["session_id"],
        "title": rt["title"],
        "type": "research",
        "status": "running",
        "phase": "working",
        "reason": Value::Null,
        "proposed_by": agent_id,
        "limits": {},
        "used": {"minutes": 0, "tokens": 0},
        "progress": 0,
        "candidate": Value::Null,
        "delivery": Value::Null,
        "outcome": Value::Null,
        "origin": {"routine_id": routine_id},
        "started_at": now,
        "closed_at": Value::Null,
        "created_at": now,
    });
    let issue_id = store::id("iss");
    let issue = json!({
        "id": issue_id,
        "goal_id": goal_id,
        "space_id": space_id,
        "n": 0,
        "key": "run",
        "parent_id": Value::Null,
        "escalates": Value::Null,
        "source_id": Value::Null,
        "worktree_id": Value::Null,
        "wake_reason": "schedule",
        "agent_id": agent_id,
        "kind": "read",
        "title": rt["title"],
        "brief": rt["brief"],
        "status": "todo",
        "run_id": Value::Null,
        "reason": Value::Null,
        "attempt": 0,
        "report": Value::Null,
        "review_notes": [],
        "blocked_by": [],
        "created_at": now,
    });
    store::add(&mut tx, "goal", space_id, &goal).await?;
    store::add(&mut tx, "issue", &goal_id, &issue).await?;
    store::record_activity(
        &mut tx,
        space_id,
        "daemon",
        "routine.fired",
        "routine",
        routine_id,
        Some(&json!({"goal_id": goal_id, "issue_id": issue_id})),
    )
    .await?;
    tx.commit().await?;
    crate::hub::notify(daemon);
    crate::goal::spawn(daemon.clone(), goal_id);
    Ok(())
}
