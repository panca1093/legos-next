//! How a goal, an issue and a check change, and what is told about it.

use domain::chat::{ChatInfo, ChatKind};
use domain::work::blocker::Cause;
use domain::work::goal as rules;
use domain::{Error, Kind, Result};
use serde_json::{Value, json};

use super::ports::{Event, Records, Table};
use super::{issues_of, look, packets, tell_goal, tell_issue, text};
use crate::chat::ports::ChatStore;
use crate::chat::send::GoalReply;
use crate::chat::{Author, Part, say};
use crate::ports::{Events, Moment};

fn status_payload(before: &Value, after: &Value) -> Value {
    let delivery = &after["delivery"];
    let mut data = json!({"goal_id":after["id"],"from":before["status"],"to":after["status"],
        "phase":after["phase"]});
    for (key, value) in [
        ("outcome", &after["outcome"]),
        ("candidate_sha", &after["candidate"]["sha"]),
        ("pr_number", &delivery["pr_number"]),
        ("pr_url", &delivery["pr_url"]),
    ] {
        if !value.is_null() {
            data[key] = value.clone();
        }
    }
    data
}

/// Tells what changed between two versions of a goal.
pub async fn tell_changes(
    tx: &mut impl Events<Event>,
    before: &Value,
    after: &Value,
) -> Result<()> {
    if ["status", "phase", "paused"]
        .iter()
        .any(|key| before[key] != after[key])
    {
        let data = status_payload(before, after);
        tell_goal(tx, after, "goal.status_changed", &data).await?;
    }
    if before["delivery"] != after["delivery"] {
        let data = json!({"goal_id":after["id"],"delivery":after["delivery"]});
        tell_goal(tx, after, "goal.delivery_updated", &data).await?;
    }
    Ok(())
}

pub fn drive_state(goal: &mut Value, phase: Option<&str>) {
    if goal["phase"] == "blocked" && phase == Some("working") {
        goal["paused"] = json!(false);
    }
    look::clear(goal);
    goal["phase"] = json!(phase);
    goal["reason"] = Value::Null;
    goal["cause"] = Value::Null;
}

/// Stands a goal still. The reason is only to read; what can be done follows from the cause.
pub fn stand_still(goal: &mut Value, cause: Cause, reason: &str) {
    goal["phase"] = json!("blocked");
    goal["reason"] = json!(reason);
    goal["cause"] = json!(cause.name());
}

/// Why a goal may not spend more, if it may not.
pub fn limit_reached(goal: &Value) -> Option<String> {
    rules::limit_reached(
        goal["used"]["tokens"].as_i64().unwrap_or(0),
        goal["limits"]["tokens"].as_i64().unwrap_or(i64::MAX),
        goal["used"]["minutes"].as_f64().unwrap_or(0.0),
        goal["limits"]["minutes"].as_f64().unwrap_or(f64::MAX),
    )
}

/// Changes a goal, to the status `to` when there is one.
pub async fn change_goal(
    tx: &mut (impl Records + Events<Event> + Moment),
    id: &str,
    to: Option<&str>,
    change: impl FnOnce(&mut Value) + Send,
) -> Result<Value> {
    let (before, _) = tx.get(Table::Goal, id).await?;
    let mut goal = before.clone();
    if let Some(to) = to {
        rules::goal_step(text(&goal, "status"), to)?;
        goal["status"] = json!(to);
    }
    change(&mut goal);
    rules::delivery_change(
        text(&before["delivery"], "state"),
        text(&goal["delivery"], "state"),
    )?;
    tx.save(&goal).await?;
    tell_changes(tx, &before, &goal).await?;
    if matches!(to, Some("done" | "discarded")) {
        packets::settle(tx, id).await?;
    }
    Ok(goal)
}

pub async fn change_issue(
    tx: &mut (impl Records + Events<Event> + Moment),
    id: &str,
    to: &str,
    change: impl FnOnce(&mut Value) + Send,
) -> Result<Value> {
    let (mut issue, _) = tx.get(Table::Issue, id).await?;
    if !(issue["look"] == true && issue["status"] == "done" && to == "todo") {
        rules::issue_step(text(&issue, "status"), to)?;
    }
    let from = text(&issue, "status").to_owned();
    issue["status"] = json!(to);
    issue["cause"] = Value::Null;
    change(&mut issue);
    issue["updated_at"] = json!(tx.now());
    tx.save(&issue).await?;
    follow_review(tx, &issue).await?;
    let data = json!({"issue_id":issue["id"],"from":from,"to":to,"attempt":issue["attempt"],
        "space_id":issue["space_id"],"agent_id":issue["agent_id"],"goal_id":issue["goal_id"]});
    tell_issue(tx, &issue, "issue.state_changed", &data).await?;
    Ok(issue)
}

/// Fails unless the goal still works or waits for review.
pub fn editable(goal: &Value) -> Result<()> {
    rules::editable(text(goal, "status"), text(&goal["delivery"], "state"))
}

