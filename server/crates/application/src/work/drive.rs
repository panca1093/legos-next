//! The driver of a running goal: it runs the issues one at a time, then the checks.

use std::path::PathBuf;
use std::time::Duration;

use domain::work::blocker::Cause;
use domain::work::goal::{self as rules, MAX_FIX_ROUNDS, MAX_TRANSIENT_RETRIES};
use domain::{Error, Kind, Result};
use serde_json::{Value, json};

use super::actions::last_editor;
use super::deliver::check_name;
use super::escalate::{on_issue_done, on_issue_started};
use super::plan::{agent_for, strings};
use super::ports::{Adapters, Desk, Event, Node, Records, Table};
use super::prompt::{self, Told};
use super::state::{
    change_check, change_issue, drive_state, limit_reached, stand_still, tell_changes, tell_chat,
    tell_parts,
};
use super::{Work, blockers, comments_of, issues_of, open_space, publish, text, view};
use crate::chat::Part;
use crate::chat::run::IssueChat;
use crate::chat::send::Refusal;
use crate::ops::ports::Limits;
use crate::ops::reconcile;
use crate::ports::{Changes, Database, Events, Moment, Transaction};
use domain::ops::{Waiting, Whose};

enum Next {
    Retry,
    Review,
    Blocked(Cause, String),
    Stop,
}

/// A review that has to wait is used by its check later, so that no second one starts.
async fn keep_review(
    tx: &mut (impl Records + Events<Event> + Moment),
    issue: &Value,
) -> Result<()> {
    if let Some(check) = issue["review_check_id"].as_str() {
        change_check(tx, check, |check| {
            check["state"] = json!("pending");
            check["budget_issue_id"] = issue["id"].clone();
        })
        .await?;
    }
    Ok(())
}

impl<A: Adapters> Work<A> {
    /// Stops the driving of a goal until somebody acts.
    pub async fn block(&self, id: &str, cause: Cause, reason: &str) -> Result<()> {
        let goal = self
            .change_goal(id, None, |goal| {
                if goal["status"] == "running" {
                    stand_still(goal, cause, reason);
                }
            })
            .await?;
        if goal["status"] == "running" {
            let mut tx = self.db.begin().await?;
            let words = format!("Needs you: {} ({reason})", text(&goal, "title"));
            tell_chat(&mut tx, &goal, &words).await?;
            tx.commit().await?;
            self.node.notify();
        }
        Ok(())
    }

    /// Adds the time since `last` to the goal's running minutes; review and blocked time never counts.
    async fn tick(&self, id: &str, last: &mut std::time::Instant) -> Result<()> {
        let minutes = last.elapsed().as_secs_f64() / 60.0;
        *last = std::time::Instant::now();
        self.change_goal(id, None, |goal| {
            goal["used"]["minutes"] =
                json!(goal["used"]["minutes"].as_f64().unwrap_or(0.0) + minutes);
        })
        .await?;
        Ok(())
    }

    pub async fn drive(&self, id: &str) -> Result<()> {
        let mut last = std::time::Instant::now();
        let result = self.drive_loop(id, &mut last).await;
        let _ = self.tick(id, &mut last).await;
        result
    }

