//! The read-only conversation of one stop has its own driver and no job dependencies.

use domain::chat::turn::{Ended, TurnState};
use domain::{Error, Kind, Result};
use serde_json::{Value, json};

use super::ports::{Adapters, Event, Node, Records, Table};
use super::{
    Work, comments_of, create, escalate, issues_of, open_space, state::change_issue, tell_goal,
    text,
};
use crate::ports::{Changes, Database, Events, Moment, Transaction};

pub(super) fn clear(goal: &mut Value) {
    if let Some(data) = goal.as_object_mut() {
        data.remove("current_look_id");
        data.remove("look_error");
    }
}

pub(super) fn current(goal: &Value, issue: &Value) -> bool {
    goal["status"] == "running"
        && goal["phase"] == "blocked"
        && goal["current_look_id"] == issue["id"]
        && issue["look"] == true
}

pub(super) async fn queue(tx: &mut impl Records, issue: &Value) -> Result<()> {
    let id = text(issue, "id");
    tx.add(
        Table::LookWait,
        text(issue, "goal_id"),
        &json!({"id":format!("look:{id}"),"issue_id":id}),
    )
    .await
}

pub(super) async fn dequeue(tx: &mut impl Records, id: &str) -> Result<()> {
    tx.remove(Table::LookWait, &format!("look:{id}")).await?;
    Ok(())
}

pub async fn request(
    tx: &mut (impl Records + Events<Event> + Moment),
    mut goal: Value,
) -> Result<()> {
    if goal["current_look_id"].is_string()
        || goal["look_error"].is_string()
        || goal["paused"] == true
        || goal["status"] != "running"
        || goal["phase"] != "blocked"
    {
        return Ok(());
    }
    let jobs = issues_of(tx, text(&goal, "id")).await?;
    let stopped = jobs
        .iter()
        .filter(|job| job["status"] == "blocked" || job["status"] == "cancelled");
    let awaiting: Vec<Value> = tx
        .escalations(text(&goal, "id"))
        .await?
        .into_iter()
        .filter(|p| p["to"]["kind"] == "human" && p["status"] == "awaiting")
        .collect();
    let active_esc_packet = |pid: &str| {
        jobs.iter().any(|job| {
            !matches!(text(job, "status"), "cancelled" | "done")
                && job["escalates"].is_string()
                && job["human_packet_id"].as_str() == Some(pid)
        })
    };
    let has_active_esc_question = awaiting
        .iter()
        .any(|p| p["id"].as_str().is_some_and(&active_esc_packet));
    let has_other_question = awaiting
        .iter()
        .any(|p| p["id"].as_str().is_some_and(|pid| !active_esc_packet(pid)));
    let has_other_blocker = super::state::limit_reached(&goal).is_some()
        || has_other_question
        || stopped.clone().any(|job| {
            !job["escalates"].is_string()
                && !(super::blockers::cause_of(job) == domain::work::blocker::Cause::Question
                    && job["escalation"].is_string())
        });
    if goal["cause"] == "question" && !has_other_blocker && has_active_esc_question {
        return Ok(());
    }
    let Ok(space) = open_space(tx, text(&goal, "space_id")).await else {
        return Ok(());
    };
    let worker = stopped
        .clone()
        .find(|job| !job["escalates"].is_string())
        .or_else(|| jobs.iter().find(|job| job["status"] == "in_progress"));
    let agents = tx.list(Table::Agent, None).await?;
    let member = |id: &str| {
        agents
            .iter()
            .find(|a| a["id"] == id && escalate::allowed(&space, a))
    };
    let caller = worker.map_or("", |w| text(w, "agent_id"));
    let manager = member(caller).map_or("", |a| text(a, "reports_to"));
    let planner = if goal["origin"]["by"] == "user" {
        ""
    } else {
        text(&goal, "proposed_by")
    };
    let lead = [manager, planner, text(&space, "lead_agent_id")]
        .into_iter()
        .filter(|id| !id.is_empty() && *id != caller && *id != "human")
        .filter_map(member)
        .find(|a| escalate::can_receive(a));
    let Some(lead) = lead else {
        goal["look_error"] = json!("No lead is available to inspect this task.");
        return tx.save(&goal).await;
    };
    let engine_key = text(lead, "engine_id").strip_prefix("eng_").unwrap_or("");
    if domain::engines::registry_entry(engine_key).is_some_and(|e| !e.read_only_enforced) {
        goal["look_error"] = json!("The engine cannot enforce read-only mode");
        return tx.save(&goal).await;
    }
    let key = tx.new_id("look");
    let issue=create::issue(tx,&goal,json!({"key":key,"agent_id":lead["id"],"look":true,"kind":"read",
        "source_id":worker.and_then(|w|w.get("source_id")),"title":"Inspect this stopped task",
        "brief":"Explain what stopped, why, the evidence and what would fix it. Answer the owner here. Inspect only. Never edit or run a command that changes anything. Use propose_repair only for a listed answer, retry or continue action, or message with text for a retryable job. Only the owner can raise limits or decide on secrets, money and product choices. Do not call issue_report.",
        "created_at":tx.now()})).await?;
    goal["current_look_id"] = issue["id"].clone();
    tx.save(&goal).await?;
    queue(tx, &issue).await
}

