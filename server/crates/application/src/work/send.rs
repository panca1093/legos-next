//! Sending a packet, by the user or by an agent, and completing the ones for the user.

use domain::chat::{Attachment, ChatInfo, ChatKind};
use domain::memory::{Draft, Evidence};
use domain::work::{packet as rules, plan::can_review};
use domain::{Error, Kind, Result};
use serde_json::{Value, json};

use super::actions::last_editor;
use super::escalate::{self, Answer, NewPacket, Outcome, Question, allowed, can_receive};
use super::plan::attach;
use super::ports::{Adapters, Node, Records, Table};
use super::prompt::with_files;
use super::state::{drive_state, editable, limit_reached, tell_changes};
use super::{Work, create, issues_of, open_space, packets, text};
use crate::memory::{self, current_goal};
use crate::ports::{Changes, Database, Transaction};
use crate::required;

fn refused(kind: Kind, detail: impl Into<String>) -> Error {
    Error::new(kind, detail)
}

fn invalid(detail: impl Into<String>) -> Error {
    Error::new(Kind::Validation, detail)
}

fn token_budget(args: &Value) -> Result<Option<i64>> {
    match args.get("token_budget") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => Ok(Some(rules::token_budget(value.as_i64())?)),
    }
}

fn note_ids(input: &Value) -> Result<Vec<String>> {
    Ok(input["note_ids"]
        .as_array()
        .ok_or_else(|| invalid("input.note_ids must be a non-empty array"))?
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect())
}

/// The first of the two that holds text.
fn or<'a>(value: &'a str, other: &'a str) -> &'a str {
    if value.is_empty() { other } else { value }
}

fn issue_kind(input: &Value) -> Result<&'static str> {
    match text(input, "kind") {
        "edit" => Ok("edit"),
        "read" | "" => Ok("read"),
        _ => Err(invalid("kind must be edit or read")),
    }
}

async fn recipient(tx: &mut impl Records, space: &Value, name_or_id: &str) -> Result<Value> {
    let target = name_or_id.trim();
    if target.is_empty() {
        return Err(invalid("Recipient agent is required"));
    }
    let agent = tx
        .list(Table::Agent, None)
        .await?
        .into_iter()
        .find(|a| text(a, "id") == target || text(a, "name").eq_ignore_ascii_case(target))
        .ok_or_else(|| {
            refused(
                Kind::OutsideSpace,
                format!("Agent {target:?} is not in this space"),
            )
        })?;
    if !allowed(space, &agent) {
        return Err(refused(
            Kind::OutsideSpace,
            format!("Agent {target:?} is not allowed in this space"),
        ));
    }
    Ok(agent)
}

fn accepts(recipient: &Value) -> Result<()> {
    if can_receive(recipient) {
        return Ok(());
    }
    Err(refused(
        Kind::Forbidden,
        "The recipient agent does not accept packets",
    ))
}

fn reviews(recipient: &Value) -> Result<()> {
    if can_review(text(recipient, "engine_id")) {
        return Ok(());
    }
    Err(refused(
        Kind::EngineUnsupported,
        "Recipient runs on an engine without MCP over HTTP and cannot review",
    ))
}

/// The repository that an edit issue of this goal changes.
async fn edit_source(
    tx: &mut impl Records,
    goal: &Value,
    space_id: &str,
    preferred: Option<&str>,
) -> Result<String> {
    let preferred = preferred.filter(|s| !s.is_empty());
    let candidate = text(&goal["candidate"], "source_id");
    if !candidate.is_empty() {
        if preferred.is_some_and(|source| source != candidate) {
            return Err(refused(
                Kind::PlanInvalid,
                "Edit issues may only modify the goal's candidate repository",
            ));
        }
        return Ok(candidate.to_owned());
    }
    let mut repos = tx.list(Table::Source, Some(space_id)).await?;
    repos.retain(|source| source["kind"] == "repo");
    if let Some(preferred) = preferred {
        return repos
            .iter()
            .any(|repo| text(repo, "id") == preferred)
            .then(|| preferred.to_owned())
            .ok_or_else(|| {
                refused(
                    Kind::OutsideSpace,
                    "Source is not a repository in this space",
                )
            });
    }
    match repos.as_slice() {
        [repo] => Ok(text(repo, "id").to_owned()),
        _ => Err(refused(
            Kind::PlanInvalid,
            "An edit issue requires a single repository source in the space",
        )),
    }
}

