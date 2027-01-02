//! Goals, issues, checks, packets and routines. Their records pass through as the stored JSON.

pub mod actions;
pub mod blockers;
pub mod create;
pub mod deliver;
pub mod drafts;
pub mod drive;
pub mod drivers;
pub mod ending;
pub mod escalate;
pub mod goals;
pub mod handoff;
pub mod home;
pub mod look;
pub mod packets;
pub mod plan;
pub mod ports;
mod prompt;
pub mod questions;
mod repair;
pub mod reports;
pub mod routines;
pub mod send;
pub mod state;

use domain::{Error, Result};
use serde_json::{Value, json};

use crate::ports::Events;
use ports::{Adapters, Event, Records, Table};

type Tx<A> = <<A as Adapters>::Db as crate::ports::Database>::Tx;
pub struct Work<A: Adapters> {
    pub db: A::Db,
    pub node: A::Node,
}

fn text<'a>(record: &'a Value, key: &str) -> &'a str {
    record[key].as_str().unwrap_or("")
}

/// A record as clients see it, without its place among its siblings.
pub fn public(mut record: Value) -> Value {
    if let Some(object) = record.as_object_mut() {
        object.remove("n");
    }
    record
}

fn in_order(mut records: Vec<Value>) -> Vec<Value> {
    records.sort_by_key(|record| record["n"].as_i64().unwrap_or_default());
    records
}

pub async fn issues_of(tx: &mut impl Records, goal: &str) -> Result<Vec<Value>> {
    let mut jobs = tx.list(Table::Issue, Some(goal)).await?;
    jobs.retain(|job| job["look"] != true);
    Ok(in_order(jobs))
}

/// The comments of an issue, oldest first: ids of one millisecond have no order.
pub async fn comments_of(tx: &mut impl Records, issue: &str) -> Result<Vec<Value>> {
    let mut comments = tx.list(Table::Comment, Some(issue)).await?;
    comments.sort_by_key(|comment| comment["seq"].as_i64().unwrap_or_default());
    Ok(comments)
}

/// A goal with its issues, checks and progress.
pub async fn view(tx: &mut impl Records, mut goal: Value) -> Result<Value> {
    let id = text(&goal, "id").to_owned();
    let (looks, issues): (Vec<_>, Vec<_>) = in_order(tx.list(Table::Issue, Some(&id)).await?)
        .into_iter()
        .partition(|i| i["look"] == true);
    if !looks.is_empty() {
        goal["looks"] = json!(looks.into_iter().map(public).collect::<Vec<_>>());
    }
    if goal["phase"] != "blocked" || goal["status"] != "running" {
        look::clear(&mut goal);
    }
    let done = issues
        .iter()
        .filter(|issue| issue["status"] == "done")
        .count();
    goal["progress"] = json!(if issues.is_empty() {
        0.0
    } else {
        done as f64 / issues.len() as f64
    });
    let checks = in_order(tx.list(Table::Check, Some(&id)).await?);
    goal["checks"] = json!(checks.into_iter().map(public).collect::<Vec<_>>());
    goal["issues"] = json!(issues.into_iter().map(public).collect::<Vec<_>>());
    goal["blockers"] = json!(blockers::of(tx, &goal).await?);
    repair::refresh(&mut goal);
    Ok(goal)
}

async fn publish(
    tx: &mut impl Events<Event>,
    topics: impl IntoIterator<Item = String>,
    name: &'static str,
    data: &Value,
) -> Result<()> {
    for topic in topics {
        let data = data.clone();
        tx.publish(&Event { topic, name, data }).await?;
    }
    Ok(())
}

/// Tells an event of a goal to the goal, its space and the chat it came from.
pub async fn tell_goal(
    tx: &mut impl Events<Event>,
    goal: &Value,
    name: &'static str,
    data: &Value,
) -> Result<()> {
    let place = match text(goal, "space_id") {
        "" => "node".to_owned(),
        space => format!("space:{space}"),
    };
    let mut topics = vec![format!("goal:{}", text(goal, "id")), place];
    if !text(goal, "session_id").is_empty() {
        topics.push(format!("session:{}", text(goal, "session_id")));
    } else if !text(goal, "agent_chat_agent_id").is_empty() {
        topics.push(format!("agent:{}", text(goal, "agent_chat_agent_id")));
    }
    publish(tx, topics, name, data).await
}

pub async fn tell_issue(
    tx: &mut impl Events<Event>,
    issue: &Value,
    name: &'static str,
    data: &Value,
) -> Result<()> {
    let topics = [
        format!("issue:{}", text(issue, "id")),
        format!("goal:{}", text(issue, "goal_id")),
        format!("space:{}", text(issue, "space_id")),
    ];
    publish(tx, topics, name, data).await
}

/// The record of a space that is not archived.
async fn open_space(tx: &mut impl Records, id: &str) -> Result<Value> {
    let (space, _) = tx.get(Table::Space, id).await?;
    if space["archived"] == true {
        return Err(Error::not_found());
    }
    Ok(space)
}
