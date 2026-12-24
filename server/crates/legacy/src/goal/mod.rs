use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::{
    Daemon, budget,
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
pub mod handoff;
mod plan;

pub(crate) use drive::limit_reached;
pub(crate) use plan::create_goal;
pub use plan::{normalize, propose, report};
use {deliver::busy, drive::*, plan::*};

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
    handoff::routes(route);
}

pub(super) const GOAL: &[(&str, &[&str])] = &[
    ("proposed", &["running", "discarded"]),
    ("running", &["review", "discarded"]),
    ("review", &["running", "done", "discarded"]),
];
pub(super) const ISSUE: &[(&str, &[&str])] = &[
    ("todo", &["in_progress", "in_review", "cancelled"]),
    ("in_progress", &["done", "blocked", "cancelled", "todo"]),
    ("in_review", &["done", "blocked", "cancelled", "todo"]),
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

pub(crate) async fn issues_of(db: &mut SqliteConnection, goal: &str) -> Result<Vec<Value>> {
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
    Ok(goal)
}

pub(super) async fn emit_goal(
    db: &mut SqliteConnection,
    goal: &Value,
    event: &str,
    data: &Value,
) -> Result<()> {
    let mut topics = vec![
        format!("goal:{}", field(goal, "id")),
        format!("space:{}", field(goal, "space_id")),
    ];
    if !field(goal, "session_id").is_empty() {
        topics.push(format!("session:{}", field(goal, "session_id")));
    } else if !field(goal, "agent_chat_agent_id").is_empty() {
        topics.push(format!("agent:{}", field(goal, "agent_chat_agent_id")));
    }
    for topic in topics {
        hub::emit(db, &topic, event, data).await?;
    }
    Ok(())
}

pub(super) fn status_payload(before: &Value, after: &Value) -> Value {
    let delivery = &after["delivery"];
    let mut data = json!({"goal_id":after["id"],"from":before["status"],"to":after["status"],"phase":after["phase"]});
    for (key, value) in [
        ("outcome", after["outcome"].clone()),
        ("candidate_sha", after["candidate"]["sha"].clone()),
        ("pr_number", delivery["pr_number"].clone()),
        ("pr_url", delivery["pr_url"].clone()),
    ] {
        if !value.is_null() {
            data[key] = value;
        }
    }
    data
}

/// Emits the contracted goal events for what changed between two versions of a goal.
pub(crate) async fn emit_changes(
    db: &mut SqliteConnection,
    before: &Value,
    after: &Value,
) -> Result<()> {
    if before["status"] != after["status"] || before["phase"] != after["phase"] {
        let data = status_payload(before, after);
        emit_goal(db, after, "goal.status_changed", &data).await?;
    }
    if before["delivery"] != after["delivery"] {
        let data = json!({"goal_id":after["id"],"delivery":after["delivery"]});
        emit_goal(db, after, "goal.delivery_updated", &data).await?;
    }
    Ok(())
}

pub(super) async fn emit_issue(
    db: &mut SqliteConnection,
    issue: &Value,
    event: &str,
    data: &Value,
) -> Result<()> {
    for topic in [
        format!("issue:{}", field(issue, "id")),
        format!("goal:{}", field(issue, "goal_id")),
        format!("space:{}", field(issue, "space_id")),
    ] {
        hub::emit(db, &topic, event, data).await?;
    }
    Ok(())
}

pub(super) async fn goal_chat(db: &mut SqliteConnection, goal: &Value) -> Result<Option<Chat>> {
    if !field(goal, "agent_chat_agent_id").is_empty() {
        Ok(Some(
            chat::ensure(db, Kind::Agent, field(goal, "agent_chat_agent_id")).await?,
        ))
    } else if !field(goal, "session_id").is_empty() {
        Ok(Some(
            chat::ensure(db, Kind::Session, field(goal, "session_id")).await?,
        ))
    } else {
        Ok(None)
    }
}

pub(crate) async fn say(db: &mut SqliteConnection, goal: &Value, parts: Value) -> Result<()> {
    if let Some(chat) = goal_chat(db, goal).await? {
        chat::write_message(db, &chat, json!({"kind":"system"}), parts, "completed").await?;
    }
    Ok(())
}

pub(crate) fn words(text: &str) -> Value {
    json!([{"type":"text","text":text}])
}

pub(super) async fn update_goal(
    daemon: &Daemon,
    id: &str,
    to: Option<&str>,
    change: impl FnOnce(&mut Value),
) -> Result<Value> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (before, _) = store::get(&mut tx, "goal", id).await?;
    let mut goal = before.clone();
    if let Some(to) = to {
        transition(&goal, to)?;
        goal["status"] = json!(to);
    }
    change(&mut goal);
    if before["delivery"]["state"] == "pending"
        && !matches!(
            field(&goal["delivery"], "state"),
            "failed" | "pr_open" | "branch_ready"
        )
    {
        return Err(Error::conflict("Delivery is running"));
    }
    store::save(&mut tx, &goal).await?;
    emit_changes(&mut tx, &before, &goal).await?;
    if matches!(to, Some("done" | "discarded")) {
        crate::a2a::settle_goal_packets(&mut tx, id).await?;
    }
    tx.commit().await?;
    hub::notify(daemon);
    if let Some(end @ ("done" | "discarded")) = to {
        crate::memory::of(daemon).settle(id, end == "done").await;
    }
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

/// Rerun and note fixes only make sense while the goal still works or waits for review.
pub(crate) fn editable(goal: &Value) -> Result<()> {
    if !matches!(field(goal, "status"), "running" | "review") {
        return Err(Error::conflict("The goal is not running or in review"));
    }
    busy(goal)
}

pub(crate) fn drive_state(goal: &mut Value, phase: Option<&str>, reason: Option<&str>) {
    goal["phase"] = json!(phase);
    goal["reason"] = json!(reason);
}

pub(super) async fn set_issue(
    daemon: &Daemon,
    id: &str,
    to: &str,
    change: impl FnOnce(&mut Value),
) -> Result<Value> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let issue = set_issue_in(&mut tx, id, to, change).await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(issue)
}

