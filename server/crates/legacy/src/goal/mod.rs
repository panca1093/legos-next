use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use domain::work::goal as rules;
use infrastructure::work::git;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::{
    Daemon,
    chat::{self, Chat, Kind},
    http::{self, Error, Result, json_response, snapshot, workspace},
    hub,
    mcp::Scope,
    ops,
    store::{self, field},
    turn, work_area,
};
use application::work::{self, state};

mod api;
mod deliver;
mod drive;
pub mod handoff;
mod plan;

pub(crate) use drive::limit_reached;
pub(crate) use plan::create_goal;
pub use plan::{normalize, propose, report};
use {drive::*, plan::*};

pub fn routes(route: &mut Router) {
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
    route.get("/issues/{id}/runs", api::runs);
    route.post("/issues/{id}/cancel", api::cancel_issue);
    route.post("/issues/{id}/retry", api::retry_issue);
    handoff::routes(route);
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

pub(crate) async fn issues_of(db: &mut SqliteConnection, goal: &str) -> Result<Vec<Value>> {
    Ok(work::issues_of(&mut work_area::within(db), goal).await?)
}

pub(super) use work::public;
pub(crate) use work::state::{drive_state, plan_locked};

pub(super) async fn view(db: &mut SqliteConnection, goal: Value) -> Result<Value> {
    Ok(work::view(&mut work_area::within(db), goal).await?)
}

pub(super) async fn emit_goal(
    db: &mut SqliteConnection,
    goal: &Value,
    event: &'static str,
    data: &Value,
) -> Result<()> {
    Ok(work::tell_goal(&mut work_area::within(db), goal, event, data).await?)
}

pub(crate) async fn emit_changes(
    db: &mut SqliteConnection,
    before: &Value,
    after: &Value,
) -> Result<()> {
    Ok(state::tell_changes(&mut work_area::within(db), before, after).await?)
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
    change: impl FnOnce(&mut Value) + Send,
) -> Result<Value> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let goal = state::change_goal(&mut work_area::within(&mut tx), id, to, change).await?;
    tx.commit().await?;
    hub::notify(daemon);
    if let Some(end @ ("done" | "discarded")) = to {
        crate::memory::of(daemon).settle(id, end == "done").await;
    }
    Ok(goal)
}

pub(super) fn transition(goal: &Value, to: &str) -> Result<()> {
    Ok(rules::goal_step(field(goal, "status"), to)?)
}

pub(super) async fn set_check_in(
    db: &mut SqliteConnection,
    id: &str,
    change: impl FnOnce(&mut Value) + Send,
) -> Result<()> {
    Ok(state::change_check(&mut work_area::within(db), id, change).await?)
}

/// Rerun and note fixes only make sense while the goal still works or waits for review.
pub(crate) fn editable(goal: &Value) -> Result<()> {
    Ok(state::editable(goal)?)
}

pub(super) async fn set_issue(
    daemon: &Daemon,
    id: &str,
    to: &str,
    change: impl FnOnce(&mut Value) + Send,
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
    change: impl FnOnce(&mut Value) + Send,
) -> Result<Value> {
    Ok(state::change_issue(&mut work_area::within(db), id, to, change).await?)
}

pub(super) async fn set_check(
    daemon: &Daemon,
    id: &str,
    change: impl FnOnce(&mut Value) + Send,
) -> Result<()> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    set_check_in(&mut tx, id, change).await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(())
}

pub(crate) async fn add_issue_in(
    tx: &mut SqliteConnection,
    goal: &Value,
    spec: Value,
) -> Result<Value> {
    Ok(work::create::issue(&mut work_area::within(tx), goal, spec).await?)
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

pub(crate) async fn begin(db: &mut SqliteConnection, goal: Value) -> Result<Value> {
    Ok(state::begin(&mut work_area::within(db), goal).await?)
}

pub(crate) async fn begin_step(db: &mut SqliteConnection, goal: Value) -> Result<Value> {
    Ok(state::begin_step(&mut work_area::within(db), goal).await?)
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
    if !rules::says_go(text) {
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