/// The notes to sync. All of them are checked before any is written.
async fn syncable_notes(
    tx: &mut impl Records,
    ids: &[String],
    scopes: &[String],
) -> Result<Vec<Value>> {
    if ids.is_empty() {
        return Err(invalid("input.note_ids must be a non-empty array"));
    }
    let mut notes = Vec::with_capacity(ids.len());
    for id in ids {
        let (note, _) = tx.get(Table::Memory, id).await?;
        if note["state"] != "saved" {
            return Err(refused(
                Kind::Forbidden,
                format!("Memory note {id} is not in saved state"),
            ));
        }
        if !scopes.iter().any(|s| s == text(&note, "scope_key")) {
            return Err(refused(
                Kind::Forbidden,
                format!("Memory note {id} is outside the sender's visible scope"),
            ));
        }
        notes.push(note);
    }
    Ok(notes)
}

/// What one packet of an agent is sent with.
struct Sent<'a> {
    chat: &'a ChatInfo,
    agent: &'a str,
    goal: Value,
    space_id: String,
    caller: Value,
    recipient: Value,
    summary: &'a str,
    token_budget: Option<i64>,
    input: &'a Value,
    packet: Value,
}

fn delivered(packet_id: &str, issue_id: &Value) -> Value {
    json!({"packet_id":packet_id,"issue_id":issue_id,"status":"delivered"})
}

impl<A: Adapters> Work<A> {
    /// A packet that the user sends to an agent.
    pub async fn dispatch(&self, input: &Value) -> Result<Value> {
        let kind = required(input, "type", 32)?;
        rules::known(kind)?;
        let to = required(input, "to_agent_id", 64)?;
        let goal_id = required(input, "goal_id", 64)?;
        let summary = required(input, "summary", 4000)?;
        let token_budget = token_budget(input)?;
        let extra = input.get("input").cloned().unwrap_or_else(|| json!({}));

        let mut tx = self.db.begin().await?;
        let (goal, _) = tx.get(Table::Goal, goal_id).await?;
        let space_id = text(&goal, "space_id").to_owned();
        let space = open_space(&mut tx, &space_id).await?;
        let recipient = recipient(&mut tx, &space, to).await?;
        accepts(&recipient)?;
        let recipient_id = text(&recipient, "id").to_owned();
        let mut packet = NewPacket {
            kind,
            from: json!({"kind":"human"}),
            to: json!({"kind":"agent","agent_id":recipient_id}),
            goal_id,
            space_id: &space_id,
            summary,
            token_budget,
        }
        .stored(&mut tx);
        let packet_id = text(&packet, "id").to_owned();
        let mut drive = false;
        let mut notes_added = vec![];

        if kind == "MEMORY_SYNC" {
            let ids = note_ids(&extra)?;
            let target = match text(&extra, "scope") {
                "space" => format!("space:{space_id}"),
                "agent" | "" => format!("agent:{recipient_id}"),
                _ => return Err(invalid("input.scope must be agent or space")),
            };
            let scopes = [
                "user".to_owned(),
                format!("space:{space_id}"),
                format!("agent:{recipient_id}"),
            ];
            let notes = syncable_notes(&mut tx, &ids, &scopes).await?;
            packets::add(&mut tx, &packet).await?;
            packets::change(&mut tx, &packet_id, "awaiting", |_| {}).await?;
            for note in &notes {
                let mut draft =
                    Draft::new(&target, text(note, "title"), text(note, "body"), "you")?;
                draft.pinned = note["pinned"] == true;
                notes_added.push(memory::insert(&mut tx, draft).await?.id);
            }
            packet = packets::change(&mut tx, &packet_id, "completed", |packet| {
                packet["completed_by"] = json!("you");
            })
            .await?;
        } else {
            editable(&goal)?;
            if kind == "REVIEW_REQUEST" {
                reviews(&recipient)?;
            }
            let issue_kind = match kind {
                "REVIEW_REQUEST" => "review",
                "CHANGE_REQUEST" => "edit",
                "ESCALATE_APPROVAL" => "read",
                _ => issue_kind(&extra)?,
            };
            let source_id = if issue_kind == "edit" {
                let preferred = extra["source_id"].as_str();
                json!(edit_source(&mut tx, &goal, &space_id, preferred).await?)
            } else {
                goal["candidate"]["source_id"].clone()
            };
            let title = match text(&extra, "title") {
                "" => summary.chars().take(120).collect::<String>(),
                title => title.to_owned(),
            };
            let key = tx.new_id("pktkey");
            let issue = create::issue(
                &mut tx,
                &goal,
                json!({"key":key,"agent_id":recipient_id,"kind":issue_kind,
                    "source_id":source_id,"title":title,"brief":or(text(&extra, "brief"), summary),
                    "wake_reason":"packet","packet_id":packet_id,"token_budget":token_budget}),
            )
            .await?;
            packet["issue_id"] = issue["id"].clone();
            packets::add(&mut tx, &packet).await?;
            if goal["status"] == "review" {
                let mut reopened = goal.clone();
                reopened["status"] = json!("running");
                drive_state(&mut reopened, Some("working"));
                tx.save(&reopened).await?;
                tell_changes(&mut tx, &goal, &reopened).await?;
            }
            drive = true;
        }

        tx.commit().await?;
        self.node.notify();
        for id in notes_added {
            self.node.index(&id).await;
        }
        if drive {
            self.node.drive(goal_id);
        }
        Ok(packet)
    }

