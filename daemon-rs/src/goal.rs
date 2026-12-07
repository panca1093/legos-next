use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::{
    Daemon,
    chat::{self, Chat, Kind},
    http::{self, Error, Result, device::auth, json_response, snapshot, workspace},
    hub,
    mcp::Scope,
    store::{self, field},
    turn,
};

pub fn routes(route: &mut Router) {
    route.get("/goals", workspace_goals);
    route.get("/spaces/{id}/goals", space_goals);
    route.get("/goals/{id}", get_goal);
    route.patch("/goals/{id}", edit_goal);
    route.post("/goals/{id}/start", start);
    route.post("/goals/{id}/decline", decline);
    route.post("/goals/{id}/cancel", cancel);
    route.post("/goals/{id}/limits", limits);
    route.post("/goals/{id}/accept", accept);
    route.post("/goals/{id}/publish", publish);
    route.post("/goals/{id}/reopen", reopen);
    route.post("/goals/{id}/review-notes/{note}/resolve", resolve_note);
    route.post("/checks/{id}/rerun", rerun);
    route.get("/spaces/{id}/issues", space_issues);
    route.get("/issues/{id}", get_issue);
    route.get("/issues/{id}/comments", comments);
    route.post("/issues/{id}/comments", comment);
    route.get("/issues/{id}/runs", runs);
    route.post("/issues/{id}/cancel", cancel_issue);
    route.post("/issues/{id}/retry", retry_issue);
}

const GOAL: &[(&str, &[&str])] = &[
    ("proposed", &["running", "discarded"]),
    ("running", &["review", "discarded"]),
    ("review", &["running", "done", "discarded"]),
];
const ISSUE: &[(&str, &[&str])] = &[
    ("todo", &["in_progress", "in_review", "cancelled"]),
    ("in_progress", &["done", "blocked", "cancelled", "todo"]),
    ("in_review", &["done", "blocked", "cancelled"]),
    ("blocked", &["todo", "cancelled"]),
];

fn allowed(table: &[(&str, &[&str])], from: &str, to: &str) -> bool {
    table
        .iter()
        .any(|(state, next)| *state == from && next.contains(&to))
}

fn plan_error(detail: impl Into<String>) -> Error {
    Error::new(StatusCode::UNPROCESSABLE_ENTITY, "plan_invalid", detail)
}

fn text<'a>(value: &'a Value, keys: &[&str]) -> &'a str {
    keys.iter()
        .map(|key| field(value, key))
        .find(|text| !text.is_empty())
        .unwrap_or_default()
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item.as_str().map(str::to_owned))
        .collect()
}

async fn agent_for(
    db: &mut SqliteConnection,
    space: &Value,
    name: &str,
    needs_mcp: bool,
) -> Result<Value> {
    let roster = store::list(db, "agent", None).await?;
    let agent = roster
        .into_iter()
        .find(|agent| field(agent, "id") == name || field(agent, "name").eq_ignore_ascii_case(name))
        .ok_or_else(|| plan_error(format!("unknown agent {name:?}")))?;
    if !space["agent_ids"]
        .as_array()
        .is_some_and(|ids| ids.contains(&agent["id"]))
    {
        return Err(plan_error(format!(
            "agent {name:?} is not allowed in this space"
        )));
    }
    if needs_mcp && field(&agent, "engine_id") == "eng_pi" {
        return Err(plan_error(format!(
            "agent {name:?} runs on an engine without MCP over HTTP and cannot review"
        )));
    }
    Ok(agent)
}

pub async fn normalize(db: &mut SqliteConnection, space_id: &str, input: &Value) -> Result<Value> {
    let (space, _) = workspace::get_space(db, space_id).await?;
    let title = input["title"].as_str().map(str::trim).unwrap_or_default();
    let issues = input["issues"].as_array().map_or(&[][..], Vec::as_slice);
    if title.is_empty() || title.chars().count() > 200 || issues.is_empty() {
        return Err(plan_error("a plan needs a title and at least one issue"));
    }
    let minutes = input["limits"]["minutes"].as_i64().unwrap_or(30);
    let tokens = input["limits"]["tokens"].as_i64().unwrap_or(80_000);
    if !(1..=24 * 60).contains(&minutes) || !(1..=10_000_000).contains(&tokens) {
        return Err(plan_error(
            "limits out of range: minutes 1-1440, tokens 1-10000000",
        ));
    }
    let repos: Vec<Value> = store::list(db, "source", Some(space_id))
        .await?
        .into_iter()
        .filter(|source| source["kind"] == "repo")
        .collect();
    let mut checks = vec![];
    for check in input["checks"].as_array().into_iter().flatten() {
        let kind = field(check, "kind");
        let spec = if check["spec"].is_object() {
            check["spec"].clone()
        } else {
            json!({})
        };
        match kind {
            "command" if field(&spec, "run").trim().is_empty() => {
                return Err(plan_error(
                    "a command check needs spec.run, the shell command to run",
                ));
            }
            "http" if field(&spec, "url").is_empty() => {
                return Err(plan_error("an http check needs spec.url"));
            }
            "review" if !field(&spec, "agent").is_empty() => {
                agent_for(db, &space, field(&spec, "agent"), true).await?;
            }
            "command" | "http" | "review" => {}
            _ => return Err(plan_error(format!("unknown check kind {kind:?}"))),
        }
        checks.push(json!({"kind":kind,"spec":spec,"title":check["title"]}));
    }
    let mut planned: Vec<Value> = vec![];
    let mut edit_source = String::new();
    for issue in issues {
        let key = field(issue, "key").trim();
        if key.is_empty() || planned.iter().any(|seen| field(seen, "key") == key) {
            return Err(plan_error(format!(
                "issue keys must be unique and non-empty ({key:?})"
            )));
        }
        let kind = match field(issue, "kind") {
            "" => "edit",
            kind @ ("edit" | "review" | "read") => kind,
            kind => return Err(plan_error(format!("issue {key}: unknown kind {kind:?}"))),
        };
        let agent = agent_for(
            db,
            &space,
            text(issue, &["agent", "agent_id"]),
            kind == "review",
        )
        .await?;
        let wanted = text(issue, &["source", "source_id"]);
        let source = repos
            .iter()
            .find(|repo| field(repo, "id") == wanted || field(repo, "name") == wanted)
            .or_else(|| {
                (wanted.is_empty() && kind == "edit" && repos.len() == 1).then(|| &repos[0])
            });
        if !wanted.is_empty() && source.is_none() {
            return Err(Error::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "outside_space",
                format!("issue {key}: {wanted:?} is not a repo source in this space"),
            ));
        }
        let source_id = source.map_or("", |source| field(source, "id")).to_owned();
        if kind == "edit" {
            if source_id.is_empty() {
                return Err(plan_error(format!(
                    "issue {key}: an edit issue needs a repo source"
                )));
            }
            if !edit_source.is_empty() && edit_source != source_id {
                return Err(plan_error("edit issues may change only one repo"));
            }
            edit_source = source_id.clone();
        }
        planned.push(json!({"key":key,"agent_id":agent["id"],"kind":kind,
            "source_id":(!source_id.is_empty()).then_some(source_id),
            "title":issue["title"].as_str().unwrap_or(key),"brief":field(issue, "brief"),
            "blocked_by":strings(&issue["blocked_by"])}));
    }
    let needs = |key: &str| {
        planned
            .iter()
            .find(|issue| field(issue, "key") == key)
            .map(|issue| strings(&issue["blocked_by"]))
    };
    let mut reach: Vec<(String, Vec<String>)> = vec![];
    for issue in &planned {
        let mut seen: Vec<String> = vec![];
        let mut stack = strings(&issue["blocked_by"]);
        while let Some(next) = stack.pop() {
            let Some(deps) = needs(&next) else {
                return Err(plan_error(format!(
                    "issue {} needs unknown issue {next:?}",
                    field(issue, "key")
                )));
            };
            if next == field(issue, "key") {
                return Err(plan_error(format!(
                    "needs form a cycle through {}",
                    field(issue, "key")
                )));
            }
            if !seen.contains(&next) {
                seen.push(next);
                stack.extend(deps);
            }
        }
        reach.push((field(issue, "key").to_owned(), seen));
    }
    for review in planned.iter().filter(|issue| issue["kind"] == "review") {
        let (_, seen) = reach
            .iter()
            .find(|(key, _)| key == field(review, "key"))
            .ok_or_else(Error::internal)?;
        for edit in planned.iter().filter(|issue| issue["kind"] == "edit") {
            if !seen.iter().any(|key| key == field(edit, "key")) {
                return Err(plan_error(format!(
                    "review issue {} must need editing issue {}",
                    field(review, "key"),
                    field(edit, "key")
                )));
            }
        }
    }
    let has_edit = !edit_source.is_empty();
    let kind = match field(input, "type") {
        kind @ ("code" | "doc" | "research" | "decision" | "ops" | "data") => kind,
        _ if has_edit => "code",
        _ => "research",
    };
    Ok(
        json!({"title":title,"type":kind,"limits":{"minutes":minutes,"tokens":tokens},
        "checks":checks,"issues":planned}),
    )
}

