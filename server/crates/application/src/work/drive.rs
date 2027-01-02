//! The driver of a running goal: it runs the issues one at a time, then the checks.

use std::path::PathBuf;
use std::time::Duration;

use domain::work::blocker::Cause;
use domain::work::goal::{self as rules, MAX_FIX_ROUNDS};
use domain::{Error, Kind, Result};
use serde_json::{Value, json};

use super::actions::last_editor;
use super::deliver::check_name;
use super::escalate::on_issue_started;
use super::goals::shown;
use super::plan::{agent_for, strings};
use super::ports::{Adapters, Desk, Event, Node, Records, Table};
use super::prompt::{self, Told};
use super::state::{
    change_check, change_goal, change_issue, drive_state, limit_reached, stand_still, tell_changes,
    tell_parts,
};
use super::{Work, blockers, comments_of, create, issues_of, open_space, tell_issue, text, view};
use crate::chat::Part;
use crate::chat::ports::ChatStore;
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

/// Says on each message that the turn now starting is told, when it was first told.
async fn mark_read(
    tx: &mut (impl Records + Events<Event> + Moment),
    issue: &Value,
    comments: Vec<Value>,
) -> Result<()> {
    let read = issue["last_comment_seq"].as_i64().unwrap_or(0);
    for mut comment in comments {
        if comment["seq"].as_i64() > Some(read) && !comment["read_at"].is_string() {
            comment["read_at"] = json!(tx.now());
            tx.save(&comment).await?;
            tell_issue(tx, issue, "issue.comment_added", &shown(comment, read)).await?;
        }
    }
    Ok(())
}

/// Compact transcript of the stopped (or recent) jobs for a lead inspecting a blocked task.
async fn job_transcripts(
    tx: &mut (impl Records + crate::chat::ports::Records),
    issues: &[Value],
) -> Result<String> {
    let mut picked: Vec<&Value> = issues
        .iter()
        .filter(|job| matches!(text(job, "status"), "blocked" | "cancelled" | "in_progress"))
        .collect();
    if picked.is_empty() {
        picked = issues.iter().collect();
    }
    let mut out = String::new();
    for job in picked {
        let id = text(job, "id");
        let raw = tx.messages(id, 0, 20, true).await?;
        let mut lines = vec![];
        for row in raw {
            let Ok(msg) = serde_json::from_str::<Value>(&row) else {
                continue;
            };
            let author = text(&msg["author"], "kind");
            let mut body = String::new();
            for part in msg["parts"].as_array().into_iter().flatten() {
                if let Some(said) = part["text"].as_str().filter(|s| !s.trim().is_empty()) {
                    if !body.is_empty() {
                        body.push(' ');
                    }
                    body.push_str(said.trim());
                } else if part["type"] == "tool" {
                    let title = text(part, "title");
                    let status = text(part, "status");
                    if !title.is_empty() {
                        if !body.is_empty() {
                            body.push(' ');
                        }
                        body.push_str(&format!("[tool {title}: {status}]"));
                    }
                }
            }
            if body.is_empty()
                && let Some(err) = msg["error"].as_str()
            {
                body.push_str(err);
            }
            if !body.is_empty() {
                let clipped: String = body.chars().take(600).collect();
                lines.push(format!("  - {author}: {clipped}"));
            }
        }
        if !lines.is_empty() {
            out.push_str(&format!(
                "- {} ({}, status={}):\n{}\n",
                text(job, "title"),
                text(job, "key"),
                text(job, "status"),
                lines.join("\n")
            ));
        }
    }
    Ok(out)
}

/// The stop and its lead conversation share a transaction.
async fn needs_you(
    tx: &mut (impl Records + Events<Event> + Moment + ChatStore),
    id: &str,
    cause: Cause,
    reason: &str,
) -> Result<()> {
    if tx.get(Table::Goal, id).await?.0["status"] != "running" {
        return Ok(());
    }
    let goal = change_goal(tx, id, None, |goal| stand_still(goal, cause, reason)).await?;
    super::look::request(tx, goal).await
}