    /// The user answers or closes a packet that was sent to them.
    pub async fn complete_packet(
        &self,
        id: &str,
        answer: Option<&str>,
        files: Vec<Attachment>,
    ) -> Result<Value> {
        self.complete_in(self.db.begin().await?, id, answer, files)
            .await
    }

    pub(super) async fn complete_in(
        &self,
        mut tx: super::Tx<A>,
        id: &str,
        answer: Option<&str>,
        files: Vec<Attachment>,
    ) -> Result<Value> {
        let current = tx.packet(id).await?;
        if current["to"]["kind"] != "human" {
            return Err(refused(
                Kind::Forbidden,
                "Only packets addressed to the human may be completed via this endpoint",
            ));
        }
        if current["status"] == "completed" {
            return Err(refused(
                Kind::InvalidTransition,
                "Packet is already completed",
            ));
        }
        // Nobody would ever read it.
        if let Some(job) = current["escalates_issue_id"].as_str()
            && let Ok((job, _)) = tx.get(Table::Issue, job).await
            && job["status"] == "cancelled"
        {
            return Err(refused(
                Kind::InvalidTransition,
                "This job takes no more messages",
            ));
        }
        let goal_id = text(&current, "goal_id").to_owned();
        let added = attach(&mut tx, &goal_id, files).await?;
        let answer = (answer.is_some() || !added.is_empty())
            .then(|| with_files(answer.unwrap_or_default(), added));
        let answer = answer.as_deref();
        let escalation = current["type"] == "ESCALATE_APPROVAL";
        if escalation && answer.is_none() {
            return Err(invalid(
                "answer is required to complete an ESCALATE_APPROVAL packet",
            ));
        }
        let updated = packets::change(&mut tx, id, "completed", |packet| {
            if let Some(answer) = answer {
                packet["answer"] = json!(answer);
            }
            packet["completed_by"] = json!("you");
        })
        .await?;

        let mut drive = false;
        if escalation {
            let given = Answer {
                goal_id: &goal_id,
                chain_id: text(&current, "chain_id"),
                root_issue_id: text(&current, "escalates_issue_id"),
                answer,
                by: "you",
                completed_packet: Some(id),
            };
            escalate::complete_chain(&mut tx, given).await?;
            if let Ok((before, _)) = tx.get(Table::Goal, &goal_id).await
                && before["status"] == "running"
            {
                if before["phase"] == "blocked" {
                    let mut after = before.clone();
                    drive_state(&mut after, Some("working"));
                    tx.save(&after).await?;
                    tell_changes(&mut tx, &before, &after).await?;
                }
                drive = true;
            }
        }

        tx.commit().await?;
        self.node.notify();
        if drive {
            self.node.drive(&goal_id);
        }
        Ok(updated)
    }