async fn save_plan(db: &mut SqliteConnection, goal: &Value, plan: &Value) -> Result<()> {
    for (n, issue) in plan["issues"].as_array().into_iter().flatten().enumerate() {
        let mut issue = issue.clone();
        let extra = json!({"id":store::id("iss"),"goal_id":goal["id"],"space_id":goal["space_id"],"n":n,
            "parent_id":null,"escalates":null,"worktree_id":null,"status":"todo","run_id":null,
            "reason":null,"attempt":0,"report":null,"review_notes":[]});
        merge(&mut issue, extra);
        store::add(db, "issue", field(goal, "id"), &issue).await?;
    }
    for (n, check) in plan["checks"].as_array().into_iter().flatten().enumerate() {
        let mut check = check.clone();
        merge(
            &mut check,
            json!({"id":store::id("chk"),"n":n,"goal_id":goal["id"],"state":"pending","candidate_sha":null,"evidence":""}),
        );
        store::add(db, "check", field(goal, "id"), &check).await?;
    }
    Ok(())
}

fn merge(target: &mut Value, extra: Value) {
    if let (Some(target), Value::Object(extra)) = (target.as_object_mut(), extra) {
        target.extend(extra);
    }
}

async fn issues_of(db: &mut SqliteConnection, goal: &str) -> Result<Vec<Value>> {
    let mut issues = store::list(db, "issue", Some(goal)).await?;
    issues.sort_by_key(|issue| issue["n"].as_i64().unwrap_or_default());
    Ok(issues)
}

fn public(mut item: Value) -> Value {
    if let Some(object) = item.as_object_mut() {
        object.remove("n");
    }
    item
}

async fn view(db: &mut SqliteConnection, mut goal: Value) -> Result<Value> {
    let id = field(&goal, "id").to_owned();
    let issues = issues_of(db, &id).await?;
    let done = issues
        .iter()
        .filter(|issue| issue["status"] == "done")
        .count();
    goal["progress"] = json!(if issues.is_empty() {
        0.0
    } else {
        done as f64 / issues.len() as f64
    });
    let mut checks = store::list(db, "check", Some(&id)).await?;
    checks.sort_by_key(|check| check["n"].as_i64().unwrap_or_default());
    goal["checks"] = json!(checks.into_iter().map(public).collect::<Vec<_>>());
    goal["issues"] = json!(issues.into_iter().map(public).collect::<Vec<_>>());
    if let Some(started) = goal["started_at"].as_str().and_then(parse_time) {
        let end = goal["closed_at"]
            .as_str()
            .and_then(parse_time)
            .unwrap_or_else(chrono::Utc::now);
        goal["used"]["minutes"] =
            json!(((end - started).num_seconds().max(0) as f64 / 6.0).round() / 10.0);
    }
    Ok(goal)
}

fn parse_time(value: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    chrono::DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|time| time.to_utc())
}

async fn announce(db: &mut SqliteConnection, goal: &Value, events: &[&str]) -> Result<()> {
    let payload = view(db, goal.clone()).await?;
    let chat_topic = if field(goal, "session_id").is_empty() {
        format!("goals:{}", field(goal, "space_id"))
    } else {
        format!("session:{}", field(goal, "session_id"))
    };
    for event in events {
        for topic in [
            format!("goal:{}", field(goal, "id")),
            format!("space:{}", field(goal, "space_id")),
            chat_topic.clone(),
        ] {
            hub::emit(db, &topic, event, &payload).await?;
        }
    }
    Ok(())
}

async fn goal_chat(db: &mut SqliteConnection, goal: &Value) -> Result<Chat> {
    if field(goal, "session_id").is_empty() {
        chat::ensure(db, Kind::Goals, field(goal, "space_id")).await
    } else {
        chat::ensure(db, Kind::Session, field(goal, "session_id")).await
    }
}

async fn say(db: &mut SqliteConnection, goal: &Value, parts: Value) -> Result<()> {
    let chat = goal_chat(db, goal).await?;
    chat::write_message(db, &chat, json!({"kind":"system"}), parts, "completed").await?;
    Ok(())
}

fn words(text: &str) -> Value {
    json!([{"type":"text","text":text}])
}

async fn update_goal(
    daemon: &Daemon,
    id: &str,
    to: Option<&str>,
    events: &[&str],
    change: impl FnOnce(&mut Value),
) -> Result<Value> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut goal, _) = store::get(&mut tx, "goal", id).await?;
    if let Some(to) = to {
        transition(&goal, to)?;
        goal["status"] = json!(to);
    }
    change(&mut goal);
    store::save(&mut tx, &goal).await?;
    announce(&mut tx, &goal, events).await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(goal)
}

fn transition(goal: &Value, to: &str) -> Result<()> {
    if allowed(GOAL, field(goal, "status"), to) {
        Ok(())
    } else {
        Err(Error::conflict(format!(
            "A {} goal cannot become {to}",
            field(goal, "status")
        )))
    }
}

fn drive_state(goal: &mut Value, phase: Option<&str>, reason: Option<&str>) {
    goal["phase"] = json!(phase);
    goal["reason"] = json!(reason);
}

pub async fn propose(daemon: &Daemon, scope: &Scope, args: &Value) -> Result<Value> {
    let space = scope.chat.space().to_owned();
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (agent, _) = store::get(&mut tx, "agent", &scope.agent).await?;
    if agent["can_lead"] != true {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "only a lead agent can propose goals",
        ));
    }
    let plan = normalize(&mut tx, &space, args).await?;
    let latest: Option<String> = sqlx::query_scalar(
        "SELECT id FROM messages WHERE chat_id=? AND json_extract(data,'$.author.kind')='user' ORDER BY seq DESC LIMIT 1",
    )
    .bind(scope.chat.id())
    .fetch_optional(&mut *tx)
    .await?;
    let in_session = scope.chat.kind == Kind::Session;
    let origin = (!in_session).then(|| json!({"goals_chat_message_id":latest}));
    let goal = json!({"id":store::id("gol"),"space_id":space,"session_id":in_session.then(|| scope.chat.id()),
        "title":plan["title"],"type":plan["type"],"status":"proposed","phase":null,"proposed_by":scope.agent,
        "origin":origin,"limits":plan["limits"],"used":{"minutes":0,"tokens":0},"outcome":null,"candidate":null,
        "delivery":null,"fix_rounds":0,"reason":null,"started_at":null,"closed_at":null,"created_at":store::now()});
    store::add(&mut tx, "goal", &space, &goal).await?;
    save_plan(&mut tx, &goal, &plan).await?;
    chat::write_message(
        &mut tx,
        &scope.chat,
        json!({"kind":"system"}),
        json!([{"type":"card","card":"goal_proposal","ref":goal["id"]}]),
        "completed",
    )
    .await?;
    announce(&mut tx, &goal, &["goal.proposed"]).await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(json!({"goal_id":goal["id"],"status":"proposed"}))
}