pub(crate) async fn set_issue_in(
    db: &mut SqliteConnection,
    id: &str,
    to: &str,
    change: impl FnOnce(&mut Value),
) -> Result<Value> {
    let (mut issue, _) = store::get(db, "issue", id).await?;
    if !allowed(ISSUE, field(&issue, "status"), to) {
        return Err(Error::conflict(format!(
            "A {} issue cannot become {to}",
            field(&issue, "status")
        )));
    }
    let from = field(&issue, "status").to_owned();
    issue["status"] = json!(to);
    change(&mut issue);
    issue["updated_at"] = json!(store::now());
    store::save(db, &issue).await?;
    let data = json!({"issue_id":issue["id"],"from":from,"to":to,"attempt":issue["attempt"],
        "space_id":issue["space_id"],"agent_id":issue["agent_id"],"goal_id":issue["goal_id"]});
    emit_issue(db, &issue, "issue.state_changed", &data).await?;
    Ok(issue)
}

pub(super) async fn set_check(
    daemon: &Daemon,
    id: &str,
    change: impl FnOnce(&mut Value),
) -> Result<()> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    set_check_in(&mut tx, id, change).await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(())
}

async fn set_check_in(
    db: &mut SqliteConnection,
    id: &str,
    change: impl FnOnce(&mut Value),
) -> Result<()> {
    let (mut check, _) = store::get(db, "check", id).await?;
    let (goal, _) = store::get(db, "goal", field(&check, "goal_id")).await?;
    editable(&goal)?;
    change(&mut check);
    store::save(db, &check).await?;
    hub::emit(
        db,
        &format!("goal:{}", field(&check, "goal_id")),
        "check.updated",
        &json!({"check_id":check["id"],"state":check["state"],
            "candidate_sha":check["candidate_sha"],"evidence":check["evidence"]}),
    )
    .await?;
    Ok(())
}

pub(crate) async fn add_issue_in(
    tx: &mut SqliteConnection,
    goal: &Value,
    spec: Value,
) -> Result<Value> {
    let next = issues_of(tx, field(goal, "id"))
        .await?
        .iter()
        .map(|issue| issue["n"].as_i64().unwrap_or_default())
        .max()
        .map_or(0, |n| n + 1);
    let mut issue = json!({
        "id": store::id("iss"),
        "goal_id": goal["id"],
        "space_id": goal["space_id"],
        "n": next,
        "parent_id": null,
        "escalates": null,
        "worktree_id": null,
        "status": "todo",
        "run_id": null,
        "reason": null,
        "attempt": 0,
        "report": null,
        "review_notes": [],
        "blocked_by": [],
    });
    merge(&mut issue, spec);
    store::add(tx, "issue", field(goal, "id"), &issue).await?;
    emit_issue(tx, &issue, "issue.created", &public(issue.clone())).await?;
    Ok(issue)
}