    /// The `issue_create` tool: a `DELEGATE` to another agent from inside an issue.
    pub async fn delegate(&self, chat: &ChatInfo, agent: &str, args: &Value) -> Result<Value> {
        if chat.kind != ChatKind::Issue {
            return Err(refused(
                Kind::Forbidden,
                "issue_create is only available inside an issue",
            ));
        }
        let title = required(args, "title", 200)?;
        let assignee = required(args, "assignee", 64)?;
        let kind = issue_kind(args)?;
        let packet = json!({"type":"DELEGATE","to":assignee,"goal_id":chat.goal_id,
            "summary":title,
            "input":{"title":title,"brief":text(args, "brief"),"kind":kind}});
        self.send(chat, agent, &packet).await
    }

    /// The `a2a_send` tool of an agent.
    pub async fn send(&self, chat: &ChatInfo, agent: &str, args: &Value) -> Result<Value> {
        let kind = required(args, "type", 32)?;
        rules::known(kind)?;
        let summary = required(args, "summary", 4000)?;
        let token_budget = token_budget(args)?;
        let supplied = text(args, "goal_id").trim();
        let goal_id = if chat.kind == ChatKind::Issue {
            if !supplied.is_empty() && supplied != chat.goal_id {
                return Err(refused(
                    Kind::OutsideSpace,
                    "goal_id must match the active issue's goal",
                ));
            }
            chat.goal_id.as_str()
        } else {
            supplied
        };
        if goal_id.is_empty() {
            return Err(invalid("goal_id is required"));
        }
        let input = args.get("input").cloned().unwrap_or_else(|| json!({}));

        let mut tx = self.db.begin().await?;
        let (goal, _) = tx.get(Table::Goal, goal_id).await?;
        let space_id = text(&goal, "space_id").to_owned();
        let space = open_space(&mut tx, &space_id).await?;
        let (caller, _) = tx.get(Table::Agent, agent).await?;
        if !allowed(&space, &caller) {
            return Err(refused(
                Kind::OutsideSpace,
                "Sender is not allowed in this space",
            ));
        }

        if kind == "ESCALATE_APPROVAL" {
            let question = or(text(&input, "question").trim(), summary.trim());
            if question.is_empty() {
                return Err(invalid("question is required for ESCALATE_APPROVAL"));
            }
            let on_goal = goal["proposed_by"] == agent
                || issues_of(&mut tx, goal_id)
                    .await?
                    .iter()
                    .any(|i| text(i, "agent_id") == agent);
            if !on_goal {
                return Err(refused(
                    Kind::Forbidden,
                    "Only an agent working on this goal may escalate",
                ));
            }
            let issue = if chat.kind == ChatKind::Issue {
                Some(active_issue(&mut tx, chat, agent, goal_id).await?)
            } else {
                None
            };
            let asked = Question {
                goal: &goal,
                space: &space,
                caller: &caller,
                issue,
                question,
                token_budget,
                block_goal_on_human: true,
                only_human: false,
            };
            let outcome = escalate::one_hop(&mut tx, asked).await?;
            tx.commit().await?;
            self.node.notify();
            return Ok(match outcome {
                Outcome::ToAgent {
                    packet_id,
                    issue_id,
                    to_agent_id,
                } => {
                    self.node.drive(goal_id);
                    json!({"packet_id":packet_id,"issue_id":issue_id,"to":to_agent_id,
                        "status":"delivered"})
                }
                Outcome::ToHuman { packet_id } => {
                    json!({"packet_id":packet_id,"to":"human","status":"awaiting"})
                }
            });
        }

        let to = required(args, "to", 64)?;
        if to.eq_ignore_ascii_case("human") {
            return Err(refused(
                Kind::Forbidden,
                "Only ESCALATE_APPROVAL may be addressed to human",
            ));
        }
        let recipient = recipient(&mut tx, &space, to).await?;
        if recipient["id"] == caller["id"] {
            return Err(refused(
                Kind::SelfAssign,
                "An agent cannot send a packet to itself",
            ));
        }
        accepts(&recipient)?;
        let packet = NewPacket {
            kind,
            from: json!({"kind":"agent","agent_id":agent}),
            to: json!({"kind":"agent","agent_id":recipient["id"]}),
            goal_id,
            space_id: &space_id,
            summary,
            token_budget,
        }
        .stored(&mut tx);
        let sent = Sent {
            chat,
            agent,
            goal,
            space_id,
            caller,
            recipient,
            summary,
            token_budget,
            input: &input,
            packet,
        };
        match kind {
            "DELEGATE" => self.send_delegate(tx, sent).await,
            "REVIEW_REQUEST" => self.send_review(tx, sent).await,
            "CHANGE_REQUEST" => self.send_change(tx, sent).await,
            _ => self.send_memory(tx, sent).await,
        }
    }