pub async fn report(daemon: &Daemon, scope: &Scope, args: &Value) -> Result<Value> {
    let status = field(args, "status");
    if !matches!(status, "done" | "blocked") || field(args, "summary").is_empty() {
        return Err(Error::invalid(
            "status done|blocked and a summary are required",
        ));
    }
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut issue, _) = store::get(&mut tx, "issue", scope.chat.id()).await?;
    if !matches!(field(&issue, "status"), "in_progress" | "in_review") {
        return Err(Error::conflict("The issue is not running"));
    }
    let mut notes = vec![];
    for note in args["notes"].as_array().into_iter().flatten().take(50) {
        notes.push(json!({"id":store::id("note"),"file":field(note,"file"),"line":note["line"].as_i64().unwrap_or(0),
            "text":field(note,"text"),"state":"open"}));
    }
    issue["report"] = json!({"status":status,"summary":field(args,"summary"),"reason":field(args,"reason"),
        "verdict":field(args,"verdict")});
    issue["review_notes"] = json!(notes);
    store::save(&mut tx, &issue).await?;
    announce_issue(&mut tx, &issue).await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(json!({"recorded":true}))
}

async fn announce_issue(db: &mut SqliteConnection, issue: &Value) -> Result<()> {
    for topic in [
        format!("goal:{}", field(issue, "goal_id")),
        format!("space:{}", field(issue, "space_id")),
    ] {
        hub::emit(db, &topic, "issue.updated", &public(issue.clone())).await?;
    }
    let (goal, _) = store::get(db, "goal", field(issue, "goal_id")).await?;
    announce(db, &goal, &["goal.updated"]).await
}

async fn set_issue(
    daemon: &Daemon,
    id: &str,
    to: &str,
    change: impl FnOnce(&mut Value),
) -> Result<Value> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut issue, _) = store::get(&mut tx, "issue", id).await?;
    if !allowed(ISSUE, field(&issue, "status"), to) {
        return Err(Error::conflict(format!(
            "A {} issue cannot become {to}",
            field(&issue, "status")
        )));
    }
    issue["status"] = json!(to);
    change(&mut issue);
    store::save(&mut tx, &issue).await?;
    announce_issue(&mut tx, &issue).await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(issue)
}

async fn set_check(daemon: &Daemon, id: &str, change: impl FnOnce(&mut Value)) -> Result<()> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut check, _) = store::get(&mut tx, "check", id).await?;
    change(&mut check);
    store::save(&mut tx, &check).await?;
    hub::emit(
        &mut tx,
        &format!("goal:{}", field(&check, "goal_id")),
        "check.updated",
        &check,
    )
    .await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(())
}

async fn add_issue(daemon: &Daemon, goal: &Value, spec: Value) -> Result<Value> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let next = issues_of(&mut tx, field(goal, "id"))
        .await?
        .iter()
        .map(|issue| issue["n"].as_i64().unwrap_or_default())
        .max()
        .map_or(0, |n| n + 1);
    let mut issue = spec;
    merge(
        &mut issue,
        json!({"id":store::id("iss"),"goal_id":goal["id"],"space_id":goal["space_id"],"n":next,"parent_id":null,
            "escalates":null,"worktree_id":null,"status":"todo","run_id":null,"reason":null,"attempt":0,
            "report":null,"review_notes":[],"blocked_by":[]}),
    );
    store::add(&mut tx, "issue", field(goal, "id"), &issue).await?;
    announce_issue(&mut tx, &issue).await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(issue)
}

async fn space_goals(Params(id): Params<String>, req: Request) -> Result<Response> {
    list_goals(req, Some(id)).await
}
async fn workspace_goals(req: Request) -> Result<Response> {
    let space = http::query(&req, "space_id");
    list_goals(req, space).await
}

async fn list_goals(req: Request, space: Option<String>) -> Result<Response> {
    auth(req.headers()).await?;
    let status = http::query(&req, "status");
    let kind = http::query(&req, "type");
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    if let Some(space) = &space {
        workspace::get_space(&mut tx, space).await?;
    }
    let mut items = vec![];
    for goal in store::list(&mut tx, "goal", space.as_deref()).await? {
        if status
            .as_deref()
            .is_none_or(|status| field(&goal, "status") == status)
            && kind
                .as_deref()
                .is_none_or(|kind| field(&goal, "type") == kind)
        {
            items.push(view(&mut tx, goal).await?);
        }
    }
    Ok(snapshot(store::items(items), seq, None))
}

async fn get_goal(Params(id): Params<String>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let (goal, version) = store::get(&mut tx, "goal", &id).await?;
    Ok(snapshot(view(&mut tx, goal).await?, seq, Some(version)))
}

async fn edit_goal(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let input = http::body(&req)?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut goal, version) = store::get(&mut tx, "goal", &id).await?;
    http::assert_etag(req.headers(), version)?;
    if goal["status"] != "proposed" {
        return Err(Error::conflict("Only a proposed goal can be edited"));
    }
    let mut merged = input.clone();
    if merged.get("limits").is_none() {
        merged["limits"] = goal["limits"].clone();
    }
    if merged.get("type").is_none() {
        merged["type"] = goal["type"].clone();
    }
    let plan = normalize(&mut tx, field(&goal, "space_id"), &merged).await?;
    sqlx::query("DELETE FROM entities WHERE kind IN ('issue','check') AND parent=?")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    save_plan(&mut tx, &goal, &plan).await?;
    for key in ["title", "type", "limits"] {
        goal[key] = plan[key].clone();
    }
    store::save(&mut tx, &goal).await?;
    announce(&mut tx, &goal, &["goal.updated"]).await?;
    let (_, version) = store::get(&mut tx, "goal", &id).await?;
    let body = view(&mut tx, goal).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(snapshot(body, store::head(&mut db).await?, Some(version)))
}

async fn current(id: &str) -> Result<Value> {
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let (goal, _) = store::get(&mut tx, "goal", id).await?;
    view(&mut tx, goal).await
}

pub fn spawn(daemon: Arc<Daemon>, id: String) {
    laravel::task::spawn(async move {
        if !daemon
            .drivers
            .lock()
            .is_ok_and(|mut live| live.insert(id.clone()))
        {
            return;
        }
        let _release = Release(daemon.clone(), id.clone());
        if let Err(error) = drive(&daemon, &id).await {
            let _ = block(&daemon, &id, &error.to_string()).await;
        }
    });
}

struct Release(Arc<Daemon>, String);
impl Drop for Release {
    fn drop(&mut self) {
        if let Ok(mut live) = self.0.drivers.lock() {
            live.remove(&self.1);
        }
    }
}

async fn begin(db: &mut SqliteConnection, mut goal: Value) -> Result<Value> {
    transition(&goal, "running")?;
    goal["status"] = json!("running");
    goal["started_at"] = json!(store::now());
    drive_state(&mut goal, Some("working"), None);
    store::save(db, &goal).await?;
    announce(db, &goal, &["goal.status_changed"]).await?;
    let title = field(&goal, "title").to_owned();
    say(db, &goal, words(&format!("Started: {title}"))).await?;
    Ok(goal)
}

pub async fn answer_text(
    db: &mut SqliteConnection,
    chat: &Chat,
    text: &str,
) -> Result<Option<String>> {
    if !matches!(
        text.trim()
            .trim_end_matches(['.', '!'])
            .to_ascii_lowercase()
            .as_str(),
        "go" | "start"
    ) {
        return Ok(None);
    }
    let mut open = store::list(db, "goal", Some(chat.space()))
        .await?
        .into_iter()
        .filter(|goal| {
            goal["status"] == "proposed"
                && match chat.kind {
                    Kind::Session => field(goal, "session_id") == chat.id(),
                    Kind::Goals => field(goal, "session_id").is_empty(),
                    _ => false,
                }
        });
    let (Some(goal), None) = (open.next(), open.next()) else {
        return Ok(None);
    };
    Ok(Some(field(&begin(db, goal).await?, "id").to_owned()))
}

