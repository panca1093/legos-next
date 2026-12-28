//! What the user does with a goal, its issues and its checks.

use std::collections::BTreeMap;

use domain::work::blocker::Cause;
use domain::work::goal::{self as rules, MAX_FIX_ROUNDS};
use domain::{Error, Kind, Result};
use serde_json::{Value, json};

use super::escalate::complete_from_retry;
use super::ports::{Adapters, Node, Records, Table};
use super::state::{begin, change_check, change_goal, change_issue, drive_state, editable};
use super::{Work, blockers, create, issues_of, public, state, text, view};
use crate::ports::{Changes, Database, Moment, Transaction};

fn refused(detail: &str) -> Error {
    Error::new(Kind::InvalidTransition, detail)
}

/// The agent of the last issue that changed code.
pub fn last_editor(goal: &Value) -> Option<String> {
    goal["issues"]
        .as_array()?
        .iter()
        .rev()
        .find(|issue| issue["kind"] == "edit" && issue["status"] == "done")
        .map(|issue| text(issue, "agent_id").to_owned())
}

impl<A: Adapters> Work<A> {
    /// A goal as clients see it, without the event number and version of a read.
    pub(super) async fn current(&self, id: &str) -> Result<Value> {
        let mut tx = self.db.read().await?;
        let (goal, _) = tx.get(Table::Goal, id).await?;
        view(&mut tx, goal).await
    }

    /// Changes a goal and tells it. A goal that ends settles what was learned for it.
    pub async fn change_goal(
        &self,
        id: &str,
        to: Option<&str>,
        change: impl FnOnce(&mut Value) + Send,
    ) -> Result<Value> {
        let mut tx = self.db.begin().await?;
        let goal = change_goal(&mut tx, id, to, change).await?;
        tx.commit().await?;
        self.node.notify();
        if let Some(end @ ("done" | "discarded")) = to {
            self.node.settle(id, end == "done").await;
        }
        Ok(goal)
    }

    pub(super) async fn change_issue(
        &self,
        id: &str,
        to: &str,
        change: impl FnOnce(&mut Value) + Send,
    ) -> Result<Value> {
        let mut tx = self.db.begin().await?;
        let issue = change_issue(&mut tx, id, to, change).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(issue)
    }

    pub(super) async fn change_check(
        &self,
        id: &str,
        change: impl FnOnce(&mut Value) + Send,
    ) -> Result<()> {
        let mut tx = self.db.begin().await?;
        change_check(&mut tx, id, change).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(())
    }

    pub(super) async fn add_issue(&self, goal: &Value, spec: Value) -> Result<Value> {
        let mut tx = self.db.begin().await?;
        let issue = create::issue(&mut tx, goal, spec).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(issue)
    }

    /// Lets a running goal go on where it stopped.
    pub async fn resume(&self, goal: &str) -> Result<()> {
        let running = self
            .change_goal(goal, None, |goal| {
                if goal["status"] == "running" {
                    drive_state(goal, Some("working"));
                }
            })
            .await?;
        if running["status"] == "running" {
            self.node.drive(goal);
        }
        Ok(())
    }

    /// While a goal is paused no new turn of it starts. Turns that run are finished.
    pub async fn pause(&self, id: &str, paused: bool) -> Result<Value> {
        let goal = self.current(id).await?;
        let stuck = !paused && blockers::can_continue(&goal);
        if goal["status"] != "running" || ((goal["paused"] == true) == paused && !stuck) {
            return Err(refused(if paused {
                "Only a running goal can be paused"
            } else {
                "The goal is not paused"
            }));
        }
        let goal = self
            .change_goal(id, None, |goal| {
                // It may have reached its review since the look above.
                if goal["status"] == "running" {
                    goal["paused"] = json!(paused);
                    // The user asks again, so a failing check has its repairs again.
                    if stuck && goal["fix_rounds"].as_i64() >= Some(MAX_FIX_ROUNDS) {
                        goal["fix_rounds"] = json!(0);
                    }
                }
            })
            .await?;
        if stuck {
            self.resume(id).await?;
        } else if !paused && goal["phase"] != "blocked" {
            self.node.drive(id);
        }
        self.current(id).await
    }

