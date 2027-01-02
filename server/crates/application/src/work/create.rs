//! The one place that makes a goal, an issue or a check.

use domain::Result;
use serde_json::{Value, json};

use super::ports::{Event, Records, Table};
use super::{public, tell_goal, tell_issue, text, view};
use crate::ports::{Events, Moment};

/// Who asks for a goal, and from where.
pub struct Proposal<'a> {
    pub space_id: &'a str,
    pub session_id: Option<&'a str>,
    pub proposed_by: &'a str,
    pub origin: Value,
}

/// An issue as every one starts, with what the caller knows about it written over it.
fn new_issue(tx: &impl Records, goal: &Value, n: i64, spec: &Value) -> Value {
    let mut issue = json!({
        "id": tx.new_id("iss"), "goal_id": goal["id"], "space_id": goal["space_id"], "n": n,
        "parent_id": null, "escalates": null, "worktree_id": null, "status": "todo",
        "run_id": null, "reason": null, "attempt": 0, "report": null, "review_notes": [],
        "blocked_by": [],
    });
    if let (Some(issue), Some(spec)) = (issue.as_object_mut(), spec.as_object()) {
        issue.extend(spec.clone());
    }
    issue
}

/// A proposed goal with the issues and checks of its plan.
pub async fn goal(
    tx: &mut (impl Records + Events<Event> + Moment),
    from: Proposal<'_>,
    plan: &Value,
) -> Result<Value> {
    let mut goal = json!({
        "id": tx.new_id("gol"), "space_id": from.space_id, "session_id": from.session_id,
        "title": plan["title"], "type": plan["type"], "status": "proposed", "phase": null,
        "proposed_by": from.proposed_by, "origin": from.origin, "limits": plan["limits"],
        "done_criteria": plan.get("done_criteria").cloned().unwrap_or_else(|| json!([])),
        "used": {"minutes": 0, "tokens": 0}, "outcome": null, "candidate": null,
        "delivery": null, "fix_rounds": 0, "reason": null, "started_at": null,
        "closed_at": null, "created_at": tx.now(),
    });
    if let Some(files) = plan.get("files") {
        goal["files"] = files.clone();
    }
    tx.add(Table::Goal, from.space_id, &goal).await?;
    contents(tx, &goal, plan).await?;
    let data = view(tx, goal.clone()).await?;
    tell_goal(tx, &goal, "goal.proposed", &data).await?;
    Ok(goal)
}

/// The issues and checks of a goal that has none.
pub async fn contents(tx: &mut impl Records, goal: &Value, plan: &Value) -> Result<()> {
    let id = text(goal, "id");
    for (n, issue) in plan["issues"].as_array().into_iter().flatten().enumerate() {
        let issue = new_issue(tx, goal, n as i64, issue);
        tx.add(Table::Issue, id, &issue).await?;
    }
    for (n, check) in plan["checks"].as_array().into_iter().flatten().enumerate() {
        let mut check = check.clone();
        if let Some(check) = check.as_object_mut() {
            let fields = json!({"id":tx.new_id("chk"),"n":n,"goal_id":goal["id"],"state":"pending",
                "candidate_sha":null,"evidence":""});
            check.extend(fields.as_object().cloned().unwrap_or_default());
        }
        tx.add(Table::Check, id, &check).await?;
    }
    Ok(())
}

/// One more issue of a goal, after its others.
pub async fn issue(
    tx: &mut (impl Records + Events<Event>),
    goal: &Value,
    spec: Value,
) -> Result<Value> {
    let next = tx
        .list(Table::Issue, Some(text(goal, "id")))
        .await?
        .iter()
        .map(|issue| issue["n"].as_i64().unwrap_or_default())
        .max()
        .map_or(0, |n| n + 1);
    let issue = new_issue(tx, goal, next, &spec);
    tx.add(Table::Issue, text(goal, "id"), &issue).await?;
    tell_issue(tx, &issue, "issue.created", &public(issue.clone())).await?;
    Ok(issue)
}

/// The goal of a routine and its only issue. It starts at once, so nothing is told.
/// Returns the ids of both.
pub(super) async fn routine_goal(
    tx: &mut (impl Records + Moment),
    routine: &Value,
) -> Result<(String, String)> {
    let space = text(routine, "space_id");
    let now = tx.now();
    let goal_id = tx.new_id("gol");
    let goal = json!({
        "id": goal_id, "space_id": space, "session_id": routine["session_id"],
        "title": routine["title"], "type": "research", "status": "running", "phase": "working",
        "reason": null, "proposed_by": routine["agent_id"], "limits": {},
        "used": {"minutes": 0, "tokens": 0}, "progress": 0, "candidate": null,
        "delivery": null, "outcome": null, "origin": {"routine_id": routine["id"]},
        "started_at": now, "closed_at": null, "created_at": now,
    });
    let spec = json!({"key": "run", "source_id": null, "wake_reason": "schedule",
        "agent_id": routine["agent_id"], "kind": "read", "title": routine["title"],
        "brief": routine["brief"], "created_at": now});
    let issue = new_issue(tx, &goal, 0, &spec);
    let issue_id = text(&issue, "id").to_owned();
    tx.add(Table::Goal, space, &goal).await?;
    tx.add(Table::Issue, &goal_id, &issue).await?;
    Ok((goal_id, issue_id))
}