    async fn drive_loop(&self, id: &str, last: &mut std::time::Instant) -> Result<()> {
        loop {
            self.tick(id, last).await?;
            self.prepare(id).await?;
            let goal = self.current(id).await?;
            if goal["status"] != "running" || goal["paused"] == true {
                return Ok(());
            }
            if let Some(reason) = limit_reached(&goal) {
                return self.block(id, Cause::Limits, &reason).await;
            }
            let issues = goal["issues"].as_array().cloned().unwrap_or_default();
            if issues
                .iter()
                .any(|issue| matches!(text(issue, "status"), "in_progress" | "in_review"))
            {
                return Ok(());
            }
            let done = |key: &str| {
                issues
                    .iter()
                    .any(|issue| text(issue, "key") == key && issue["status"] == "done")
            };
            let runnable = issues
                .iter()
                .filter(|issue| {
                    issue["status"] == "todo"
                        && strings(&issue["blocked_by"]).iter().all(|key| done(key))
                })
                .collect::<Vec<_>>();
            if !runnable.is_empty() {
                if goal["phase"] != "working" {
                    self.change_goal(id, None, |goal| {
                        drive_state(goal, Some("working"));
                    })
                    .await?;
                }
                let mut dispatched = false;
                for issue in runnable {
                    if self.run_issue(&goal, issue).await? {
                        dispatched = true;
                        break;
                    }
                }
                if !dispatched {
                    return Ok(());
                }
                continue;
            }
            let mut escalated = false;
            for issue in issues.iter().filter(|issue| issue["status"] == "blocked") {
                if self.escalate_blocked(&goal, issue, &issues).await? {
                    escalated = true;
                }
            }
            if escalated {
                continue;
            }
            let has_active_escalation = |issue: &Value| {
                issue["escalation"].as_str().is_some_and(|esc_id| {
                    issues.iter().any(|other| {
                        text(other, "id") == esc_id
                            && matches!(text(other, "status"), "todo" | "in_progress" | "in_review")
                    })
                })
            };
            if let Some(issue) = issues
                .iter()
                .find(|issue| issue["status"] == "cancelled" && issue["parent_id"].is_string())
            {
                return self
                    .block(
                        id,
                        Cause::Cancelled,
                        &format!("Sub-issue \"{}\" was cancelled", text(issue, "title")),
                    )
                    .await;
            }
            if let Some(issue) = issues
                .iter()
                .find(|issue| issue["status"] == "blocked" && issue["human_packet_id"].is_string())
                .or_else(|| {
                    issues.iter().find(|issue| {
                        issue["status"] == "blocked"
                            && issue["escalates"].is_string()
                            && !has_active_escalation(issue)
                    })
                })
                .or_else(|| {
                    issues.iter().find(|issue| {
                        (issue["status"] == "blocked" && !has_active_escalation(issue))
                            || (issue["status"] == "cancelled" && issue["escalates"].is_null())
                    })
                })
            {
                let reason = match text(issue, "reason") {
                    "" => format!("Issue {} is {}", text(issue, "key"), text(issue, "status")),
                    reason => reason.to_owned(),
                };
                let cause = match text(issue, "status") {
                    "cancelled" => Cause::Cancelled,
                    _ => blockers::cause_of(issue),
                };
                return self.block(id, cause, &reason).await;
            }
            if issues.iter().any(|issue| issue["status"] == "todo") {
                return self
                    .block(
                        id,
                        Cause::Waits,
                        "Issues wait on dependencies that cannot finish",
                    )
                    .await;
            }
            match self.check_all(&goal).await? {
                Next::Retry => {}
                Next::Stop => return Ok(()),
                Next::Blocked(cause, reason) => return self.block(id, cause, &reason).await,
                Next::Review => {
                    let moved = {
                        let mut tx = self.db.begin().await?;
                        let (before, _) = tx.get(Table::Goal, id).await?;
                        let latest = view(&mut tx, before.clone()).await?;
                        let open_issues = latest["issues"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .any(|i| rules::unfinished(text(i, "status")));
                        let candidate = latest["candidate"]
                            .is_object()
                            .then(|| text(&latest["candidate"], "sha"));
                        let open_checks =
                            latest["checks"].as_array().into_iter().flatten().any(|c| {
                                !rules::passed(
                                    text(c, "state"),
                                    text(c, "candidate_sha"),
                                    candidate,
                                )
                            });
                        if before["status"] != "running" || open_issues || open_checks {
                            false
                        } else {
                            let mut after = before.clone();
                            rules::goal_step(text(&after, "status"), "review")?;
                            after["status"] = json!("review");
                            // Nothing is left to hold back, and what comes after must start.
                            if after["paused"] == true {
                                after["paused"] = json!(false);
                            }
                            drive_state(&mut after, None);
                            tx.save(&after).await?;
                            tell_changes(&mut tx, &before, &after).await?;
                            let words = format!("Ready for review: {}", text(&after, "title"));
                            let card = Part::Card {
                                card: "goal_result",
                                reference: id,
                            };
                            tell_parts(&mut tx, &after, &[Part::Text(&words), card]).await?;
                            tx.commit().await?;
                            self.node.notify();
                            true
                        }
                    };
                    if moved {
                        return Ok(());
                    }
                }
            }
        }
    }

    async fn prepare(&self, id: &str) -> Result<()> {
        let goal = self.current(id).await?;
        if goal["candidate"].is_object() || goal["status"] != "running" {
            return Ok(());
        }
        let Some(source_id) = goal["issues"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|issue| issue["kind"] == "edit")
            .map(|issue| text(issue, "source_id").to_owned())
        else {
            return Ok(());
        };
        let source = self
            .db
            .read()
            .await?
            .get(Table::Source, &source_id)
            .await?
            .0;
        let repo = PathBuf::from(text(&source, "path"));
        let slug: String = text(&goal, "title")
            .to_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect::<String>()
            .split('-')
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("-")
            .chars()
            .take(40)
            .collect();
        let tail = id[id.len() - 6..].to_lowercase();
        let branch = format!(
            "goal/{}-{tail}",
            if slug.is_empty() { "work" } else { &slug }
        );
        let worktree = self.db.read().await?.new_id("wt");
        let (path, base_name, sha) = self
            .node
            .add_tree(&repo, text(&source, "base_branch"), &branch, &worktree)
            .await?;
        let tree = json!({"id":worktree,"source_id":source_id,"kind":"goal","goal_id":id,"branch":branch,"path":path,
        "external":false,"state":"active","base_sha":sha,"changed_files":0});
        let mut tx = self.db.begin().await?;
        Records::add(&mut tx, Table::Worktree, &source_id, &tree).await?;
        let (mut goal, _) = tx.get(Table::Goal, id).await?;
        goal["candidate"] = json!({"source_id":source_id,"worktree_id":worktree,"branch":branch,"base":base_name,"sha":null});
        tx.save(&goal).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(())
    }

    async fn candidate_path(&self, goal: &Value) -> Result<PathBuf> {
        let tree = text(&goal["candidate"], "worktree_id");
        let (tree, _) = self.db.read().await?.get(Table::Worktree, tree).await?;
        Ok(PathBuf::from(text(&tree, "path")))
    }

    async fn commit_candidate(&self, goal: &Value, message: &str) -> Result<String> {
        let path = self.candidate_path(goal).await?;
        let sha = self.node.commit(&path, message).await?;
        self.change_goal(text(goal, "id"), None, |goal| {
            goal["candidate"]["sha"] = json!(sha);
        })
        .await?;
        Ok(sha)
    }

    async fn run_issue(&self, goal: &Value, issue: &Value) -> Result<bool> {
        let id = text(issue, "id").to_owned();
        let kind = text(issue, "kind");
        let (agent, checks, all_issues, packets, comments) = {
            let mut tx = self.db.read().await?;
            let goal_id = text(goal, "id");
            (
                tx.get(Table::Agent, text(issue, "agent_id")).await?.0,
                Records::list(&mut tx, Table::Check, Some(goal_id)).await?,
                issues_of(&mut tx, goal_id).await?,
                tx.packets_to(goal_id, text(issue, "agent_id")).await?,
                comments_of(&mut tx, &id).await?,
            )
        };
        if let Some(limit) = issue["token_budget"].as_i64()
            && rules::budget_spent(issue["used_tokens"].as_i64().unwrap_or(0), limit)
        {
            self.change_issue(&id, "blocked", |item| {
                item["reason"] = json!(format!("Packet token budget reached ({limit} tokens)"));
                item["cause"] = json!(Cause::JobTokens.name());
            })
            .await?;
            return Ok(true);
        }
        let cwd = match (kind, goal["candidate"].is_object()) {
            ("edit", false) => {
                return Err(Error::new(
                    Kind::InvalidTransition,
                    "Edit issue requires an isolated candidate worktree",
                ));
            }
            ("read", _) | (_, false) => match text(issue, "source_id") {
                "" => self.node.scratch(&id).await?,
                source => {
                    let source = self.db.read().await?.get(Table::Source, source).await?.0;
                    PathBuf::from(text(&source, "path"))
                }
            },
            _ => self.candidate_path(goal).await?,
        };
        let run = self.db.read().await?.new_id("run");
        let active = if kind == "review" {
            "in_review"
        } else {
            "in_progress"
        };
        let worktree = goal["candidate"]["worktree_id"].clone();
        let Told {
            prompt,
            wake_reason,
            wake,
            last_comment_seq,
        } = prompt::told(goal, issue, &all_issues, &checks, &packets, &comments);
        let owned = |value: &Value| value.as_str().map(str::to_owned);
        let chat = IssueChat {
            issue_id: id.clone(),
            space_id: text(goal, "space_id").to_owned(),
            goal_id: text(goal, "id").to_owned(),
            session_id: owned(&goal["session_id"]),
            source_id: owned(&issue["source_id"]),
            kind: kind.to_owned(),
            cwd,
            run_id: run.clone(),
            wake_reason,
            wake,
        };
        let mut tries = 0;
        let turn = loop {
            let mut tx = self.db.begin().await?;
            let (current, _) = tx.get(Table::Goal, text(goal, "id")).await?;
            let (latest, _) = tx.get(Table::Issue, &id).await?;
            if current["status"] != "running" || latest["status"] != "todo" {
                return Ok(false);
            }
            if current["paused"] == true {
                keep_review(&mut tx, issue).await?;
                tx.commit().await?;
                return Ok(false);
            }
            let (agent, _) = tx.get(Table::Agent, text(&agent, "id")).await?;
            match self.node.admit_issue(&mut tx, &chat, &agent).await {
                Ok(turn) => {
                    let started_issue = change_issue(&mut tx, &id, active, |issue| {
                        // A lead still needs the incoming chain to deliver its answer.
                        if issue["escalates"].is_null() {
                            issue["chain_id"] = Value::Null;
                        }
                        issue["escalation"] = Value::Null;
                        issue["human_packet_id"] = Value::Null;
                        issue["escalation_requested"] = Value::Null;
                        issue["run_id"] = json!(run);
                        issue["attempt"] = json!(issue["attempt"].as_i64().unwrap_or(0) + 1);
                        issue["reason"] = Value::Null;
                        issue["report"] = Value::Null;
                        issue["review_notes"] = json!([]);
                        issue["last_comment_seq"] = json!(last_comment_seq);
                        if kind != "read" {
                            issue["worktree_id"] = worktree;
                        }
                    })
                    .await?;
                    on_issue_started(&mut tx, &started_issue).await?;
                    tx.stop_waiting(&id).await?;
                    tx.commit().await?;
                    self.node.notify();
                    break turn;
                }
                Err(Refusal::Budget(_)) => {
                    let waiting = Waiting {
                        goal_id: text(goal, "id").to_owned(),
                        issue_id: text(issue, "id").to_owned(),
                        space_id: text(goal, "space_id").to_owned(),
                        agent_id: text(&agent, "id").to_owned(),
                    };
                    tx.queue(&waiting).await?;
                    keep_review(&mut tx, issue).await?;
                    let whose = Whose {
                        space: Some(&chat.space_id),
                        agent: Some(text(&agent, "id")),
                    };
                    reconcile(&mut tx, whose).await?;
                    tx.commit().await?;
                    self.node.notify();
                    return Ok(false);
                }
                // No free turn on the engine is as much a wait as a busy chat.
                Err(Refusal::Busy(error) | Refusal::Other(error))
                    if tries < 240
                        && matches!(error.kind, Kind::InvalidTransition | Kind::RateLimited) =>
                {
                    drop(tx);
                    tries += 1;
                    self.node.pause(Duration::from_millis(500)).await;
                }
                Err(Refusal::Busy(error) | Refusal::Other(error)) => return Err(error),
            }
        };
        let outcome = turn(prompt, String::new()).await;
        let usage = &outcome["usage"];
        let used = rules::tokens(
            usage["totalTokens"].as_i64(),
            usage["inputTokens"].as_i64().unwrap_or(0),
            usage["outputTokens"].as_i64().unwrap_or(0),
            usage["cachedReadTokens"].as_f64().unwrap_or(0.0) as i64,
        );
        let state = text(&outcome, "state").to_owned();
        let used_issue_tokens = {
            let mut tx = self.db.begin().await?;
            let (mut stored, _) = tx.get(Table::Goal, text(goal, "id")).await?;
            stored["used"]["tokens"] = json!(stored["used"]["tokens"].as_i64().unwrap_or(0) + used);
            tx.save(&stored).await?;
            let (mut stored_issue, _) = tx.get(Table::Issue, &id).await?;
            let next_tokens = stored_issue["used_tokens"].as_i64().unwrap_or(0) + used;
            stored_issue["used_tokens"] = json!(next_tokens);
            tx.save(&stored_issue).await?;
            tx.commit().await?;
            next_tokens
        };
        let (latest, latest_all) = {
            let mut tx = self.db.read().await?;
            (
                tx.get(Table::Issue, &id).await?.0,
                issues_of(&mut tx, text(goal, "id")).await?,
            )
        };
        if latest["status"] == "cancelled" || state == "cancelled" {
            let _ = self.change_issue(&id, "cancelled", |_| {}).await;
            return Ok(true);
        }
        // If a fast human/lead answer arrived while this issue was still running, restart it with that answer.
        if let Some(pending) = latest["pending_answer"].as_str() {
            let ans = pending.to_owned();
            self.change_issue(&id, "todo", |issue| {
                let brief = format!("{}\n\nAnswer: {ans}", text(issue, "brief"));
                issue["brief"] = json!(brief);
                issue["wake_reason"] = json!("answered");
                issue["reason"] = Value::Null;
                issue["report"] = Value::Null;
                issue["pending_answer"] = Value::Null;
                issue["escalation"] = Value::Null;
                issue["human_packet_id"] = Value::Null;
                issue["escalation_requested"] = Value::Null;
            })
            .await?;
            return Ok(true);
        }
        let report = &latest["report"];
        let waiting_subs = {
            let needs = strings(&latest["blocked_by"]);
            latest_all.iter().any(|other| {
                other["parent_id"] == latest["id"]
                    && needs.iter().any(|k| k == text(other, "key"))
                    && other["status"] != "done"
            })
        };
        if state == "completed" && waiting_subs && report["status"] != "blocked" {
            self.change_issue(&id, "todo", |issue| {
                issue["wake_reason"] = json!("unblocked");
                issue["reason"] = Value::Null;
                issue["report"] = Value::Null;
            })
            .await?;
            return Ok(true);
        }
        let budget_exceeded = latest["token_budget"]
            .as_i64()
            .filter(|&limit| rules::budget_exceeded(used_issue_tokens, limit));
        if budget_exceeded.is_none() && state == "failed" {
            let error = text(&outcome, "error");
            let retries = latest["transient_retries"].as_i64().unwrap_or(0);
            if rules::retries(text(&latest, "kind"), retries, error) {
                let attempt = retries + 1;
                let payload = json!({
                    "issue_id": id,
                    "goal_id": text(goal, "id"),
                    "attempt": attempt,
                    "max_attempts": MAX_TRANSIENT_RETRIES,
                    "reason": error,
                });
                {
                    let mut tx = self.db.begin().await?;
                    change_issue(&mut tx, &id, "todo", |issue| {
                        issue["transient_retries"] = json!(attempt);
                        issue["reason"] = Value::Null;
                        issue["report"] = Value::Null;
                    })
                    .await?;
                    let topics = [
                        format!("goal:{}", text(goal, "id")),
                        format!("space:{}", text(goal, "space_id")),
                    ];
                    publish(&mut tx, topics, "issue.retried", &payload).await?;
                    let words = format!(
                        "Retrying {} ({attempt}/{MAX_TRANSIENT_RETRIES}): {error}",
                        text(issue, "key")
                    );
                    tell_chat(&mut tx, goal, &words).await?;
                    tx.commit().await?;
                    self.node.notify();
                }
                let delay = self.node.retry_delay();
                if !delay.is_zero() {
                    self.node.pause(delay).await;
                }
                return Ok(true);
            }
        }
        let end = rules::end_of_issue(&rules::Turn {
            over_budget: budget_exceeded.map(|limit| (used_issue_tokens, limit)),
            state: &state,
            error: text(&outcome, "error"),
            report: text(report, "status"),
            reason: text(report, "reason"),
            escalation: latest["escalation_requested"].as_str(),
        });
        let silent_is_done = matches!(end, rules::End::Silent)
            && self
                .db
                .read()
                .await?
                .lacks_mcp(text(&agent, "engine_id"))
                .await?;
        let stop = match end {
            rules::End::Done => None,
            rules::End::Blocked(cause, reason) => Some((cause, reason)),
            rules::End::Silent if silent_is_done => None,
            rules::End::Silent => Some((Cause::Failed, "no issue_report".to_owned())),
        };
        // A lead whose turn broke has not answered: the user needs the question, not the error.
        let stop = stop.map(|stop| match latest["question"].as_str() {
            Some(question) if report["status"] != "blocked" => {
                (Cause::Question, question.to_owned())
            }
            _ => stop,
        });
        let to = if stop.is_some() { "blocked" } else { "done" };
        let (cause, reason) = stop.unzip();
        let ended = {
            let mut tx = self.db.begin().await?;
            let ended = change_issue(&mut tx, &id, to, |issue| {
                issue["reason"] = json!(reason);
                issue["cause"] = json!(cause.map(Cause::name));
            })
            .await?;
            if to == "done" {
                on_issue_done(&mut tx, &ended).await?;
            }
            tx.commit().await?;
            self.node.notify();
            ended
        };
        if to == "done" && kind == "edit" {
            self.commit_candidate(goal, text(&ended, "title")).await?;
        }
        Ok(true)
    }

    async fn check_all(&self, goal: &Value) -> Result<Next> {
        let id = text(goal, "id");
        let has_candidate = goal["candidate"].is_object();
        let sha = if has_candidate {
            self.commit_candidate(goal, text(goal, "title")).await?
        } else {
            String::new()
        };
        let goal = self
            .change_goal(id, None, |goal| {
                drive_state(goal, Some("checking"));
            })
            .await?;
        let cwd = if has_candidate {
            Some(self.candidate_path(&goal).await?)
        } else {
            None
        };
        let checks = self.current(id).await?["checks"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for check in &checks {
            if !(check["state"] == "passed" && text(check, "candidate_sha") == sha) {
                self.change_check(text(check, "id"), |check| {
                    check["state"] = json!("pending");
                    check["candidate_sha"] = json!(sha);
                    check["evidence"] = json!("");
                })
                .await?;
            }
        }
        let passed =
            |check: &Value| check["state"] == "passed" && text(check, "candidate_sha") == sha;
        for check in checks
            .iter()
            .filter(|check| check["kind"] != "review" && !passed(check))
        {
            let check_id = text(check, "id");
            self.change_check(check_id, |check| check["state"] = json!("running"))
                .await?;
            let spec = &check["spec"];
            let (ok, evidence) = match (&cwd, text(check, "kind")) {
                (None, kind) => (
                    false,
                    format!("a goal without a candidate cannot run {kind} checks"),
                ),
                (Some(_), "http") => {
                    let url = text(spec, "url");
                    let method = text(spec, "method");
                    let method = if method.is_empty() { "GET" } else { method };
                    let expect = spec["expect_status"].as_i64().unwrap_or(200).to_string();
                    let code = self.node.fetch(method, url).await;
                    (
                        code == expect,
                        format!("{method} {url} -> {code}, expected {expect}"),
                    )
                }
                (Some(cwd), _) => {
                    let seconds = spec["timeout_s"].as_u64().unwrap_or(120).clamp(1, 3600);
                    self.node.shell(text(spec, "run"), cwd, seconds).await
                }
            };
            if self.current(id).await?["status"] != "running" {
                return Ok(Next::Stop);
            }
            self.change_check(check_id, |check| {
                check["state"] = json!(if ok { "passed" } else { "failed" });
                check["evidence"] = json!(evidence);
            })
            .await?;
            if !ok {
                return self.autofix(&goal, check_name(check), &evidence).await;
            }
        }
        for check in checks
            .iter()
            .filter(|check| check["kind"] == "review" && !passed(check))
        {
            let check_id = text(check, "id");
            let reviewer = match text(&check["spec"], "agent") {
                "" => match self.reviewer_of(id).await? {
                    Some(reviewer) => reviewer,
                    None => {
                        let reason = "Nobody in this space can review. Add an agent that can, then continue.";
                        return Ok(Next::Blocked(Cause::NoReviewer, reason.into()));
                    }
                },
                name => {
                    let mut tx = self.db.read().await?;
                    let space = open_space(&mut tx, text(&goal, "space_id")).await?;
                    agent_for(&mut tx, &space, name, true).await?
                }
            };
            self.change_check(check_id, |check| check["state"] = json!("running"))
                .await?;
            let previous = if let Some(issue_id) = check["budget_issue_id"].as_str() {
                let (issue, _) = self.db.read().await?.get(Table::Issue, issue_id).await?;
                (issue["candidate_sha"] == sha && issue["status"] == "done").then_some(issue)
            } else {
                None
            };
            let ended = if let Some(issue) = previous {
                self.change_check(check_id, |check| check["budget_issue_id"] = Value::Null)
                    .await?;
                issue
            } else {
                let mut issue = self.add_issue(
                &goal,
                json!({"key":self.new_key("review").await?,"agent_id":reviewer,"kind":"review",
                    "review_check_id":check_id,"candidate_sha":sha,
                    "source_id":goal["candidate"]["source_id"],"title":format!("Review: {}", text(&goal, "title")),
                    "brief":"Review the candidate against the goal and its checks."}),
            ).await?;
                loop {
                    if !self.run_issue(&goal, &issue).await? {
                        return Ok(Next::Stop);
                    }
                    let latest_goal = self.current(id).await?;
                    if latest_goal["status"] != "running" {
                        return Ok(Next::Stop);
                    }
                    if let Some(reason) = limit_reached(&latest_goal) {
                        return Ok(Next::Blocked(Cause::Limits, reason));
                    }
                    let issue_id = text(&issue, "id");
                    let (latest, _) = self.db.read().await?.get(Table::Issue, issue_id).await?;
                    if latest["status"] == "todo" {
                        issue = latest;
                        continue;
                    }
                    break latest;
                }
            };
            if self.current(id).await?["status"] != "running" {
                return Ok(Next::Stop);
            }
            if ended["status"] != "done" {
                let reason = match text(&ended, "reason") {
                    "" => "The review did not finish".to_owned(),
                    reason => reason.to_owned(),
                };
                // It is run again with an answer, and then its verdict counts: no second review.
                let stuck = ended["report"]["status"] == "blocked";
                self.change_check(check_id, |check| {
                    check["state"] = json!(if stuck { "pending" } else { "failed" });
                    check["evidence"] = json!(reason);
                    check["budget_issue_id"] = ended["id"].clone();
                })
                .await?;
                // The loop asks a lead first, as for every job that is stuck.
                return Ok(if stuck {
                    Next::Retry
                } else {
                    Next::Blocked(blockers::cause_of(&ended), reason)
                });
            }
            let notes: Vec<String> = ended["review_notes"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|note| {
                    format!(
                        "{}:{} {}",
                        text(note, "file"),
                        note["line"],
                        text(note, "text")
                    )
                })
                .collect();
            let approved = rules::approves(text(&ended["report"], "verdict"));
            let evidence = if approved {
                text(&ended["report"], "summary").to_owned()
            } else {
                format!(
                    "{}\n{}",
                    text(&ended["report"], "summary"),
                    notes.join("\n")
                )
            };
            self.change_check(check_id, |check| {
                check["state"] = json!(if approved { "passed" } else { "failed" });
                check["evidence"] = json!(evidence);
            })
            .await?;
            if !approved {
                return self.autofix(&goal, "review", &evidence).await;
            }
        }
        Ok(Next::Review)
    }

    async fn reviewer_of(&self, goal: &str) -> Result<Option<String>> {
        let goal = self.current(goal).await?;
        blockers::reviewer_of(&mut self.db.read().await?, &goal).await
    }

    async fn autofix(&self, goal: &Value, name: &str, evidence: &str) -> Result<Next> {
        let rounds = goal["fix_rounds"].as_i64().unwrap_or(0);
        if rounds >= MAX_FIX_ROUNDS {
            return Ok(Next::Blocked(
                Cause::Checks,
                "auto-fix rounds used up".into(),
            ));
        }
        let Some(agent) = last_editor(&self.current(text(goal, "id")).await?) else {
            return Ok(Next::Blocked(
                Cause::NoFixer,
                "no editing agent to fix the failed check".into(),
            ));
        };
        self.change_goal(text(goal, "id"), None, |goal| {
            goal["fix_rounds"] = json!(rounds + 1);
            drive_state(goal, Some("working"));
        })
        .await?;
        self.add_issue(
            goal,
            json!({"key":self.new_key("fix").await?,"agent_id":agent,"kind":"edit",
            "source_id":goal["candidate"]["source_id"],"title":format!("Fix: {name}"),
            "brief":format!("Check failed: {name}\n\n{evidence}")}),
        )
        .await?;
        Ok(Next::Retry)
    }
}