    pub async fn start(&self, id: &str) -> Result<Value> {
        let mut tx = self.db.begin().await?;
        let (goal, _) = tx.get(Table::Goal, id).await?;
        begin(&mut tx, goal).await?;
        tx.commit().await?;
        self.node.notify();
        self.node.drive(id);
        self.current(id).await
    }

    async fn discard(&self, id: &str, outcome: &str) -> Result<Value> {
        let closed_at = self.db.read().await?.now();
        let goal = self
            .change_goal(id, Some("discarded"), |goal| {
                goal["outcome"] = json!(outcome);
                goal["closed_at"] = json!(closed_at);
                drive_state(goal, None);
            })
            .await?;
        let mut tx = self.db.begin().await?;
        for issue in issues_of(&mut tx, id).await? {
            if matches!(text(&issue, "status"), "in_progress" | "in_review") {
                self.node.stop_turn(text(&issue, "id"));
            }
        }
        tx.cancel_checks(id).await?;
        let words = format!("{}: {}", text(&goal, "title"), outcome);
        state::tell_chat(&mut tx, &goal, &words).await?;
        tx.commit().await?;
        self.node.notify();
        self.current(id).await
    }

    pub async fn decline(&self, id: &str) -> Result<Value> {
        if self.current(id).await?["status"] != "proposed" {
            return Err(refused("Only a proposed goal can be declined"));
        }
        self.discard(id, "declined").await
    }

    pub async fn cancel(&self, id: &str) -> Result<Value> {
        self.discard(id, "cancelled").await
    }

    /// New limits, by name. A goal that stopped at one goes on.
    pub async fn limits(&self, id: &str, wanted: &BTreeMap<&str, i64>) -> Result<Value> {
        let goal = self.current(id).await?;
        let mut limits = goal["limits"].clone();
        for (&key, &value) in wanted {
            if !rules::limit_in_range(key, value) {
                return Err(Error::new(
                    Kind::Validation,
                    format!("{key} is out of range"),
                ));
            }
            limits[key] = json!(value);
        }
        let resume = goal["status"] == "running" && goal["phase"] == "blocked";
        self.change_goal(id, None, |goal| {
            goal["limits"] = limits;
            if resume {
                drive_state(goal, Some("working"));
            }
        })
        .await?;
        if resume {
            self.node.drive(id);
        }
        self.current(id).await
    }

    pub async fn cancel_issue(&self, id: &str) -> Result<Value> {
        let issue = self.change_issue(id, "cancelled", |_| {}).await?;
        self.node.stop_turn(id);
        Ok(public(issue))
    }

    /// Runs a stopped issue again, with the user's answer when there is one. An escalation issue
    /// answers its chain instead.
    pub async fn retry_issue(
        &self,
        id: &str,
        answer: Option<&str>,
        token_budget: Option<i64>,
    ) -> Result<Value> {
        let existing = self.db.read().await?.get(Table::Issue, id).await?.0;
        if matches!(text(&existing, "status"), "in_progress" | "in_review") {
            return Err(refused("The job is still running"));
        }
        let out_of_tokens =
            existing["status"] == "blocked" && blockers::cause_of(&existing) == Cause::JobTokens;
        let enough = token_budget > existing["used_tokens"].as_i64().or(Some(0));
        if out_of_tokens != token_budget.is_some() || out_of_tokens && !enough {
            return Err(refused(if out_of_tokens {
                "The job has used up its tokens; give it a higher token_budget"
            } else {
                "Only a job that has used up its tokens can get more"
            }));
        }
        let mut tx = self.db.begin().await?;
        if complete_from_retry(&mut tx, &existing, answer).await? {
            let updated = tx.get(Table::Issue, id).await?.0;
            tx.commit().await?;
            self.node.notify();
            self.resume(text(&existing, "goal_id")).await?;
            return Ok(public(updated));
        }
        drop(tx);
        let issue = self
            .change_issue(id, "todo", |issue| {
                if let Some(answer) = answer {
                    let brief = format!("{}\n\nAnswer: {answer}", text(issue, "brief"));
                    issue["brief"] = json!(brief);
                }
                if token_budget.is_some() {
                    issue["token_budget"] = json!(token_budget);
                }
                issue["reason"] = Value::Null;
                issue["wake_reason"] = json!("answered");
            })
            .await?;
        self.resume(text(&issue, "goal_id")).await?;
        Ok(public(issue))
    }