pub(super) async fn add_issue(daemon: &Daemon, goal: &Value, spec: Value) -> Result<Value> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let issue = add_issue_in(&mut tx, goal, spec).await?;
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
        {
            let Ok(mut live) = daemon.drivers.lock() else {
                return;
            };
            if let Some(again) = live.get_mut(&id) {
                *again = true;
                return;
            }
            live.insert(id.clone(), false);
        }
        let release = Release(daemon.clone(), id.clone());
        loop {
            if let Err(error) = drive(&daemon, &id).await {
                let _ = block(&daemon, &id, &error.to_string()).await;
            }
            let Ok(mut live) = daemon.drivers.lock() else {
                return;
            };
            match live.get_mut(&id) {
                Some(again) if *again => *again = false,
                _ => {
                    live.remove(&id);
                    // The entry is gone under the lock; a later spawn may own the id, so Release must not run.
                    std::mem::forget(release);
                    return;
                }
            }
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

/// A later plan step starts only through Continue plan, which checks the order and updates the plan.
pub(crate) fn plan_locked(goal: &Value) -> bool {
    goal["origin"]["draft_id"]
        .as_str()
        .is_some_and(|id| !id.is_empty())
        && goal["origin"]["step"].as_u64().unwrap_or(0) > 0
}

pub(crate) async fn begin(db: &mut SqliteConnection, goal: Value) -> Result<Value> {
    if plan_locked(&goal) {
        return Err(Error::new(
            StatusCode::CONFLICT,
            "plan_step_locked",
            "Start this plan step with Continue plan",
        ));
    }
    begin_step(db, goal).await
}

pub(crate) async fn begin_step(db: &mut SqliteConnection, mut goal: Value) -> Result<Value> {
    transition(&goal, "running")?;
    let before = goal.clone();
    goal["status"] = json!("running");
    goal["started_at"] = json!(store::now());
    drive_state(&mut goal, Some("working"), None);
    store::save(db, &goal).await?;
    emit_changes(db, &before, &goal).await?;
    let title = field(&goal, "title").to_owned();
    say(db, &goal, words(&format!("Started: {title}"))).await?;
    Ok(goal)
}

pub enum AnswerText {
    Started(String),
    Ambiguous(String),
}

pub async fn answer_text(
    db: &mut SqliteConnection,
    chat: &Chat,
    text: &str,
) -> Result<Option<AnswerText>> {
    if !matches!(
        text.trim()
            .trim_end_matches(['.', '!'])
            .to_ascii_lowercase()
            .as_str(),
        "go" | "start"
    ) {
        return Ok(None);
    }
    let mut open: Vec<Value> = store::list(db, "goal", Some(chat.space()))
        .await?
        .into_iter()
        .filter(|goal| {
            goal["status"] == "proposed"
                && !plan_locked(goal)
                && match chat.kind {
                    Kind::Session => field(goal, "session_id") == chat.id(),
                    _ => false,
                }
        })
        .collect();
    match open.len() {
        0 => Ok(None),
        1 => {
            let goal = open.remove(0);
            Ok(Some(AnswerText::Started(
                field(&begin(db, goal).await?, "id").to_owned(),
            )))
        }
        n => Ok(Some(AnswerText::Ambiguous(format!(
            "There are {n} proposed goals — press Start goal on the card you want to start."
        )))),
    }
}

pub(crate) fn last_editor(goal: &Value) -> Option<String> {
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
    sqlx::query("UPDATE entities SET data=json_set(data,'$.delivery.state','failed','$.delivery.error','interrupted by a daemon restart') WHERE kind='goal' AND json_extract(data,'$.delivery.state')='pending'")
        .execute(&mut *tx).await?;
    sqlx::query("UPDATE entities SET data=json_set(data,'$.phase','blocked','$.reason','interrupted by a daemon restart') WHERE kind='goal' AND json_extract(data,'$.status')='running' AND NOT EXISTS (SELECT 1 FROM entities waiting WHERE waiting.kind='budget_wait' AND waiting.parent=entities.id)")
        .execute(&mut *tx).await?;
    sqlx::query("UPDATE entities SET data=json_set(data,'$.status','failed','$.error','interrupted by a daemon restart') WHERE kind='handoff' AND json_extract(data,'$.state')='accepted' AND json_extract(data,'$.status')='working' AND NOT EXISTS (SELECT 1 FROM entities waiting WHERE waiting.kind='question' AND waiting.parent=json_extract(entities.data,'$.session_id') AND json_extract(waiting.data,'$.agent_id')=json_extract(entities.data,'$.agent.id') AND json_extract(waiting.data,'$.state')='pending')")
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
        use super::deliver::pr_number;
        assert_eq!(pr_number("https://github.com/acme/api/pull/42\n"), Some(42));
        assert_eq!(pr_number("created"), None);
    }

    #[test]
    fn status_payload_follows_the_contract() {
        let before = json!({"status":"review"});
        let after = json!({"id":"gol_1","status":"done","phase":null,"outcome":"pr_opened",
            "candidate":{"sha":"abc"},"delivery":{"pr_number":42,"pr_url":"https://x/pull/42"}});
        let data = status_payload(&before, &after);
        assert_eq!(data["from"], "review");
        assert_eq!(data["to"], "done");
        assert_eq!(data["pr_number"], 42);
        assert_eq!(data["candidate_sha"], "abc");
        assert!(data.get("goal_id").is_some());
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