async fn start(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (goal, _) = store::get(&mut tx, "goal", &id).await?;
    begin(&mut tx, goal).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    spawn(Arc::from(daemon.clone()), id.clone());
    Ok(json_response(StatusCode::ACCEPTED, current(&id).await?))
}

async fn discard(daemon: &Daemon, id: &str, outcome: &str) -> Result<Value> {
    let goal = update_goal(
        daemon,
        id,
        Some("discarded"),
        &["goal.status_changed"],
        |goal| {
            goal["outcome"] = json!(outcome);
            goal["closed_at"] = json!(store::now());
            drive_state(goal, None, None);
        },
    )
    .await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    for issue in issues_of(&mut tx, id).await? {
        if matches!(field(&issue, "status"), "in_progress" | "in_review") {
            daemon.turns.stop(field(&issue, "id"));
        }
    }
    sqlx::query("UPDATE entities SET data=json_set(data,'$.state','cancelled') WHERE kind='check' AND parent=? AND json_extract(data,'$.state') IN ('pending','running')")
        .bind(id).execute(&mut *tx).await?;
    say(
        &mut tx,
        &goal,
        words(&format!("{}: {}", field(&goal, "title"), outcome)),
    )
    .await?;
    tx.commit().await?;
    hub::notify(daemon);
    current(id).await
}

async fn decline(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let goal = current(&id).await?;
    if goal["status"] != "proposed" {
        return Err(Error::conflict("Only a proposed goal can be declined"));
    }
    Ok(json_response(
        StatusCode::OK,
        discard(&daemon, &id, "declined").await?,
    ))
}

async fn cancel(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    Ok(json_response(
        StatusCode::ACCEPTED,
        discard(&daemon, &id, "cancelled").await?,
    ))
}

async fn limits(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let input = http::body(&req)?;
    let goal = current(&id).await?;
    let mut limits = goal["limits"].clone();
    for key in ["minutes", "tokens"] {
        if let Some(value) = input[key].as_i64() {
            if !(1..=10_000_000).contains(&value) || (key == "minutes" && value > 24 * 60) {
                return Err(Error::invalid(format!("{key} is out of range")));
            }
            limits[key] = json!(value);
        }
    }
    let resume = goal["status"] == "running" && goal["phase"] == "blocked";
    update_goal(&daemon, &id, None, &["goal.updated"], |goal| {
        goal["limits"] = limits;
        if resume {
            drive_state(goal, Some("working"), None);
        }
    })
    .await?;
    if resume {
        spawn(Arc::from(daemon.clone()), id.clone());
    }
    Ok(json_response(StatusCode::OK, current(&id).await?))
}

async fn space_issues(Params(id): Params<String>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    workspace::get_space(&mut tx, &id).await?;
    let mut items = vec![];
    for goal in store::list(&mut tx, "goal", Some(&id)).await? {
        items.extend(
            issues_of(&mut tx, field(&goal, "id"))
                .await?
                .into_iter()
                .map(public),
        );
    }
    Ok(snapshot(store::items(items), seq, None))
}

async fn get_issue(Params(id): Params<String>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let (issue, _) = store::get(&mut db, "issue", &id).await?;
    let head = store::head(&mut db).await?;
    Ok(snapshot(public(issue), head, None))
}

async fn comments(Params(id): Params<String>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    store::get(&mut db, "issue", &id).await?;
    let items = store::list(&mut db, "comment", Some(&id)).await?;
    let head = store::head(&mut db).await?;
    Ok(snapshot(store::items(items), head, None))
}

async fn comment(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let body = http::required(&http::body(&req)?, "body", 20_000)?.to_owned();
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (issue, _) = store::get(&mut tx, "issue", &id).await?;
    let seq = store::list(&mut tx, "comment", Some(&id)).await?.len() + 1;
    let comment = json!({"id":store::id("cmt"),"seq":seq,"issue_id":id,"author":"user","body":body,"created_at":store::now()});
    store::add(&mut tx, "comment", &id, &comment).await?;
    hub::emit(
        &mut tx,
        &format!("goal:{}", field(&issue, "goal_id")),
        "issue.comment_added",
        &comment,
    )
    .await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(json_response(StatusCode::CREATED, comment))
}

async fn runs(Params(id): Params<String>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    store::get(&mut db, "issue", &id).await?;
    let items = store::list(&mut db, "run", Some(&id)).await?;
    let head = store::head(&mut db).await?;
    Ok(snapshot(store::items(items), head, None))
}

async fn cancel_issue(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let issue = set_issue(&daemon, &id, "cancelled", |_| {}).await?;
    daemon.turns.stop(&id);
    Ok(json_response(StatusCode::ACCEPTED, issue))
}

async fn retry_issue(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let answer = http::body(&req)
        .ok()
        .map(|body| field(&body, "answer").to_owned());
    let issue = set_issue(&daemon, &id, "todo", |issue| {
        if let Some(answer) = answer.filter(|answer| !answer.trim().is_empty()) {
            let brief = format!("{}\n\nAnswer: {answer}", field(issue, "brief"));
            issue["brief"] = json!(brief);
        }
        issue["reason"] = Value::Null;
    })
    .await?;
    resume(&daemon, field(&issue, "goal_id")).await?;
    Ok(json_response(StatusCode::ACCEPTED, issue))
}

async fn resume(daemon: &Inject<Daemon>, goal: &str) -> Result<()> {
    let running = update_goal(daemon, goal, None, &["goal.updated"], |goal| {
        if goal["status"] == "running" {
            drive_state(goal, Some("working"), None);
        }
    })
    .await?;
    if running["status"] == "running" {
        spawn(Arc::from(daemon.clone()), field(&running, "id").to_owned());
    }
    Ok(())
}

async fn rerun(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let (check, _) = store::get(&mut db, "check", &id).await?;
    let goal = field(&check, "goal_id").to_owned();
    drop(db);
    set_check(&daemon, &id, |check| {
        check["state"] = json!("pending");
        check["candidate_sha"] = Value::Null;
    })
    .await?;
    let status = current(&goal).await?["status"].clone();
    if status == "review" {
        update_goal(
            &daemon,
            &goal,
            Some("running"),
            &["goal.status_changed"],
            |goal| {
                drive_state(goal, Some("working"), None);
            },
        )
        .await?;
    }
    resume(&daemon, &goal).await?;
    Ok(StatusCode::ACCEPTED.into_response())
}

async fn reopen(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let input = http::body(&req)?;
    let follow_up = http::required(&input, "text", 20_000)?;
    let goal = current(&id).await?;
    if goal["status"] != "review" {
        return Err(Error::conflict("Only a goal in review can be reopened"));
    }
    let agent = input["agent_id"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| last_editor(&goal))
        .unwrap_or_else(|| field(&goal, "proposed_by").to_owned());
    let candidate = goal["candidate"].is_object();
    update_goal(
        &daemon,
        &id,
        Some("running"),
        &["goal.status_changed"],
        |goal| {
            drive_state(goal, Some("working"), None);
        },
    )
    .await?;
    add_issue(
        &daemon,
        &goal,
        json!({"key":format!("followup-{}", &store::id("k")[2..10]),"agent_id":agent,
            "kind":if candidate {"edit"} else {"read"},
            "source_id":goal["candidate"]["source_id"],"title":"Follow-up","brief":follow_up}),
    )
    .await?;
    let checks = goal["checks"].as_array().cloned().unwrap_or_default();
    for check in checks {
        set_check(&daemon, field(&check, "id"), |check| {
            check["state"] = json!("pending");
            check["candidate_sha"] = Value::Null;
            check["evidence"] = json!("");
        })
        .await?;
    }
    spawn(Arc::from(daemon.clone()), id.clone());
    Ok(json_response(StatusCode::OK, current(&id).await?))
}

fn last_editor(goal: &Value) -> Option<String> {
    goal["issues"]
        .as_array()?
        .iter()
        .rev()
        .find(|issue| issue["kind"] == "edit" && issue["status"] == "done")
        .map(|issue| field(issue, "agent_id").to_owned())
}