    /// Commits a packet that made an issue, and wakes the driver for it.
    async fn deliver_issue(
        &self,
        mut tx: super::Tx<A>,
        mut sent: Sent<'_>,
        issue: &Value,
    ) -> Result<Value> {
        sent.packet["issue_id"] = issue["id"].clone();
        packets::add(&mut tx, &sent.packet).await?;
        tx.commit().await?;
        self.node.notify();
        self.node.drive(text(&sent.goal, "id"));
        Ok(delivered(text(&sent.packet, "id"), &issue["id"]))
    }

    async fn send_delegate(&self, mut tx: super::Tx<A>, sent: Sent<'_>) -> Result<Value> {
        if sent.chat.kind != ChatKind::Issue {
            return Err(refused(
                Kind::Forbidden,
                "DELEGATE is only available inside an issue",
            ));
        }
        let goal = &sent.goal;
        let goal_id = text(goal, "id");
        let mut current = active_issue(&mut tx, sent.chat, sent.agent, goal_id).await?;
        if !matches!(text(&current, "status"), "in_progress" | "in_review") {
            return Err(refused(Kind::InvalidTransition, "The issue is not running"));
        }
        if goal["status"] != "running" || limit_reached(goal).is_some() {
            return Err(refused(
                Kind::LimitReached,
                "The goal is not running or reached its limit",
            ));
        }
        if current["parent_id"].is_string() {
            return Err(refused(
                Kind::DepthExceeded,
                "A sub-issue cannot delegate further (depth <= 2)",
            ));
        }
        if !rules::can_delegate(
            sent.caller["can_delegate"].as_bool(),
            sent.caller["id"] == goal["proposed_by"],
        ) {
            return Err(refused(Kind::Forbidden, "This agent cannot delegate"));
        }
        let title = match text(sent.input, "title") {
            "" => sent.summary.chars().take(200).collect::<String>(),
            title => title.to_owned(),
        };
        let sub_kind = issue_kind(sent.input)?;
        let source_id = if sub_kind == "edit" {
            let preferred = current["source_id"].as_str();
            json!(edit_source(&mut tx, goal, &sent.space_id, preferred).await?)
        } else {
            current["source_id"].clone()
        };
        let key = tx.new_id("sub");
        let issue = create::issue(
            &mut tx,
            goal,
            json!({"key":key,"agent_id":sent.recipient["id"],"kind":sub_kind,
                "source_id":source_id,"parent_id":current["id"],"title":title,
                "brief":or(text(sent.input, "brief"), sent.summary),"wake_reason":"packet",
                "packet_id":sent.packet["id"],"token_budget":sent.token_budget}),
        )
        .await?;
        // The parent waits for it.
        if let Some(blocked) = current["blocked_by"].as_array_mut() {
            blocked.push(issue["key"].clone());
        } else {
            current["blocked_by"] = json!([issue["key"]]);
        }
        tx.save(&current).await?;
        self.deliver_issue(tx, sent, &issue).await
    }

