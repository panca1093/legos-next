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

mod api;
mod deliver;
mod drive;
mod plan;

pub use plan::{propose, report};
pub(self) use {api::*, deliver::*, drive::*, plan::*};

pub fn routes(route: &mut Router) {
    route.get("/goals", api::workspace_goals);
    route.get("/spaces/{id}/goals", api::space_goals);
    route.get("/goals/{id}", api::get_goal);
    route.patch("/goals/{id}", api::edit_goal);
    route.post("/goals/{id}/start", api::start);
    route.post("/goals/{id}/decline", api::decline);
    route.post("/goals/{id}/cancel", api::cancel);
    route.post("/goals/{id}/limits", api::limits);
    route.post("/goals/{id}/accept", deliver::accept);
    route.post("/goals/{id}/publish", deliver::publish);
    route.post("/goals/{id}/reopen", api::reopen);
    route.post("/goals/{id}/review-notes/{note}/resolve", api::resolve_note);
    route.post("/checks/{id}/rerun", api::rerun);
    route.get("/spaces/{id}/issues", api::space_issues);
    route.get("/issues/{id}", api::get_issue);
    route.get("/issues/{id}/comments", api::comments);
    route.post("/issues/{id}/comments", api::comment);
    route.get("/issues/{id}/runs", api::runs);
    route.post("/issues/{id}/cancel", api::cancel_issue);
    route.post("/issues/{id}/retry", api::retry_issue);
}

pub(super) const GOAL: &[(&str, &[&str])] = &[
    ("proposed", &["running", "discarded"]),
    ("running", &["review", "discarded"]),
    ("review", &["running", "done", "discarded"]),
];
pub(super) const ISSUE: &[(&str, &[&str])] = &[
    ("todo", &["in_progress", "in_review", "cancelled"]),
    ("in_progress", &["done", "blocked", "cancelled", "todo"]),
    ("in_review", &["done", "blocked", "cancelled"]),
    ("blocked", &["todo", "cancelled"]),
];

pub(super) fn allowed(table: &[(&str, &[&str])], from: &str, to: &str) -> bool {
    table
        .iter()
        .any(|(state, next)| *state == from && next.contains(&to))
}

pub(super) fn text<'a>(value: &'a Value, keys: &[&str]) -> &'a str {
    keys.iter()
        .map(|key| field(value, key))
        .find(|text| !text.is_empty())
        .unwrap_or_default()
}

pub(super) fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item.as_str().map(str::to_owned))
        .collect()
}

pub(super) fn merge(target: &mut Value, extra: Value) {
    if let (Some(target), Value::Object(extra)) = (target.as_object_mut(), extra) {
        target.extend(extra);
    }
}

pub(super) async fn issues_of(db: &mut SqliteConnection, goal: &str) -> Result<Vec<Value>> {
    let mut issues = store::list(db, "issue", Some(goal)).await?;
    issues.sort_by_key(|issue| issue["n"].as_i64().unwrap_or_default());
    Ok(issues)
}

pub(super) fn public(mut item: Value) -> Value {
    if let Some(object) = item.as_object_mut() {
        object.remove("n");
    }
    item
}

pub(super) async fn view(db: &mut SqliteConnection, mut goal: Value) -> Result<Value> {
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

pub(super) fn parse_time(value: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    chrono::DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|time| time.to_utc())
}

pub(super) async fn announce(
    db: &mut SqliteConnection,
    goal: &Value,
    events: &[&str],
) -> Result<()> {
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

pub(super) async fn goal_chat(db: &mut SqliteConnection, goal: &Value) -> Result<Chat> {
    if field(goal, "session_id").is_empty() {
        chat::ensure(db, Kind::Goals, field(goal, "space_id")).await
    } else {
        chat::ensure(db, Kind::Session, field(goal, "session_id")).await
    }
}

pub(super) async fn say(db: &mut SqliteConnection, goal: &Value, parts: Value) -> Result<()> {
    let chat = goal_chat(db, goal).await?;
    chat::write_message(db, &chat, json!({"kind":"system"}), parts, "completed").await?;
    Ok(())
}

pub(super) fn words(text: &str) -> Value {
    json!([{"type":"text","text":text}])
}

pub(super) async fn update_goal(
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

pub(super) fn transition(goal: &Value, to: &str) -> Result<()> {
    if allowed(GOAL, field(goal, "status"), to) {
        Ok(())
    } else {
        Err(Error::conflict(format!(
            "A {} goal cannot become {to}",
            field(goal, "status")
        )))
    }
}

pub(super) fn drive_state(goal: &mut Value, phase: Option<&str>, reason: Option<&str>) {
    goal["phase"] = json!(phase);
    goal["reason"] = json!(reason);
}

pub(super) async fn announce_issue(db: &mut SqliteConnection, issue: &Value) -> Result<()> {
    for topic in [
        format!("goal:{}", field(issue, "goal_id")),
        format!("space:{}", field(issue, "space_id")),
    ] {
        hub::emit(db, &topic, "issue.updated", &public(issue.clone())).await?;
    }
    let (goal, _) = store::get(db, "goal", field(issue, "goal_id")).await?;
    announce(db, &goal, &["goal.updated"]).await
}

pub(super) async fn set_issue(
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

pub(super) async fn set_check(
    daemon: &Daemon,
    id: &str,
    change: impl FnOnce(&mut Value),
) -> Result<()> {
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

pub(super) async fn add_issue(daemon: &Daemon, goal: &Value, spec: Value) -> Result<Value> {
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

pub(super) async fn current(id: &str) -> Result<Value> {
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

pub(super) struct Release(Arc<Daemon>, String);
impl Drop for Release {
    fn drop(&mut self) {
        if let Ok(mut live) = self.0.drivers.lock() {
            live.remove(&self.1);
        }
    }
}

pub(super) async fn begin(db: &mut SqliteConnection, mut goal: Value) -> Result<Value> {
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

pub(super) fn last_editor(goal: &Value) -> Option<String> {
    goal["issues"]
        .as_array()?
        .iter()
        .rev()
        .find(|issue| issue["kind"] == "edit" && issue["status"] == "done")
        .map(|issue| field(issue, "agent_id").to_owned())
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