async fn resolve_note(
    daemon: Inject<Daemon>,
    Params((id, note)): Params<(String, String)>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let input = http::body(&req)?;
    let action = field(&input, "action");
    if !matches!(action, "fix" | "accept") {
        return Err(Error::invalid("action must be fix or accept"));
    }
    let goal = current(&id).await?;
    let (mut holder, text) = goal["issues"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|issue| {
            issue["review_notes"]
                .as_array()?
                .iter()
                .find(|item| item["id"] == note && item["state"] == "open")
                .map(|item| (issue.clone(), field(item, "text").to_owned()))
        })
        .ok_or_else(Error::not_found)?;
    let state = if action == "fix" { "fix" } else { "accepted" };
    if let Some(notes) = holder["review_notes"].as_array_mut() {
        for item in notes.iter_mut().filter(|item| item["id"] == note) {
            item["state"] = json!(state);
        }
    }
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    store::save(&mut tx, &holder).await?;
    announce_issue(&mut tx, &holder).await?;
    tx.commit().await?;
    drop(db);
    let mut fix = Value::Null;
    if action == "fix" {
        let agent = input["agent_id"]
            .as_str()
            .or_else(|| holder["agent_id"].as_str())
            .unwrap_or_default();
        fix = add_issue(
            &daemon,
            &goal,
            json!({"key":format!("fix-{}", &store::id("k")[2..10]),"agent_id":agent,"kind":"edit",
                "source_id":goal["candidate"]["source_id"],"title":"Fix review note","brief":text}),
        )
        .await?;
        if goal["status"] == "review" {
            update_goal(
                &daemon,
                &id,
                Some("running"),
                &["goal.status_changed"],
                |goal| {
                    drive_state(goal, Some("working"), None);
                },
            )
            .await?;
        }
        resume(&daemon, &id).await?;
    }
    Ok(json_response(StatusCode::OK, json!({"issue":fix})))
}

fn tokens(usage: &Value) -> i64 {
    let cached = usage["cachedReadTokens"].as_f64().unwrap_or(0.0) as i64;
    match usage["totalTokens"].as_i64().filter(|total| *total > 0) {
        Some(total) => (total - cached + cached / 10).max(0),
        None => {
            usage["inputTokens"].as_i64().unwrap_or(0)
                + usage["outputTokens"].as_i64().unwrap_or(0)
                + cached / 10
        }
    }
}

fn limit_reached(goal: &Value) -> Option<String> {
    let used = goal["used"]["tokens"].as_i64().unwrap_or(0);
    let tokens = goal["limits"]["tokens"].as_i64().unwrap_or(i64::MAX);
    let minutes = goal["used"]["minutes"].as_f64().unwrap_or(0.0);
    let allowed = goal["limits"]["minutes"].as_f64().unwrap_or(f64::MAX);
    if used >= tokens {
        Some(format!("Token limit reached ({used} of {tokens})"))
    } else if minutes >= allowed {
        Some(format!(
            "Time limit reached ({minutes} of {allowed} minutes)"
        ))
    } else {
        None
    }
}

async fn block(daemon: &Daemon, id: &str, reason: &str) -> Result<()> {
    let goal = update_goal(daemon, id, None, &["goal.status_changed"], |goal| {
        if goal["status"] == "running" {
            drive_state(goal, Some("blocked"), Some(reason));
        }
    })
    .await?;
    if goal["status"] == "running" {
        let mut db = store::connection().await?;
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        say(
            &mut tx,
            &goal,
            words(&format!("Needs you: {} ({reason})", field(&goal, "title"))),
        )
        .await?;
        tx.commit().await?;
        hub::notify(daemon);
    }
    Ok(())
}

enum Next {
    Retry,
    Review,
    Blocked(String),
    Stop,
}

async fn drive(daemon: &Arc<Daemon>, id: &str) -> Result<()> {
    prepare(daemon, id).await?;
    loop {
        let goal = current(id).await?;
        if goal["status"] != "running" {
            return Ok(());
        }
        if let Some(reason) = limit_reached(&goal) {
            return block(daemon, id, &reason).await;
        }
        let issues = goal["issues"].as_array().cloned().unwrap_or_default();
        if issues
            .iter()
            .any(|issue| matches!(field(issue, "status"), "in_progress" | "in_review"))
        {
            return Ok(());
        }
        let done = |key: &str| {
            issues
                .iter()
                .any(|issue| field(issue, "key") == key && issue["status"] == "done")
        };
        let runnable = issues.iter().find(|issue| {
            issue["status"] == "todo" && strings(&issue["blocked_by"]).iter().all(|key| done(key))
        });
        if let Some(issue) = runnable {
            if goal["phase"] != "working" {
                update_goal(daemon, id, None, &["goal.status_changed"], |goal| {
                    drive_state(goal, Some("working"), None);
                })
                .await?;
            }
            run_issue(daemon, &goal, issue).await?;
            continue;
        }
        if let Some(issue) = issues
            .iter()
            .find(|issue| matches!(field(issue, "status"), "blocked" | "cancelled"))
        {
            let reason = match field(issue, "reason") {
                "" => format!(
                    "Issue {} is {}",
                    field(issue, "key"),
                    field(issue, "status")
                ),
                reason => reason.to_owned(),
            };
            return block(daemon, id, &reason).await;
        }
        if issues.iter().any(|issue| issue["status"] == "todo") {
            return block(daemon, id, "Issues wait on dependencies that cannot finish").await;
        }
        match check_all(daemon, &goal).await? {
            Next::Retry => {}
            Next::Stop => return Ok(()),
            Next::Blocked(reason) => return block(daemon, id, &reason).await,
            Next::Review => {
                let goal = update_goal(
                    daemon,
                    id,
                    Some("review"),
                    &["goal.status_changed"],
                    |goal| {
                        drive_state(goal, None, None);
                    },
                )
                .await?;
                let mut db = store::connection().await?;
                let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
                say(&mut tx, &goal, json!([{"type":"text","text":format!("Ready for review: {}", field(&goal, "title"))},
                    {"type":"card","card":"goal_result","ref":id}])).await?;
                tx.commit().await?;
                hub::notify(daemon);
                return Ok(());
            }
        }
    }
}

async fn exec(program: &str, args: &[&str], cwd: &Path, seconds: u64) -> (bool, String) {
    let run = tokio::process::Command::new(program)
        .args(args)
        .current_dir(cwd)
        .env("GIT_TERMINAL_PROMPT", "0")
        .kill_on_drop(true)
        .output();
    match tokio::time::timeout(Duration::from_secs(seconds), run).await {
        Ok(Ok(output)) => {
            let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&output.stderr));
            let keep = text.len().saturating_sub(4000);
            let start = (keep..text.len())
                .find(|at| text.is_char_boundary(*at))
                .unwrap_or(0);
            (output.status.success(), text[start..].trim().to_owned())
        }
        Ok(Err(error)) => (false, format!("could not run {program}: {error}")),
        Err(_) => (false, format!("{program} timed out after {seconds} s")),
    }
}