    async fn send_review(&self, mut tx: super::Tx<A>, sent: Sent<'_>) -> Result<Value> {
        reviews(&sent.recipient)?;
        editable(&sent.goal)?;
        let target = required(sent.input, "issue_id", 64)?;
        let (edit, _) = tx.get(Table::Issue, target).await?;
        if edit["goal_id"] != sent.goal["id"] {
            return Err(refused(
                Kind::OutsideSpace,
                "issue_id does not belong to this goal",
            ));
        }
        if edit["kind"] != "edit" || edit["agent_id"] != sent.agent {
            return Err(refused(
                Kind::Forbidden,
                "Only the assignee of that edit issue may send REVIEW_REQUEST",
            ));
        }
        let blocked_by = if edit["status"] == "done" {
            json!([])
        } else {
            json!([edit["key"]])
        };
        let key = tx.new_id("rev");
        let issue = create::issue(
            &mut tx,
            &sent.goal,
            json!({"key":key,"agent_id":sent.recipient["id"],"kind":"review",
                "source_id":edit["source_id"],"review_for":target,
                "title":format!("Review: {}", text(&edit, "title")),"brief":sent.summary,
                "blocked_by":blocked_by,"wake_reason":"packet",
                "packet_id":sent.packet["id"],"token_budget":sent.token_budget}),
        )
        .await?;
        self.deliver_issue(tx, sent, &issue).await
    }

    async fn send_change(&self, mut tx: super::Tx<A>, sent: Sent<'_>) -> Result<Value> {
        let goal = &sent.goal;
        editable(goal)?;
        let note_id = required(sent.input, "note_id", 64)?;
        let issues = issues_of(&mut tx, text(goal, "id")).await?;
        let (review, note) = issues
            .iter()
            .find_map(|issue| {
                issue["review_notes"]
                    .as_array()?
                    .iter()
                    .find(|note| note["id"] == note_id)
                    .map(|note| (issue.clone(), note.clone()))
            })
            .ok_or_else(Error::not_found)?;
        if review["kind"] != "review" || review["agent_id"] != sent.agent {
            return Err(refused(
                Kind::Forbidden,
                "Only the reviewer of the review issue that note belongs to may send CHANGE_REQUEST",
            ));
        }
        // The agent of the reviewed issue, or of the last edit when the whole goal was reviewed.
        let editor = review["review_for"]
            .as_str()
            .and_then(|id| {
                issues
                    .iter()
                    .find(|i| text(i, "id") == id)
                    .map(|i| text(i, "agent_id").to_owned())
            })
            .or_else(|| {
                let mut with_issues = goal.clone();
                with_issues["issues"] = json!(issues);
                last_editor(&with_issues)
            })
            .ok_or_else(|| {
                refused(
                    Kind::PlanInvalid,
                    "No edit assignee found for this review note",
                )
            })?;
        if text(&sent.recipient, "id") != editor {
            return Err(refused(
                Kind::Forbidden,
                "CHANGE_REQUEST must be addressed to the edit assignee",
            ));
        }
        let preferred = review["source_id"].as_str();
        let source_id = edit_source(&mut tx, goal, &sent.space_id, preferred).await?;
        let blocked_by = if review["status"] == "done" {
            json!([])
        } else {
            json!([review["key"]])
        };
        let words = text(&note, "text");
        let note_ref = if text(&note, "file").is_empty() {
            words.to_owned()
        } else {
            format!("{}:{} {words}", text(&note, "file"), note["line"])
        };
        let key = tx.new_id("fix");
        let issue = create::issue(
            &mut tx,
            goal,
            json!({"key":key,"agent_id":editor,"kind":"edit","source_id":source_id,
                "title":format!("Fix: {}", words.chars().take(80).collect::<String>()),
                "brief":format!("{}\n\nReview note: {note_ref}", sent.summary),
                "blocked_by":blocked_by,"wake_reason":"packet",
                "packet_id":sent.packet["id"],"token_budget":sent.token_budget}),
        )
        .await?;
        for mut check in tx.list(Table::Check, Some(text(goal, "id"))).await? {
            if check["state"] == "passed" || check["state"] == "failed" {
                check["state"] = json!("pending");
                check["candidate_sha"] = Value::Null;
                tx.save(&check).await?;
            }
        }
        self.deliver_issue(tx, sent, &issue).await
    }