pub(super) async fn finish(
    tx: &mut (impl Records + Events<Event> + Moment),
    goal: &Value,
    issue: Value,
    run: &str,
    end: &Ended,
    used: i64,
) -> Result<()> {
    let id = text(&issue, "id");
    let told = issue["told_seq"].as_i64().unwrap_or(0);
    let again = current(goal, &issue)
        && comments_of(tx, id)
            .await?
            .iter()
            .any(|c| c["seq"].as_i64() > Some(told));
    let reason = (end.state != TurnState::Completed).then(|| {
        end.error
            .as_deref()
            .unwrap_or("The lead stopped before answering.")
            .to_owned()
    });
    let updated = change_issue(tx, id, if again { "todo" } else { "done" }, |i| {
        i["ended_run"] = json!(run);
        i["used_tokens"] = json!(i["used_tokens"].as_i64().unwrap_or(0) + used);
        if end.state == TurnState::Completed {
            i["last_comment_seq"] = json!(told);
        } else if let Some(reason) = &reason {
            i["reason"] = json!(reason);
        }
        if again {
            i["wake_reason"] = json!("message");
        }
    })
    .await?;
    if current(goal, &issue) {
        if let Some(reason) = reason.filter(|_| !again) {
            let mut next = goal.clone();
            next["look_error"] = json!(reason);
            tx.save(&next).await?;
            tell_goal(
                tx,
                &next,
                "goal.status_changed",
                &json!({"goal_id":next["id"],"from":"running","to":"running","phase":"blocked"}),
            )
            .await?;
        } else if end.state == TurnState::Completed && goal["look_error"].is_string() {
            let mut next = goal.clone();
            if let Some(data) = next.as_object_mut() {
                data.remove("look_error");
            }
            tx.save(&next).await?;
            tell_goal(
                tx,
                &next,
                "goal.status_changed",
                &json!({"goal_id":next["id"],"from":"running","to":"running","phase":"blocked"}),
            )
            .await?;
        }
    }
    if again {
        queue(tx, &updated).await?;
    }
    Ok(())
}

impl<A: Adapters> Work<A> {
    pub async fn pending_looks(&self) -> Result<Vec<String>> {
        let mut tx = self.db.read().await?;
        Ok(Records::list(&mut tx, Table::LookWait, None)
            .await?
            .iter()
            .map(|item| text(item, "issue_id").to_owned())
            .collect())
    }

    pub async fn inspect_stop(&self, id: &str) -> Result<()> {
        let issue = self.db.read().await?.get(Table::Issue, id).await?.0;
        let goal = self.current(text(&issue, "goal_id")).await?;
        let active = current(&goal, &issue);
        if active && goal["paused"] == true {
            return Ok(());
        }
        let result = if active {
            self.run_issue(&goal, &issue).await
        } else {
            Ok(false)
        };
        if matches!(result, Ok(true)) || self.node.is_stopping() {
            return Ok(());
        }
        let mut tx = self.db.begin().await?;
        let (mut goal, _) = tx.get(Table::Goal, text(&goal, "id")).await?;
        let (issue, _) = tx.get(Table::Issue, id).await?;
        if issue["status"] != "todo" {
            return Ok(());
        }
        if current(&goal, &issue) {
            let Err(error) = result else { return Ok(()) };
            clear(&mut goal);
            goal["look_error"] = json!(error.to_string());
            tx.save(&goal).await?;
            tell_goal(
                &mut tx,
                &goal,
                "goal.status_changed",
                &json!({"goal_id":goal["id"],"from":"running","to":"running","phase":"blocked"}),
            )
            .await?;
        }
        dequeue(&mut tx, id).await?;
        change_issue(&mut tx, id, "cancelled", |_| {}).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(())
    }
}

pub(super) async fn check_lead(tx: &mut impl Records, goal: &Value, agent: &Value) -> Result<()> {
    let space = open_space(tx, text(goal, "space_id")).await?;
    if !escalate::allowed(&space, agent) || !escalate::can_receive(agent) {
        return Err(Error::new(
            Kind::Forbidden,
            "The lead is no longer available in this space.",
        ));
    }
    Ok(())
}

pub async fn recover(tx: &mut (impl Records + Events<Event> + Moment)) -> Result<Vec<String>> {
    let recovered = tx.repair_after_restart().await?;
    for goal in recovered.stopped {
        request(tx, goal).await?;
    }
    for issue in recovered.lost_looks {
        let id = text(&issue, "id");
        let (goal, _) = tx.get(Table::Goal, text(&issue, "goal_id")).await?;
        let read = issue["last_comment_seq"].as_i64().unwrap_or(0);
        let unread = comments_of(tx, id)
            .await?
            .iter()
            .any(|c| c["seq"].as_i64() > Some(read));
        if current(&goal, &issue) && (issue["ended_run"].is_null() || unread) {
            change_issue(tx, id, "todo", |i| {
                i["wake_reason"] = json!(if unread { "message" } else { "assigned" });
            })
            .await?;
            queue(tx, &issue).await?;
        }
    }
    Ok(recovered.resume)
}