async fn prepare(daemon: &Daemon, id: &str) -> Result<()> {
    let goal = current(id).await?;
    if goal["candidate"].is_object() || goal["status"] != "running" {
        return Ok(());
    }
    let Some(source_id) = goal["issues"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|issue| issue["kind"] == "edit")
        .map(|issue| field(issue, "source_id").to_owned())
    else {
        return Ok(());
    };
    let source = {
        let mut db = store::connection().await?;
        store::get(&mut db, "source", &source_id).await?.0
    };
    let repo = PathBuf::from(field(&source, "path"));
    let slug: String = field(&goal, "title")
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .chars()
        .take(40)
        .collect();
    let tail = id[id.len() - 6..].to_lowercase();
    let branch = format!(
        "goal/{}-{tail}",
        if slug.is_empty() { "work" } else { &slug }
    );
    let base = match field(&source, "base_branch") {
        "" => "HEAD".to_owned(),
        name => format!("refs/heads/{name}"),
    };
    let sha = workspace::git(
        &repo,
        &["rev-parse", "--verify", &format!("{base}^{{commit}}")],
    )
    .await?;
    let worktree = store::id("wt");
    let parent = daemon.config.data.join("worktrees");
    tokio::fs::create_dir_all(&parent).await?;
    let path = parent.join(&worktree).to_string_lossy().into_owned();
    workspace::git(
        &repo,
        &["worktree", "add", "-b", &branch, "--", &path, &sha],
    )
    .await?;
    let tree = json!({"id":worktree,"source_id":source_id,"kind":"goal","goal_id":id,"branch":branch,"path":path,
        "external":false,"state":"active","base_sha":sha,"changed_files":0});
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    store::add(&mut tx, "worktree", &source_id, &tree).await?;
    let (mut goal, _) = store::get(&mut tx, "goal", id).await?;
    goal["candidate"] =
        json!({"source_id":source_id,"worktree_id":worktree,"branch":branch,"sha":null});
    store::save(&mut tx, &goal).await?;
    announce(&mut tx, &goal, &["goal.updated"]).await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(())
}

async fn candidate_path(goal: &Value) -> Result<PathBuf> {
    let mut db = store::connection().await?;
    let (tree, _) = store::get(
        &mut db,
        "worktree",
        field(&goal["candidate"], "worktree_id"),
    )
    .await?;
    Ok(PathBuf::from(field(&tree, "path")))
}

async fn commit_candidate(daemon: &Daemon, goal: &Value, message: &str) -> Result<String> {
    let path = candidate_path(goal).await?;
    workspace::git(&path, &["add", "-A"]).await?;
    if !workspace::git(&path, &["status", "--porcelain"])
        .await?
        .is_empty()
    {
        let identity = workspace::git(&path, &["config", "user.email"])
            .await
            .unwrap_or_default();
        let mut args = vec!["-c", "commit.gpgsign=false"];
        if identity.is_empty() {
            args.extend(["-c", "user.name=Legos", "-c", "user.email=legos@localhost"]);
        }
        args.extend(["commit", "--no-verify", "-m", message]);
        workspace::git(&path, &args).await?;
    }
    let sha = workspace::git(&path, &["rev-parse", "HEAD"]).await?;
    let id = field(goal, "id");
    update_goal(daemon, id, None, &["goal.updated"], |goal| {
        goal["candidate"]["sha"] = json!(sha);
    })
    .await?;
    Ok(sha)
}

async fn no_mcp(engine_id: &str) -> Result<bool> {
    let mut db = store::connection().await?;
    let probe: Option<String> =
        sqlx::query_scalar("SELECT result FROM engine_probes WHERE engine_id = ?")
            .bind(engine_id)
            .fetch_optional(&mut *db)
            .await?;
    Ok(probe
        .and_then(|probe| store::parse(&probe).ok())
        .is_some_and(|probe| probe["mcp_http"] == false))
}

async fn run_issue(daemon: &Arc<Daemon>, goal: &Value, issue: &Value) -> Result<()> {
    let id = field(issue, "id").to_owned();
    let kind = field(issue, "kind");
    let (agent, checks) = {
        let mut db = store::connection().await?;
        (
            store::get(&mut db, "agent", field(issue, "agent_id"))
                .await?
                .0,
            store::list(&mut db, "check", Some(field(goal, "id"))).await?,
        )
    };
    let engine = daemon.engine(field(&agent, "engine_id"))?.clone();
    let cwd = match (kind, goal["candidate"].is_object()) {
        ("read", _) | (_, false) => match field(issue, "source_id") {
            "" => {
                let dir = daemon.config.data.join("scratch").join(&id);
                tokio::fs::create_dir_all(&dir).await?;
                dir
            }
            source => {
                let mut db = store::connection().await?;
                PathBuf::from(field(
                    &store::get(&mut db, "source", source).await?.0,
                    "path",
                ))
            }
        },
        _ => candidate_path(goal).await?,
    };
    let run = store::id("run");
    let active = if kind == "review" {
        "in_review"
    } else {
        "in_progress"
    };
    let worktree = goal["candidate"]["worktree_id"].clone();
    set_issue(daemon, &id, active, |issue| {
        issue["run_id"] = json!(run);
        issue["attempt"] = json!(issue["attempt"].as_i64().unwrap_or(0) + 1);
        issue["reason"] = Value::Null;
        issue["report"] = Value::Null;
        issue["review_notes"] = json!([]);
        if kind != "read" {
            issue["worktree_id"] = worktree;
        }
    })
    .await?;
    let chat = Chat {
        kind: Kind::Issue,
        data: json!({"id":id,"space_id":goal["space_id"],"goal_id":goal["id"],"cwd":cwd,"kind":kind,
            "source_id":issue["source_id"]}),
    };
    let mut prompt = format!(
        "Issue: {}\n{}\n\nDone when:\n",
        field(issue, "title"),
        field(issue, "brief")
    );
    for check in &checks {
        prompt.push_str(&format!("- {}: {}\n", field(check, "kind"), check["spec"]));
    }
    if kind == "review" {
        prompt.push_str("\nReview the candidate in the current directory without changing it. Report verdict approve, or changes with notes.\n");
    }
    prompt.push_str("\nBefore you end your turn, call issue_report: status done with a short summary, or status blocked with the reason. The issue fails if you end without it.\n");
    {
        let mut db = store::connection().await?;
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        let record = json!({"id":run,"issue_id":id,"goal_id":goal["id"],"space_id":goal["space_id"],"session_id":null,
            "agent_id":agent["id"],"state":"running","wake_reason":"assigned","engine":engine.key,
            "stop_reason":null,"usage":null,"started_at":store::now()});
        store::add(&mut tx, "run", &id, &record).await?;
        tx.commit().await?;
    }
    let outcome = match turn::can_start(&engine, chat.read_only()) {
        Err(error) => json!({"state":"failed","error":error.to_string()}),
        Ok(()) => {
            let mut tries = 0;
            loop {
                match daemon.turns.reserve(&chat, &agent, &engine) {
                    Ok(reservation) => {
                        break turn::run(daemon, chat.clone(), reservation, &prompt, "").await;
                    }
                    Err(error)
                        if tries < 240
                            && matches!(error.1, "rate_limited" | "invalid_transition") =>
                    {
                        tries += 1;
                        tokio::time::sleep(Duration::from_millis(500)).await;
                    }
                    Err(error) => break json!({"state":"failed","error":error.to_string()}),
                }
            }
        }
    };
    let used = tokens(&outcome["usage"]);
    let state = field(&outcome, "state").to_owned();
    {
        let mut db = store::connection().await?;
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        let (mut record, _) = store::get(&mut tx, "run", &run).await?;
        record["state"] = json!(match state.as_str() {
            "completed" => "ended",
            other => other,
        });
        record["stop_reason"] = json!(if state == "completed" {
            "end_turn"
        } else {
            state.as_str()
        });
        record["usage"] = outcome["usage"].clone();
        store::save(&mut tx, &record).await?;
        let (mut stored, _) = store::get(&mut tx, "goal", field(goal, "id")).await?;
        stored["used"]["tokens"] = json!(stored["used"]["tokens"].as_i64().unwrap_or(0) + used);
        store::save(&mut tx, &stored).await?;
        tx.commit().await?;
    }
    let latest = {
        let mut db = store::connection().await?;
        store::get(&mut db, "issue", &id).await?.0
    };
    if latest["status"] == "cancelled" || state == "cancelled" {
        let _ = set_issue(daemon, &id, "cancelled", |_| {}).await;
        return Ok(());
    }
    let report = &latest["report"];
    let (to, reason) = if state != "completed" {
        ("blocked", Some(field(&outcome, "error").to_owned()))
    } else if report["status"] == "done" {
        ("done", None)
    } else if report["status"] == "blocked" {
        ("blocked", Some(field(report, "reason").to_owned()))
    } else if no_mcp(field(&agent, "engine_id")).await? {
        ("done", None)
    } else {
        ("blocked", Some("no issue_report".to_owned()))
    };
    set_issue(daemon, &id, to, |issue| issue["reason"] = json!(reason)).await?;
    if to == "done" && kind == "edit" {
        commit_candidate(daemon, goal, field(issue, "title")).await?;
    }
    Ok(())
}

