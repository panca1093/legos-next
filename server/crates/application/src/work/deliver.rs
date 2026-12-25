//! Accepting a goal: a goal without changes is done, one with changes is pushed and offered.

use std::path::PathBuf;
use std::time::Duration;

use domain::work::goal as rules;
use domain::{Error, Kind, Result};
use serde_json::{Value, json};

use super::ports::{Adapters, Node, Records, Table};
use super::state::{drive_state, tell_changes, tell_chat};
use super::{Work, packets, text, view};
use crate::ports::{Changes, Database, Moment, Transaction};

/// The request of a client that may be sent again.
pub struct Once<'a> {
    pub device: &'a str,
    pub key: &'a str,
}

impl<A: Adapters> Work<A> {
    /// The answer that this key was given before, if it still counts.
    pub async fn replay(&self, once: &Once<'_>, path: &str) -> Result<Option<String>> {
        let mut tx = self.db.read().await?;
        match tx.replay(once.device, once.key).await? {
            Some((target, _)) if target != path => Err(Error::new(
                Kind::IdempotencyConflict,
                "This key was used for a different request",
            )),
            found => Ok(found.map(|(_, answer)| answer)),
        }
    }

    pub async fn remember(&self, once: &Once<'_>, path: &str, answer: &Value) -> Result<()> {
        let mut tx = self.db.begin().await?;
        tx.remember(once.device, once.key, path, &answer.to_string())
            .await?;
        tx.commit().await
    }

    /// In one transaction: check that the goal can be accepted and mark its delivery as pending,
    /// or close a goal that changed nothing. Returns the goal when it has to be delivered.
    pub async fn claim(&self, id: &str, publishing: bool) -> Result<Option<Value>> {
        let mut tx = self.db.begin().await?;
        let (before, _) = tx.get(Table::Goal, id).await?;
        let goal = view(&mut tx, before.clone()).await?;
        let listed = |key: &str| goal[key].as_array().into_iter().flatten();
        let issues: Vec<&str> = listed("issues")
            .map(|issue| text(issue, "status"))
            .collect();
        let checks: Vec<(&str, &str)> = listed("checks")
            .map(|check| (text(check, "state"), text(check, "candidate_sha")))
            .collect();
        let sha = text(&goal["candidate"], "sha");
        let candidate = goal["candidate"].is_object();
        rules::claim(
            &rules::Review {
                status: text(&goal, "status"),
                issues: &issues,
                delivery: goal["delivery"]
                    .is_object()
                    .then(|| text(&goal["delivery"], "state")),
                candidate: candidate.then_some(sha),
                checks: &checks,
            },
            publishing,
        )?;
        let mut after = before.clone();
        if candidate {
            let source_id = text(&goal["candidate"], "source_id");
            let (source, _) = tx.get(Table::Source, source_id).await?;
            after["delivery"] = json!({"state":"pending","branch":goal["candidate"]["branch"],
                "candidate_sha":sha,"remote_url":source["remote_url"]});
        } else {
            after["status"] = json!("done");
            after["outcome"] = json!("accepted");
            after["closed_at"] = json!(tx.now());
            drive_state(&mut after, None, None);
            let words = format!("Accepted: {}", text(&after, "title"));
            tell_chat(&mut tx, &after, &words).await?;
            packets::settle(&mut tx, id).await?;
        }
        tx.save(&after).await?;
        tell_changes(&mut tx, &before, &after).await?;
        tx.commit().await?;
        self.node.notify();
        if !candidate {
            self.node.settle(id, true).await;
        }
        Ok(candidate.then_some(after))
    }

    /// Delivers a claimed goal. Any error after the claim is stored, so it never stays pending.
    pub async fn deliver(&self, goal: &Value) {
        if let Err(error) = self.try_deliver(goal).await {
            self.fail_delivery(text(goal, "id"), &error.to_string())
                .await;
        }
    }

    pub async fn fail_delivery(&self, id: &str, error: &str) {
        for _ in 0..3 {
            let marked = self
                .change_goal(id, None, |goal| {
                    if goal["delivery"]["state"] == "pending" {
                        goal["delivery"]["state"] = json!("failed");
                        goal["delivery"]["error"] = json!(error);
                    }
                })
                .await;
            if marked.is_ok() {
                return;
            }
            self.node.pause(Duration::from_millis(200)).await;
        }
    }

    async fn tell_and_commit(&self, goal: &Value, words: &str) -> Result<()> {
        let mut tx = self.db.begin().await?;
        tell_chat(&mut tx, goal, words).await?;
        tx.commit().await
    }

    async fn try_deliver(&self, goal: &Value) -> Result<()> {
        let id = text(goal, "id");
        let candidate = &goal["candidate"];
        let (source, tree, full) = {
            let mut tx = self.db.read().await?;
            // The claimed goal is the stored record: its checks are apart.
            let full = view(&mut tx, goal.clone()).await?;
            let source = tx.get(Table::Source, text(candidate, "source_id")).await?.0;
            let tree = text(candidate, "worktree_id");
            (source, tx.get(Table::Worktree, tree).await?.0, full)
        };
        let repo = PathBuf::from(text(&source, "path"));
        let branch = text(candidate, "branch");
        let sha = text(candidate, "sha");
        let remote = source["remote_url"].as_str();
        let mut delivery = json!({"state":"branch_ready","branch":branch,"candidate_sha":sha,
            "remote_url":remote});
        let mut message = format!("Branch ready, no remote: {branch}");
        if let Some(remote) = remote {
            let result = if !self.node.origin_is(&repo, remote).await {
                Err("remote_changed".to_owned())
            } else {
                match self.node.push(&repo, remote, sha, branch).await {
                    Ok(()) => {
                        let base = text(candidate, "base");
                        let (title, body) = (text(goal, "title"), pull_request_text(&full));
                        self.node
                            .pull_request(&repo, remote, branch, base, title, &body)
                            .await
                    }
                    Err(error) => Err(error),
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
                    let goal = self
                        .change_goal(id, None, |goal| goal["delivery"] = delivery)
                        .await?;
                    let words = format!("Needs you: delivery failed ({error})");
                    self.tell_and_commit(&goal, &words).await?;
                    self.node.notify();
                    return Ok(());
                }
            }
        }
        let opened = delivery["state"] == "pr_open";
        let closed_at = self.db.read().await?.now();
        let goal = self
            .change_goal(id, Some("done"), |goal| {
                goal["outcome"] = json!(if opened { "pr_opened" } else { "branch_ready" });
                goal["closed_at"] = json!(closed_at);
                goal["delivery"] = delivery;
                drive_state(goal, None, None);
            })
            .await?;
        self.tell_and_commit(&goal, &message).await?;
        if opened {
            self.node.clean_up(text(&tree, "id")).await;
        }
        self.node.notify();
        Ok(())
    }
}

/// What a check is called: its command, or else its address.
pub fn check_name(check: &Value) -> &str {
    match text(&check["spec"], "run") {
        "" => text(&check["spec"], "url"),
        run => run,
    }
}

fn pull_request_text(goal: &Value) -> String {
    let checks: Vec<String> = goal["checks"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|check| {
            let name = check_name(check);
            format!("- {} {name}: {}", text(check, "kind"), text(check, "state"))
        })
        .collect();
    format!(
        "{}\n\nChecks at {}:\n{}",
        text(goal, "title"),
        text(&goal["candidate"], "sha"),
        checks.join("\n")
    )
}
