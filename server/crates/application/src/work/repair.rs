//! The lead offers a repair. The owner alone can take it, while the same stop still holds.

use domain::chat::ChatInfo;
use domain::{Error, Kind, Result};
use serde_json::{Value, json};

use super::ports::{Adapters, Event, Node, Records, Table};
use super::{Work, blockers, goals, open_space, tell_issue, text, view};
use crate::ports::{Changes, Database, Events, Transaction};
use crate::required;

fn outdated() -> Error {
    Error::new(Kind::InvalidTransition, "This repair no longer applies")
}

fn listed<'a>(goal: &'a Value, repair: &Value) -> Option<(&'a Value, &'a Value)> {
    let action = match text(repair, "kind") {
        "message" => "retry",
        kind @ ("retry" | "continue" | "answer") => kind,
        _ => return None,
    };
    let listed = blockers::listed(goal, text(repair, "blocker_id"), action)?;
    if repair["kind"] == "message" {
        let job = goal["issues"]
            .as_array()?
            .iter()
            .find(|job| job["id"] == listed.0["issue_id"])?;
        if job["escalates"].is_string() {
            return None;
        }
    }
    Some(listed)
}

pub(super) fn refresh(goal: &mut Value) {
    let Some(looks) = goal.get_mut("looks") else {
        return;
    };
    let mut looks = looks.take();
    for issue in looks.as_array_mut().into_iter().flatten() {
        let repair = &issue["repair"];
        if repair["state"] == "pending"
            && (issue["id"] != goal["current_look_id"]
                || listed(goal, repair)
                    .is_none_or(|(blocker, _)| blocker != &issue["repair_blocker"]))
        {
            issue["repair"]["state"] = json!("outdated");
        }
        if let Some(issue) = issue.as_object_mut() {
            issue.remove("repair_blocker");
        }
    }
    goal["looks"] = looks;
}

async fn save(tx: &mut (impl Records + Events<Event>), issue: &Value) -> Result<()> {
    tx.save(issue).await?;
    let data = json!({"issue_id":issue["id"],"goal_id":issue["goal_id"],"repair_id":issue["repair"]["id"],"state":issue["repair"]["state"]});
    tell_issue(tx, issue, "issue.repair_changed", &data).await
}

impl<A: Adapters> Work<A> {
    pub async fn propose_repair(
        &self,
        chat: &ChatInfo,
        agent: &str,
        args: &Value,
    ) -> Result<Value> {
        let issue = &chat.id;
        let mut tx = self.db.begin().await?;
        let (mut look, _) = tx.get(Table::Issue, issue).await?;
        if look["look"] != true || look["status"] != "in_progress" || look["agent_id"] != agent {
            return Err(Error::new(
                Kind::Forbidden,
                "Only the lead inspecting this task can offer a repair",
            ));
        }
        let (goal, _) = tx.get(Table::Goal, text(&look, "goal_id")).await?;
        if !super::look::current(&goal, &look) || goal["id"] != chat.goal_id {
            return Err(outdated());
        }
        open_space(&mut tx, text(&goal, "space_id")).await?;
        let goal = view(&mut tx, goal).await?;
        let source = self.node.source(chat, agent).ok_or_else(outdated)?;
        let kind = required(args, "kind", 20)?;
        let blocker_id = required(args, "blocker_id", 200)?;
        let mut repair = json!({"id":tx.new_id("rpr"),"message_id":source.turn_id,"blocker_id":blocker_id,"kind":kind,"state":"pending"});
        let (blocker, _) = listed(&goal, &repair).ok_or_else(outdated)?;
        if let Some(id) = blocker["issue_id"].as_str() {
            repair["issue_id"] = json!(id);
        }
        let words = matches!(kind, "answer" | "message");
        if words {
            repair["text"] = json!(required(args, "text", 20000)?);
        }
        if args
            .as_object()
            .is_none_or(|fields| fields.len() != if words { 3 } else { 2 })
        {
            return Err(Error::new(Kind::Validation, "Unexpected repair fields"));
        }
        look["repair_blocker"] = blocker.clone();
        look["repair"] = repair.clone();
        save(&mut tx, &look).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(repair)
    }

    pub async fn approve_repair(&self, id: &str, repair_id: &str) -> Result<Value> {
        let mut tx = self.db.begin().await?;
        let (goal, _) = tx.get(Table::Goal, id).await?;
        open_space(&mut tx, text(&goal, "space_id")).await?;
        let goal = view(&mut tx, goal).await?;
        let look = goal["looks"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|look| look["id"] == goal["current_look_id"] && look["repair"]["id"] == repair_id)
            .ok_or_else(outdated)?;
        let repair = &look["repair"];
        if repair["state"] != "pending" {
            return Err(outdated());
        }
        let (blocker, action) = listed(&goal, repair).ok_or_else(outdated)?;
        let mut record = tx.get(Table::Issue, text(look, "id")).await?.0;
        record["repair"]["state"] = json!("applied");
        save(&mut tx, &record).await?;
        if repair["kind"] == "message" {
            let (job, _) = tx.get(Table::Issue, text(blocker, "issue_id")).await?;
            goals::add_comment(&mut tx, &job, required(repair, "text", 20000)?, vec![]).await?;
        }
        self.apply_action(tx, id, (blocker, action), repair["text"].as_str(), vec![])
            .await
    }
}