    async fn send_memory(&self, mut tx: super::Tx<A>, sent: Sent<'_>) -> Result<Value> {
        if sent.caller["memory_on"] == false {
            return Err(refused(
                Kind::Forbidden,
                "Memory is disabled for this agent",
            ));
        }
        let ids = note_ids(sent.input)?;
        let recipient_id = text(&sent.recipient, "id");
        let space_id = sent.space_id.as_str();
        let target = match text(sent.input, "scope") {
            "agent" => format!("agent:{recipient_id}"),
            "space" => format!("space:{space_id}"),
            _ => return Err(invalid("input.scope must be agent or space")),
        };
        if sent.chat.space_id != space_id {
            return Err(refused(
                Kind::Forbidden,
                "Memory sync requires the current space",
            ));
        }
        let shared = target.starts_with("space:");
        let mut scopes = vec!["user".to_owned(), format!("space:{space_id}")];
        if shared {
            scopes.push(format!("agent:{}", sent.agent));
        }
        let notes = syncable_notes(&mut tx, &ids, &scopes).await?;
        let packet_id = text(&sent.packet, "id");
        packets::add(&mut tx, &sent.packet).await?;
        packets::change(&mut tx, packet_id, "awaiting", |_| {}).await?;
        let by = format!("agent:{}", sent.agent);
        let mut added = Vec::with_capacity(notes.len());
        let source = self.node.source(sent.chat, sent.agent);
        for note in &notes {
            let goal = if shared {
                current_goal(&mut tx, text(&sent.goal, "id")).await?
            } else {
                None
            };
            let mut draft = Draft::new(&target, text(note, "title"), text(note, "body"), &by)?;
            draft.pinned = note["pinned"] == true;
            draft.goal = goal;
            draft.source = source.clone();
            draft.evidence = shared.then(|| Evidence {
                kind: "unverified".into(),
                reference: format!("Memory note {}", text(note, "id")),
            });
            draft.review = shared;
            added.push(memory::insert(&mut tx, draft).await?.id);
        }
        packets::change(&mut tx, packet_id, "completed", |packet| {
            packet["completed_by"] = json!(by);
        })
        .await?;
        tx.commit().await?;
        self.node.notify();
        for id in &added {
            self.node.index(id).await;
        }
        Ok(json!({"packet_id":packet_id,"status":"completed","note_ids":added}))
    }
}

/// The issue that an agent works in, which has to be its own and of this goal.
async fn active_issue(
    tx: &mut impl Records,
    chat: &ChatInfo,
    agent: &str,
    goal_id: &str,
) -> Result<Value> {
    let (issue, _) = tx.get(Table::Issue, &chat.id).await?;
    if text(&issue, "goal_id") != goal_id || text(&issue, "agent_id") != agent {
        return Err(refused(
            Kind::Forbidden,
            "Active issue does not match caller and goal",
        ));
    }
    Ok(issue)
}