impl<A: Adapters> Work<A> {
    /// Stops the driving of a goal until somebody acts.
    pub async fn block(&self, id: &str, cause: Cause, reason: &str) -> Result<()> {
        let mut tx = self.db.begin().await?;
        needs_you(&mut tx, id, cause, reason).await?;
        tx.commit().await?;
        self.node.notify();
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
                            let card = Part::Card {
                                card: "goal_result",
                                reference: id,
                            };
                            if let Some((chat, message_id)) =
                                tell_parts(&mut tx, &after, &[card]).await?
                            {
                                super::reports::ready(&mut tx, &chat, &after, &message_id).await?;
                            }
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

    pub(super) async fn run_issue(&self, goal: &Value, issue: &Value) -> Result<bool> {
        let id = text(issue, "id").to_owned();
        let kind = text(issue, "kind");
        let look = issue["look"] == true;
        let (agent, checks, all_issues, packets, transcripts) = {
            let mut tx = self.db.read().await?;
            let goal_id = text(goal, "id");
            let all_issues = issues_of(&mut tx, goal_id).await?;
            let transcripts = if look {
                job_transcripts(&mut tx, &all_issues).await?
            } else {
                String::new()
            };
            (
                tx.get(Table::Agent, text(issue, "agent_id")).await?.0,
                Records::list(&mut tx, Table::Check, Some(goal_id)).await?,
                all_issues,
                tx.packets_to(goal_id, text(issue, "agent_id")).await?,
                transcripts,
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
            (_, true) if look => self.candidate_path(goal).await?,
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
        let owned = |value: &Value| value.as_str().map(str::to_owned);
        let mut tries = 0;
        let (turn, prompt) = loop {
            let mut tx = self.db.begin().await?;
            let (current, _) = tx.get(Table::Goal, text(goal, "id")).await?;
            let (latest, _) = tx.get(Table::Issue, &id).await?;
            if current["status"] != "running" || latest["status"] != "todo" {
                return Ok(false);
            }
            if look && !super::look::current(&current, &latest) {
                return Ok(false);
            }
            if current["paused"] == true {
                keep_review(&mut tx, issue).await?;
                tx.commit().await?;
                return Ok(false);
            }
            let (agent, _) = tx.get(Table::Agent, text(&agent, "id")).await?;
            if look {
                super::look::check_lead(&mut tx, &current, &agent).await?;
            }
            // Read in the write that starts the turn, so that no message slips between.
            let comments = comments_of(&mut tx, &id).await?;
            let Told {
                prompt,
                wake_reason,
                wake,
                last_comment_seq,
            } = prompt::told(
                goal,
                &latest,
                &all_issues,
                &checks,
                &packets,
                &comments,
                &transcripts,
            );
            let chat = IssueChat {
                issue_id: id.clone(),
                space_id: text(goal, "space_id").to_owned(),
                goal_id: text(goal, "id").to_owned(),
                session_id: owned(&goal["session_id"]),
                source_id: owned(&issue["source_id"]),
                kind: kind.to_owned(),
                cwd: cwd.clone(),
                run_id: run.clone(),
                wake_reason,
                wake,
            };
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
                        issue["told_seq"] = json!(last_comment_seq);
                        if kind != "read" {
                            issue["worktree_id"] = worktree.clone();
                        }
                    })
                    .await?;
                    if look {
                        super::look::dequeue(&mut tx, &id).await?;
                    }
                    on_issue_started(&mut tx, &started_issue).await?;
                    tx.stop_waiting(&id).await?;
                    mark_read(&mut tx, &latest, comments).await?;
                    tx.commit().await?;
                    self.node.notify();
                    break (turn, prompt);
                }
                Err(Refusal::Budget(_)) if look => {
                    return Err(Error::new(
                        Kind::InvalidTransition,
                        "The lead’s monthly budget is spent.",
                    ));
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
        let error = turn(prompt, String::new()).await.unwrap_or_default();
        let latest = self.turn_saved(&id, &error).await?;
        if latest["transient_retries"].as_i64() > issue["transient_retries"].as_i64() {
            let delay = self.node.retry_delay();
            if !delay.is_zero() {
                self.node.pause(delay).await;
            }
        }
        self.keep_work(goal, &latest).await?;
        Ok(true)
    }

    /// The job as the end of its turn left it.
    async fn turn_saved(&self, issue: &str, error: &str) -> Result<Value> {
        let (job, _) = self.db.read().await?.get(Table::Issue, issue).await?;
        // Neither the end of the turn nor its failure was saved.
        if matches!(text(&job, "status"), "in_progress" | "in_review") {
            return Err(Error::new(Kind::Internal, error));
        }
        Ok(job)
    }

    /// Commits what a finished edit changed.
    async fn keep_work(&self, goal: &Value, job: &Value) -> Result<()> {
        if job["status"] == "done" && job["kind"] == "edit" {
            self.commit_candidate(goal, text(job, "title")).await?;
        }
        Ok(())
    }

    /// Whether the turn of this job works for nobody any more.
    pub async fn unwanted(&self, issue: &str) -> bool {
        let Ok(mut tx) = self.db.read().await else {
            return false;
        };
        let Ok((job, _)) = tx.get(Table::Issue, issue).await else {
            return false;
        };
        let goal = tx.get(Table::Goal, text(&job, "goal_id")).await;
        job["status"] == "cancelled" || goal.is_ok_and(|(goal, _)| goal["status"] == "discarded")
    }

    /// What a driver does after a turn that an earlier server began, once it is over.
    pub async fn taken_up(&self, issue: &str, minutes: f64) -> Result<()> {
        let (job, _) = self.db.read().await?.get(Table::Issue, issue).await?;
        let goal = self
            .change_goal(text(&job, "goal_id"), None, |goal| {
                goal["used"]["minutes"] =
                    json!(goal["used"]["minutes"].as_f64().unwrap_or(0.0) + minutes);
            })
            .await?;
        let job = self
            .turn_saved(issue, "The turn could not be saved")
            .await?;
        self.keep_work(&goal, &job).await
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
            if self.node.is_stopping() {
                return Ok(Next::Stop);
            }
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
            // A check that the stop cut off has no result.
            if self.current(id).await?["status"] != "running" || self.node.is_stopping() {
                return Ok(Next::Stop);
            }
            if !ok {
                return self
                    .autofix(&goal, check_id, check_name(check), &evidence)
                    .await;
            }
            self.change_check(check_id, |check| {
                check["state"] = json!("passed");
                check["evidence"] = json!(evidence);
            })
            .await?;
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
                issue
            } else {
                let spec = json!({"key":self.new_key("review").await?,"agent_id":reviewer,"kind":"review",
                    "review_check_id":check_id,"candidate_sha":sha,
                    "source_id":goal["candidate"]["source_id"],"title":format!("Review: {}", text(&goal, "title")),
                    "brief":"Review the candidate against the goal and its checks."});
                let mut issue = self.add_review(&goal, check_id, spec).await?;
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
                // The check was told as the job ended.
                let reason = match text(&ended, "reason") {
                    "" => "The review did not finish".to_owned(),
                    reason => reason.to_owned(),
                };
                // The loop asks a lead first, as for every job that is stuck.
                return Ok(if ended["report"]["status"] == "blocked" {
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
            if !approved {
                return self.autofix(&goal, check_id, "review", &evidence).await;
            }
            self.change_check(check_id, |check| {
                check["state"] = json!("passed");
                check["evidence"] = json!(evidence);
                check["budget_issue_id"] = Value::Null;
            })
            .await?;
        }
        Ok(Next::Review)
    }

    async fn reviewer_of(&self, goal: &str) -> Result<Option<String>> {
        let goal = self.current(goal).await?;
        blockers::reviewer_of(&mut self.db.read().await?, &goal).await
    }

    /// The review job and its place in the check, so that a restart finds the one by the other.
    async fn add_review(&self, goal: &Value, check: &str, spec: Value) -> Result<Value> {
        let mut tx = self.db.begin().await?;
        let issue = create::issue(&mut tx, goal, spec).await?;
        change_check(&mut tx, check, |check| {
            check["budget_issue_id"] = issue["id"].clone();
        })
        .await?;
        tx.commit().await?;
        self.node.notify();
        Ok(issue)
    }

    /// The failed check with its fix round and fix job, or with the goal standing still: all or
    /// nothing, so a round is used up only with its job, and the verdict of a review is forgotten
    /// only once something follows from it.
    async fn autofix(&self, goal: &Value, check: &str, name: &str, evidence: &str) -> Result<Next> {
        let id = text(goal, "id");
        let rounds = goal["fix_rounds"].as_i64().unwrap_or(0);
        let fixer = if rounds >= MAX_FIX_ROUNDS {
            Err((Cause::Checks, "auto-fix rounds used up"))
        } else {
            last_editor(&self.current(id).await?)
                .ok_or((Cause::NoFixer, "no editing agent to fix the failed check"))
        };
        let key = self.new_key("fix").await?;
        let mut tx = self.db.begin().await?;
        change_check(&mut tx, check, |check| {
            check["state"] = json!("failed");
            check["evidence"] = json!(evidence);
            check["budget_issue_id"] = Value::Null;
        })
        .await?;
        let next = match fixer {
            Ok(agent) => {
                change_goal(&mut tx, id, None, |goal| {
                    goal["fix_rounds"] = json!(rounds + 1);
                    drive_state(goal, Some("working"));
                })
                .await?;
                let spec = json!({"key":key,"agent_id":agent,"kind":"edit",
                    "source_id":goal["candidate"]["source_id"],"title":format!("Fix: {name}"),
                    "brief":format!("Check failed: {name}\n\n{evidence}")});
                create::issue(&mut tx, goal, spec).await?;
                Next::Retry
            }
            Err((cause, reason)) => {
                needs_you(&mut tx, id, cause, reason).await?;
                Next::Stop
            }
        };
        tx.commit().await?;
        self.node.notify();
        Ok(next)
    }
}