/// The check of a review job says what became of the job; only a verdict is read by the driver,
/// which a restart takes away.
async fn follow_review(tx: &mut (impl Records + Events<Event>), issue: &Value) -> Result<()> {
    let Some(check) = issue["review_check_id"].as_str() else {
        return Ok(());
    };
    let state = match text(issue, "status") {
        "in_review" => "running",
        "todo" => "pending",
        "blocked" if issue["report"]["status"] == "blocked" => "pending",
        "blocked" | "cancelled" => "failed",
        _ => return Ok(()),
    };
    let evidence = match text(issue, "status") {
        "blocked" | "cancelled" => match text(issue, "reason") {
            "" => "The review did not finish",
            reason => reason,
        },
        _ => "",
    };
    let (found, _) = tx.get(Table::Check, check).await?;
    let (goal, _) = tx.get(Table::Goal, text(&found, "goal_id")).await?;
    // A check of a later review job is not this one's, and a goal that is closed keeps its checks.
    if found["budget_issue_id"] != issue["id"] || editable(&goal).is_err() {
        return Ok(());
    }
    change_check(tx, check, |check| {
        check["state"] = json!(state);
        check["evidence"] = json!(evidence);
    })
    .await
}

pub async fn change_check(
    tx: &mut (impl Records + Events<Event>),
    id: &str,
    change: impl FnOnce(&mut Value) + Send,
) -> Result<()> {
    let (mut check, _) = tx.get(Table::Check, id).await?;
    let (goal, _) = tx.get(Table::Goal, text(&check, "goal_id")).await?;
    editable(&goal)?;
    change(&mut check);
    tx.save(&check).await?;
    let data = json!({"check_id":check["id"],"state":check["state"],
        "candidate_sha":check["candidate_sha"],"evidence":check["evidence"]});
    let topic = format!("goal:{}", text(&check, "goal_id"));
    tx.publish(&Event {
        topic,
        name: "check.updated",
        data,
    })
    .await
}

/// Writes to the chat that a goal came from, when it came from one.
pub async fn tell_chat(tx: &mut impl ChatStore, goal: &Value, words: &str) -> Result<()> {
    tell_parts(tx, goal, &[Part::Text(words)]).await.map(|_| ())
}

pub async fn tell_parts(
    tx: &mut impl ChatStore,
    goal: &Value,
    parts: &[Part<'_>],
) -> Result<Option<(ChatInfo, String)>> {
    let (kind, id) = match (text(goal, "agent_chat_agent_id"), text(goal, "session_id")) {
        ("", "") => return Ok(None),
        ("", session) => (ChatKind::Session, session),
        (agent, _) => (ChatKind::Agent, agent),
    };
    let chat = match tx.ensure(kind, id).await {
        Ok(chat) => chat,
        Err(error) if error.kind == Kind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let message_id = say(tx, &chat, Author::System, parts).await?;
    Ok(Some((chat, message_id)))
}

/// A later plan step starts only through Continue plan, which checks the order.
pub fn plan_locked(goal: &Value) -> bool {
    rules::plan_locked(
        text(&goal["origin"], "draft_id"),
        goal["origin"]["step"].as_u64().unwrap_or(0),
    )
}

pub async fn begin(
    tx: &mut (impl Records + Events<Event> + Moment + ChatStore),
    goal: Value,
) -> Result<Value> {
    if plan_locked(&goal) {
        return Err(Error::new(
            Kind::PlanStepLocked,
            "Start this plan step with Continue plan",
        ));
    }
    begin_step(tx, goal).await
}

pub async fn begin_step(
    tx: &mut (impl Records + Events<Event> + Moment + ChatStore),
    mut goal: Value,
) -> Result<Value> {
    rules::goal_step(text(&goal, "status"), "running")?;
    if goal["origin"]["by"] == "user" {
        let plan = json!({"issues": issues_of(tx, text(&goal, "id")).await?});
        if super::plan::unfinished(text(&goal, "space_id"), &plan) {
            return Err(Error::new(
                Kind::PlanInvalid,
                "Choose who does it and in which space before the start",
            ));
        }
    }
    let before = goal.clone();
    goal["status"] = json!("running");
    goal["started_at"] = json!(tx.now());
    drive_state(&mut goal, Some("working"));
    tx.save(&goal).await?;
    tell_changes(tx, &before, &goal).await?;
    let title = text(&goal, "title").to_owned();
    tell_chat(tx, &goal, &format!("Started: {title}")).await?;
    Ok(goal)
}

/// A typed "go" starts the one proposed goal of a session.
pub async fn answer_go(
    tx: &mut (impl Records + ChatStore + Moment + Events<Event>),
    chat: &ChatInfo,
    words: &str,
) -> Result<Option<GoalReply>> {
    if !rules::says_go(words) {
        return Ok(None);
    }
    let mut open = Records::list(tx, Table::Goal, Some(&chat.space_id)).await?;
    open.retain(|goal| {
        goal["status"] == "proposed"
            && !plan_locked(goal)
            && chat.kind == ChatKind::Session
            && goal["session_id"] == chat.id.as_str()
    });
    match open.len() {
        0 => Ok(None),
        1 => {
            let goal = begin(tx, open.remove(0)).await?;
            Ok(Some(GoalReply::Started(text(&goal, "id").to_owned())))
        }
        n => Ok(Some(GoalReply::Ambiguous(format!(
            "There are {n} proposed tasks — press Start task on the card you want to start."
        )))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