    /// Runs a check again.
    pub async fn rerun(&self, check: &str) -> Result<()> {
        let goal = {
            let mut tx = self.db.read().await?;
            let (check, _) = tx.get(Table::Check, check).await?;
            text(&check, "goal_id").to_owned()
        };
        let current = self.current(&goal).await?;
        editable(&current)?;
        if current["phase"] == "blocked" && !blockers::can_continue(&current) {
            return Err(refused("Something else keeps the goal from going on"));
        }
        self.change_check(check, |check| {
            check["state"] = json!("pending");
            check["candidate_sha"] = Value::Null;
        })
        .await?;
        if self.current(&goal).await?["status"] == "review" {
            self.change_goal(&goal, Some("running"), |goal| {
                drive_state(goal, Some("working"));
            })
            .await?;
        }
        self.resume(&goal).await
    }

    /// Sends a goal in review back to work, with one more issue.
    pub async fn reopen(&self, id: &str, follow_up: &str, agent: Option<&str>) -> Result<Value> {
        let goal = self.current(id).await?;
        if goal["status"] != "review" {
            return Err(refused("Only a goal in review can be reopened"));
        }
        let agent = agent
            .map(str::to_owned)
            .or_else(|| last_editor(&goal))
            .unwrap_or_else(|| text(&goal, "proposed_by").to_owned());
        let candidate = goal["candidate"].is_object();
        self.change_goal(id, Some("running"), |goal| {
            drive_state(goal, Some("working"));
            goal["delivery"] = Value::Null;
        })
        .await?;
        let key = self.new_key("followup").await?;
        self.add_issue(
            &goal,
            json!({"key":key,"agent_id":agent,"kind":if candidate {"edit"} else {"read"},
                "source_id":goal["candidate"]["source_id"],"title":"Follow-up","brief":follow_up}),
        )
        .await?;
        for check in goal["checks"].as_array().into_iter().flatten() {
            self.change_check(text(check, "id"), |check| {
                check["state"] = json!("pending");
                check["candidate_sha"] = Value::Null;
                check["evidence"] = json!("");
            })
            .await?;
        }
        self.node.drive(id);
        self.current(id).await
    }

    pub(super) async fn new_key(&self, prefix: &str) -> Result<String> {
        let id = self.db.read().await?.new_id("k");
        Ok(format!("{prefix}-{}", &id[2..10]))
    }

    /// Accepts a review note, or has it fixed by one more issue, which is returned.
    pub async fn resolve_note(
        &self,
        id: &str,
        note: &str,
        fix: bool,
        agent: Option<&str>,
    ) -> Result<Value> {
        let goal = self.current(id).await?;
        editable(&goal)?;
        let (holder, words) = goal["issues"]
            .as_array()
            .into_iter()
            .flatten()
            .find_map(|issue| {
                issue["review_notes"]
                    .as_array()?
                    .iter()
                    .find(|item| item["id"] == note && item["state"] == "open")
                    .map(|item| (issue.clone(), text(item, "text").to_owned()))
            })
            .ok_or_else(Error::not_found)?;
        let state = if fix { "fix" } else { "accepted" };
        // Read again inside the write: the view lacks the issue's place and may be out of date.
        let mut tx = self.db.begin().await?;
        editable(&tx.get(Table::Goal, id).await?.0)?;
        let (mut holder, _) = tx.get(Table::Issue, text(&holder, "id")).await?;
        let found = holder["review_notes"]
            .as_array_mut()
            .into_iter()
            .flatten()
            .find(|item| item["id"] == note && item["state"] == "open")
            .ok_or_else(Error::not_found)?;
        found["state"] = json!(state);
        tx.save(&holder).await?;
        tx.commit().await?;
        if !fix {
            return Ok(Value::Null);
        }
        let agent = agent
            .or_else(|| holder["agent_id"].as_str())
            .unwrap_or_default();
        let key = self.new_key("fix").await?;
        let issue = self
            .add_issue(
                &goal,
                json!({"key":key,"agent_id":agent,"kind":"edit",
                    "source_id":goal["candidate"]["source_id"],"title":"Fix review note",
                    "brief":words}),
            )
            .await?;
        if goal["status"] == "review" {
            self.change_goal(id, Some("running"), |goal| {
                drive_state(goal, Some("working"));
            })
            .await?;
        }
        self.resume(id).await?;
        Ok(public(issue))
    }
}