fn check_name(check: &Value) -> String {
    text(&check["spec"], &["run", "url"]).to_owned()
}

async fn check_all(daemon: &Arc<Daemon>, goal: &Value) -> Result<Next> {
    let id = field(goal, "id");
    let has_candidate = goal["candidate"].is_object();
    let sha = if has_candidate {
        commit_candidate(daemon, goal, field(goal, "title")).await?
    } else {
        String::new()
    };
    let goal = update_goal(daemon, id, None, &["goal.status_changed"], |goal| {
        drive_state(goal, Some("checking"), None);
    })
    .await?;
    let cwd = if has_candidate {
        Some(candidate_path(&goal).await?)
    } else {
        None
    };
    let checks = current(id).await?["checks"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    for check in &checks {
        if !(check["state"] == "passed" && field(check, "candidate_sha") == sha) {
            set_check(daemon, field(check, "id"), |check| {
                check["state"] = json!("pending");
                check["candidate_sha"] = json!(sha);
                check["evidence"] = json!("");
            })
            .await?;
        }
    }
    let passed = |check: &Value| check["state"] == "passed" && field(check, "candidate_sha") == sha;
    for check in checks
        .iter()
        .filter(|check| check["kind"] != "review" && !passed(check))
    {
        let check_id = field(check, "id");
        set_check(daemon, check_id, |check| check["state"] = json!("running")).await?;
        let spec = &check["spec"];
        let (ok, evidence) = match (&cwd, field(check, "kind")) {
            (None, kind) => (
                false,
                format!("a goal without a candidate cannot run {kind} checks"),
            ),
            (Some(_), "http") => {
                let url = field(spec, "url");
                let method = text(spec, &["method"]);
                let method = if method.is_empty() { "GET" } else { method };
                let expect = spec["expect_status"].as_i64().unwrap_or(200).to_string();
                let (_, code) = exec(
                    "curl",
                    &[
                        "-s",
                        "-o",
                        "/dev/null",
                        "-m",
                        "30",
                        "-X",
                        method,
                        "-w",
                        "%{http_code}",
                        url,
                    ],
                    Path::new("/"),
                    40,
                )
                .await;
                (
                    code == expect,
                    format!("{method} {url} -> {code}, expected {expect}"),
                )
            }
            (Some(cwd), _) => {
                let seconds = spec["timeout_s"].as_u64().unwrap_or(120).clamp(1, 3600);
                exec("sh", &["-c", field(spec, "run")], cwd, seconds).await
            }
        };
        if current(id).await?["status"] != "running" {
            return Ok(Next::Stop);
        }
        set_check(daemon, check_id, |check| {
            check["state"] = json!(if ok { "passed" } else { "failed" });
            check["evidence"] = json!(evidence);
        })
        .await?;
        if !ok {
            return autofix(daemon, &goal, &check_name(check), &evidence).await;
        }
    }
    for check in checks
        .iter()
        .filter(|check| check["kind"] == "review" && !passed(check))
    {
        let check_id = field(check, "id");
        let reviewer = match field(&check["spec"], "agent") {
            "" => field(&goal, "proposed_by").to_owned(),
            name => {
                let mut db = store::connection().await?;
                let (space, _) = workspace::get_space(&mut db, field(&goal, "space_id")).await?;
                field(&agent_for(&mut db, &space, name, true).await?, "id").to_owned()
            }
        };
        set_check(daemon, check_id, |check| check["state"] = json!("running")).await?;
        let issue = add_issue(
            daemon,
            &goal,
            json!({"key":format!("review-{}", &store::id("k")[2..10]),"agent_id":reviewer,"kind":"review",
                "source_id":goal["candidate"]["source_id"],"title":format!("Review: {}", field(&goal, "title")),
                "brief":"Review the candidate against the goal and its checks."}),
        )
        .await?;
        run_issue(daemon, &goal, &issue).await?;
        let (ended, _) = {
            let mut db = store::connection().await?;
            store::get(&mut db, "issue", field(&issue, "id")).await?
        };
        if current(id).await?["status"] != "running" {
            return Ok(Next::Stop);
        }
        if ended["status"] != "done" {
            let reason = match field(&ended, "reason") {
                "" => "The review did not finish".to_owned(),
                reason => reason.to_owned(),
            };
            set_check(daemon, check_id, |check| {
                check["state"] = json!("failed");
                check["evidence"] = json!(reason);
            })
            .await?;
            return Ok(Next::Blocked(reason));
        }
        let notes: Vec<String> = ended["review_notes"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|note| {
                format!(
                    "{}:{} {}",
                    field(note, "file"),
                    note["line"],
                    field(note, "text")
                )
            })
            .collect();
        let approved = ended["report"]["verdict"] != "changes";
        let evidence = if approved {
            field(&ended["report"], "summary").to_owned()
        } else {
            format!(
                "{}\n{}",
                field(&ended["report"], "summary"),
                notes.join("\n")
            )
        };
        set_check(daemon, check_id, |check| {
            check["state"] = json!(if approved { "passed" } else { "failed" });
            check["evidence"] = json!(evidence);
        })
        .await?;
        if !approved {
            return autofix(daemon, &goal, "review", &evidence).await;
        }
    }
    Ok(Next::Review)
}

async fn autofix(daemon: &Arc<Daemon>, goal: &Value, name: &str, evidence: &str) -> Result<Next> {
    let rounds = goal["fix_rounds"].as_i64().unwrap_or(0);
    if rounds >= 2 {
        return Ok(Next::Blocked("auto-fix rounds used up".into()));
    }
    let Some(agent) = last_editor(&current(field(goal, "id")).await?) else {
        return Ok(Next::Blocked(
            "no editing agent to fix the failed check".into(),
        ));
    };
    update_goal(
        daemon,
        field(goal, "id"),
        None,
        &["goal.status_changed"],
        |goal| {
            goal["fix_rounds"] = json!(rounds + 1);
            drive_state(goal, Some("working"), None);
        },
    )
    .await?;
    add_issue(
        daemon,
        goal,
        json!({"key":format!("fix-{}", &store::id("k")[2..10]),"agent_id":agent,"kind":"edit",
            "source_id":goal["candidate"]["source_id"],"title":format!("Fix: {name}"),
            "brief":format!("Check failed: {name}\n\n{evidence}")}),
    )
    .await?;
    Ok(Next::Retry)
}

async fn deliverable(id: &str, publishing: bool) -> Result<Value> {
    let goal = current(id).await?;
    if goal["status"] != "review" {
        return Err(Error::conflict("Only a goal in review can be accepted"));
    }
    let sha = field(&goal["candidate"], "sha");
    let failed = goal["delivery"]["state"] == "failed";
    if goal["delivery"].is_object() && (!publishing || !failed) {
        return Err(Error::conflict(if failed {
            "Delivery failed; retry through publish"
        } else {
            "The goal was already delivered"
        }));
    }
    if publishing && !failed {
        return Err(Error::conflict("There is no failed delivery to retry"));
    }
    let checks = goal["checks"].as_array().into_iter().flatten();
    if checks.clone().any(|check| {
        check["state"] != "passed"
            || (goal["candidate"].is_object() && field(check, "candidate_sha") != sha)
    }) {
        return Err(Error::conflict(
            "Every check must pass at the current candidate",
        ));
    }
    Ok(goal)
}

async fn accept(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    finish(daemon, id, false).await
}

async fn publish(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    finish(daemon, id, true).await
}

async fn finish(daemon: Inject<Daemon>, id: String, publishing: bool) -> Result<Response> {
    let lock = format!("deliver:{id}");
    if !daemon
        .drivers
        .lock()
        .is_ok_and(|mut live| live.insert(lock.clone()))
    {
        return Err(Error::conflict("Delivery is already running"));
    }
    let _release = Release(Arc::from(daemon.clone()), lock);
    let goal = deliverable(&id, publishing).await?;
    if goal["candidate"].is_object() {
        deliver(&daemon, &goal).await?;
    } else {
        let goal = update_goal(
            &daemon,
            &id,
            Some("done"),
            &["goal.status_changed"],
            |goal| {
                goal["outcome"] = json!("accepted");
                goal["closed_at"] = json!(store::now());
                drive_state(goal, None, None);
            },
        )
        .await?;
        let mut db = store::connection().await?;
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        say(
            &mut tx,
            &goal,
            words(&format!("Accepted: {}", field(&goal, "title"))),
        )
        .await?;
        tx.commit().await?;
        hub::notify(&daemon);
    }
    Ok(json_response(StatusCode::OK, current(&id).await?))
}

fn pr_number(url: &str) -> Option<i64> {
    url.trim().rsplit('/').next()?.parse().ok()
}

async fn open_pr(
    repo: &Path,
    remote: &str,
    goal: &Value,
    branch: &str,
    base: &str,
) -> std::result::Result<(i64, String), String> {
    let (found, shown) = exec(
        "gh",
        &["pr", "view", branch, "-R", remote, "--json", "number,url"],
        repo,
        60,
    )
    .await;
    if found
        && let Ok(pr) = store::parse(&shown)
        && let Some(number) = pr["number"].as_i64()
    {
        return Ok((number, field(&pr, "url").to_owned()));
    }
    let checks: Vec<String> = goal["checks"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|check| {
            format!(
                "- {} {}: {}",
                field(check, "kind"),
                check_name(check),
                field(check, "state")
            )
        })
        .collect();
    let body = format!(
        "{}\n\nChecks at {}:\n{}",
        goal["title"].as_str().unwrap_or_default(),
        field(&goal["candidate"], "sha"),
        checks.join("\n")
    );
    let (created, output) = exec(
        "gh",
        &[
            "pr",
            "create",
            "-R",
            remote,
            "--head",
            branch,
            "--base",
            base,
            "--title",
            field(goal, "title"),
            "--body",
            &body,
        ],
        repo,
        60,
    )
    .await;
    let url = output.lines().last().unwrap_or_default().to_owned();
    match (created, pr_number(&url)) {
        (true, Some(number)) => Ok((number, url)),
        _ => Err(format!("gh pr create failed: {output}")),
    }
}

async fn deliver(daemon: &Inject<Daemon>, goal: &Value) -> Result<()> {
    let id = field(goal, "id");
    let candidate = &goal["candidate"];
    let (source, tree) = {
        let mut db = store::connection().await?;
        (
            store::get(&mut db, "source", field(candidate, "source_id"))
                .await?
                .0,
            store::get(&mut db, "worktree", field(candidate, "worktree_id"))
                .await?
                .0,
        )
    };
    let repo = PathBuf::from(field(&source, "path"));
    let branch = field(candidate, "branch");
    let sha = field(candidate, "sha");
    let remote = source["remote_url"].as_str().map(str::to_owned);
    let mut delivery =
        json!({"state":"branch_ready","branch":branch,"candidate_sha":sha,"remote_url":remote});
    let mut message = format!("Branch ready, no remote: {branch}");
    if let Some(remote) = &remote {
        let result = if workspace::git(&repo, &["remote", "get-url", "origin"])
            .await
            .ok()
            .as_deref()
            != Some(remote)
        {
            Err("remote_changed".to_owned())
        } else {
            let refspec = format!("{sha}:refs/heads/{branch}");
            let (pushed, output) = exec("git", &["push", remote, &refspec], &repo, 120).await;
            if pushed {
                open_pr(&repo, remote, goal, branch, field(&source, "base_branch")).await
            } else {
                Err(format!("git push failed: {output}"))
            }
        };
        match result {
            Ok((number, url)) => {
                delivery["state"] = json!("pr_open");
                delivery["pr_number"] = json!(number);
                delivery["pr_url"] = json!(url);
                message = format!("Opened PR #{number}: {url}");
            }
            Err(error) => {
                delivery["state"] = json!("failed");
                delivery["error"] = json!(error);
                let goal = update_goal(daemon, id, None, &["goal.delivery_updated"], |goal| {
                    goal["delivery"] = delivery;
                })
                .await?;
                let mut db = store::connection().await?;
                let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
                say(
                    &mut tx,
                    &goal,
                    words(&format!("Needs you: delivery failed ({error})")),
                )
                .await?;
                tx.commit().await?;
                hub::notify(daemon);
                return Ok(());
            }
        }
    }
    let opened = delivery["state"] == "pr_open";
    let goal = update_goal(
        daemon,
        id,
        Some("done"),
        &["goal.delivery_updated", "goal.status_changed"],
        |goal| {
            goal["outcome"] = json!(if opened { "pr_opened" } else { "branch_ready" });
            goal["closed_at"] = json!(store::now());
            goal["delivery"] = delivery;
            drive_state(goal, None, None);
        },
    )
    .await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    say(&mut tx, &goal, words(&message)).await?;
    if opened {
        let _ = workspace::git(
            &repo,
            &["worktree", "remove", "--force", "--", field(&tree, "path")],
        )
        .await;
        sqlx::query("DELETE FROM entities WHERE id = ?")
            .bind(field(&tree, "id"))
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    hub::notify(daemon);
    Ok(())
}

pub async fn recover() -> Result<()> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query("UPDATE entities SET data=json_set(data,'$.status','blocked','$.reason','interrupted by a daemon restart') WHERE kind='issue' AND json_extract(data,'$.status') IN ('in_progress','in_review')")
        .execute(&mut *tx).await?;
    sqlx::query("UPDATE entities SET data=json_set(data,'$.state','failed','$.evidence','interrupted by a daemon restart') WHERE kind='check' AND json_extract(data,'$.state')='running'")
        .execute(&mut *tx).await?;
    sqlx::query("UPDATE entities SET data=json_set(data,'$.state','failed') WHERE kind='run' AND json_extract(data,'$.state')='running'")
        .execute(&mut *tx).await?;
    sqlx::query("UPDATE entities SET data=json_set(data,'$.phase','blocked','$.reason','interrupted by a daemon restart') WHERE kind='goal' AND json_extract(data,'$.status')='running'")
        .execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goal_transitions_follow_the_table() {
        let states = ["proposed", "running", "review", "done", "discarded"];
        let legal = [
            ("proposed", "running"),
            ("proposed", "discarded"),
            ("running", "review"),
            ("running", "discarded"),
            ("review", "running"),
            ("review", "done"),
            ("review", "discarded"),
        ];
        for from in states {
            for to in states {
                assert_eq!(
                    allowed(GOAL, from, to),
                    legal.contains(&(from, to)),
                    "{from}→{to}"
                );
            }
        }
    }

    #[test]
    fn issue_transitions_follow_the_table() {
        assert!(allowed(ISSUE, "todo", "in_progress"));
        assert!(allowed(ISSUE, "blocked", "todo"));
        assert!(!allowed(ISSUE, "done", "todo"));
        assert!(!allowed(ISSUE, "cancelled", "in_progress"));
    }

    #[test]
    fn cache_reads_count_at_ten_percent() {
        assert_eq!(
            tokens(&json!({"totalTokens":1000,"cachedReadTokens":500})),
            550
        );
        assert_eq!(tokens(&json!({"inputTokens":10,"outputTokens":5})), 15);
    }

    #[test]
    fn pull_request_number_comes_from_the_url() {
        assert_eq!(pr_number("https://github.com/acme/api/pull/42\n"), Some(42));
        assert_eq!(pr_number("created"), None);
    }

    #[test]
    fn limits_block_when_used_up() {
        let goal =
            json!({"limits":{"minutes":30,"tokens":100},"used":{"minutes":1.0,"tokens":100}});
        assert!(limit_reached(&goal).is_some());
        let goal = json!({"limits":{"minutes":30,"tokens":100},"used":{"minutes":1.0,"tokens":10}});
        assert!(limit_reached(&goal).is_none());
    }
}
