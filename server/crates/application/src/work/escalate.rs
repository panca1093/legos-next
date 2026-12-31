//! Escalation: a question walks up `reports_to`, one agent at a time, until somebody answers.

use std::collections::HashSet;

use domain::Result;
use domain::work::blocker::Cause;
use domain::work::packet as rules;
use serde_json::{Value, json};

use super::ports::{Adapters, Event, Records, Table};
use super::state::{change_issue, stand_still, tell_changes, tell_chat};
use super::{Work, create, issues_of, open_space, packets, text};
use crate::chat::ports::ChatStore;
use crate::ports::{Changes, Database, Events, Moment, Transaction};

/// Whether this space lists the agent.
pub(super) fn allowed(space: &Value, agent: &Value) -> bool {
    space["agent_ids"]
        .as_array()
        .is_some_and(|ids| ids.contains(&agent["id"]))
}

pub(super) fn can_receive(agent: &Value) -> bool {
    rules::can_receive(agent["can_receive"].as_bool())
}

pub(super) struct NewPacket<'a> {
    pub kind: &'a str,
    pub from: Value,
    pub to: Value,
    pub goal_id: &'a str,
    pub space_id: &'a str,
    pub summary: &'a str,
    pub token_budget: Option<i64>,
}

impl NewPacket<'_> {
    pub fn stored(self, tx: &mut (impl Records + Moment)) -> Value {
        let now = tx.now();
        json!({"id":tx.new_id("pkt"),"type":self.kind,"from":self.from,"to":self.to,
            "goal_id":self.goal_id,"space_id":self.space_id,"summary":self.summary,
            "token_budget":self.token_budget,"status":"delivered",
            "created_at":now,"updated_at":now})
    }
}

pub(super) enum Outcome {
    ToAgent {
        packet_id: String,
        issue_id: String,
        to_agent_id: String,
    },
    ToHuman {
        packet_id: String,
    },
}

pub(super) struct Question<'a> {
    pub goal: &'a Value,
    pub space: &'a Value,
    pub caller: &'a Value,
    pub issue: Option<Value>,
    pub question: &'a str,
    pub token_budget: Option<i64>,
    pub block_goal_on_human: bool,
    /// The job had its one question to an agent.
    pub only_human: bool,
}

/// One hop up, guarded against a second one for the same issue and against circles.
pub(super) async fn one_hop(
    tx: &mut (impl Records + Events<Event> + Moment + ChatStore),
    asked: Question<'_>,
) -> Result<Outcome> {
    let Question {
        goal,
        space,
        caller,
        issue: current,
        question,
        token_budget,
        block_goal_on_human,
        only_human,
    } = asked;
    let goal_id = text(goal, "id").to_owned();
    let space_id = text(goal, "space_id").to_owned();
    let caller_id = text(caller, "id").to_owned();
    let all_issues = issues_of(tx, &goal_id).await?;

    let root = current
        .as_ref()
        .map(|i| match text(i, "escalates") {
            "" => text(i, "id").to_owned(),
            root => root.to_owned(),
        })
        .unwrap_or_default();

    let chain_id = current
        .as_ref()
        .and_then(|i| i["chain_id"].as_str().filter(|s| !s.is_empty()))
        .map(str::to_owned)
        .unwrap_or_else(|| tx.new_id("chn"));

    // An issue that already escalated gets the same answer again.
    if let Some(cur) = &current {
        if let Some(id) = cur["escalation"].as_str()
            && let Some(esc) = all_issues.iter().find(|i| text(i, "id") == id)
            && matches!(text(esc, "status"), "todo" | "in_progress" | "in_review")
        {
            return Ok(Outcome::ToAgent {
                packet_id: text(esc, "packet_id").to_owned(),
                issue_id: id.to_owned(),
                to_agent_id: text(esc, "agent_id").to_owned(),
            });
        }
        if let Some(id) = cur["human_packet_id"].as_str() {
            return Ok(Outcome::ToHuman {
                packet_id: id.to_owned(),
            });
        }
    }

    // Every agent this chain has been at, by its issues and packets.
    let mut visited = HashSet::from([caller_id.clone()]);
    for issue in &all_issues {
        if (!chain_id.is_empty() && text(issue, "chain_id") == chain_id)
            || (!root.is_empty() && (text(issue, "id") == root || text(issue, "escalates") == root))
        {
            visited.insert(text(issue, "agent_id").to_owned());
        }
    }
    for packet in tx.escalations(&goal_id).await? {
        if text(&packet, "chain_id") == chain_id {
            if packet["to"]["kind"] == "human" && packet["status"] == "awaiting" {
                return Ok(Outcome::ToHuman {
                    packet_id: text(&packet, "id").to_owned(),
                });
            }
            for end in ["from", "to"] {
                if let Some(agent) = packet[end]["agent_id"].as_str() {
                    visited.insert(agent.to_owned());
                }
            }
        }
    }

    // A stuck worker asks its manager, or else who planned the work, or the lead of the space.
    let mut asked = vec![text(caller, "reports_to")];
    if current.as_ref().is_none_or(|i| !i["escalates"].is_string()) {
        // What the user wrote was planned by no agent.
        if goal["origin"]["by"] != "user" {
            asked.push(text(goal, "proposed_by"));
        }
        asked.push(text(space, "lead_agent_id"));
    }
    let mut manager = None;
    for id in asked {
        if only_human || matches!(id, "" | "human") || visited.contains(id) {
            continue;
        }
        let found = tx.get(Table::Agent, id).await.ok().map(|(agent, _)| agent);
        manager = found.filter(|agent| allowed(space, agent) && can_receive(agent));
        if manager.is_some() {
            break;
        }
    }

    let manager_id = manager.as_ref().map(|agent| text(agent, "id").to_owned());
    let to = match &manager_id {
        Some(id) => json!({"kind":"agent","agent_id":id}),
        None => json!({"kind":"human"}),
    };
    let mut packet = NewPacket {
        kind: "ESCALATE_APPROVAL",
        from: json!({"kind":"agent","agent_id":caller_id}),
        to,
        goal_id: &goal_id,
        space_id: &space_id,
        summary: question,
        token_budget,
    }
    .stored(tx);
    let packet_id = text(&packet, "id").to_owned();
    packet["chain_id"] = json!(chain_id);
    if !root.is_empty() {
        packet["escalates_issue_id"] = json!(root);
    }

    if let Some(manager_id) = manager_id {
        let title = current
            .as_ref()
            .map(|i| format!("Escalation: {}", text(i, "title")))
            .unwrap_or_else(|| format!("Escalation from {}", text(caller, "name")));
        let brief = format!(
            "Escalated approval request from {}: {question}\n\nIf you can resolve it, call issue_report with status done and your answer in summary. What only the owner can know or decide, such as a secret, money or a choice of theirs, is not yours to guess: escalate further with a2a_send(ESCALATE_APPROVAL) or issue_report(blocked).",
            text(caller, "name")
        );
        let key = tx.new_id("esc");
        let issue = create::issue(
            tx,
            goal,
            json!({"key":key,"agent_id":manager_id,"kind":"read","chain_id":chain_id,
                "escalates":(!root.is_empty()).then_some(&root),"title":title,"brief":brief,
                "question":question,"wake_reason":"packet","packet_id":packet_id,"token_budget":token_budget}),
        )
        .await?;
        let issue_id = text(&issue, "id").to_owned();
        packet["issue_id"] = json!(issue_id);
        packets::add(tx, &packet).await?;
        if let Some(mut cur) = current {
            cur["chain_id"] = json!(chain_id);
            cur["escalation"] = json!(issue_id);
            cur["escalated"] = json!(true);
            cur["escalation_requested"] = json!(question);
            tx.save(&cur).await?;
        }
        return Ok(Outcome::ToAgent {
            packet_id,
            issue_id,
            to_agent_id: manager_id,
        });
    }

    packets::add(tx, &packet).await?;
    packets::change(tx, &packet_id, "awaiting", |_| {}).await?;
    if let Some(mut cur) = current {
        cur["chain_id"] = json!(chain_id);
        cur["human_packet_id"] = json!(packet_id);
        cur["escalated"] = json!(true);
        cur["escalation_requested"] = json!(question);
        tx.save(&cur).await?;
    }
    if block_goal_on_human && goal["status"] == "running" {
        let mut blocked = goal.clone();
        stand_still(&mut blocked, Cause::Question, question);
        tx.save(&blocked).await?;
        tell_changes(tx, goal, &blocked).await?;
        let words = format!("Needs you: {} ({question})", text(goal, "title"));
        tell_chat(tx, &blocked, &words).await?;
    }
    Ok(Outcome::ToHuman { packet_id })
}

/// The answer to a chain of escalations, and who gave it.
pub(super) struct Answer<'a> {
    pub goal_id: &'a str,
    pub chain_id: &'a str,
    pub root_issue_id: &'a str,
    pub answer: Option<&'a str>,
    pub by: &'a str,
    pub completed_packet: Option<&'a str>,
}

/// Settles every packet and issue of the chain and wakes the issue that asked.
pub(super) async fn complete_chain(
    tx: &mut (impl Records + Events<Event> + Moment),
    given: Answer<'_>,
) -> Result<()> {
    let Answer {
        goal_id,
        chain_id,
        root_issue_id: root,
        answer,
        by,
        completed_packet,
    } = given;
    if !chain_id.is_empty() || !root.is_empty() {
        for packet in tx.escalations(goal_id).await? {
            let id = text(&packet, "id").to_owned();
            if packet["status"] == "completed" || completed_packet == Some(id.as_str()) {
                continue;
            }
            let same_chain = !chain_id.is_empty() && text(&packet, "chain_id") == chain_id;
            let same_root = chain_id.is_empty()
                && !root.is_empty()
                && text(&packet, "escalates_issue_id") == root;
            if same_chain || same_root {
                packets::change(tx, &id, "completed", |packet| {
                    if let Some(answer) = answer {
                        packet["answer"] = json!(answer);
                    }
                    packet["completed_by"] = json!(by);
                })
                .await?;
            }
        }
    }

    if root.is_empty() {
        return Ok(());
    }

    for issue in &issues_of(tx, goal_id).await? {
        let same_chain = (!chain_id.is_empty() && text(issue, "chain_id") == chain_id)
            || (chain_id.is_empty() && text(issue, "escalates") == root);
        if same_chain
            && text(issue, "id") != root
            && matches!(text(issue, "status"), "blocked" | "todo")
        {
            let _ = change_issue(tx, text(issue, "id"), "cancelled", |_| {}).await;
        }
    }

    let Ok((mut issue, _)) = tx.get(Table::Issue, root).await else {
        return Ok(());
    };
    if matches!(text(&issue, "status"), "blocked" | "todo") {
        let label = if by == "you" { "Answer" } else { "Lead" };
        let wake = |issue: &mut Value| {
            if let Some(answer) = answer {
                let brief = format!("{}\n\n{label}: {answer}", text(issue, "brief"));
                issue["brief"] = json!(brief);
            }
            issue["reason"] = Value::Null;
            issue["report"] = Value::Null;
            issue["wake_reason"] = json!("answered");
            issue["escalation"] = Value::Null;
            issue["human_packet_id"] = Value::Null;
            issue["escalation_requested"] = Value::Null;
            issue["pending_answer"] = Value::Null;
        };
        if issue["status"] == "blocked" {
            change_issue(tx, root, "todo", wake).await?;
        } else {
            wake(&mut issue);
            tx.save(&issue).await?;
        }
    } else if matches!(text(&issue, "status"), "in_progress" | "in_review")
        && let Some(answer) = answer
    {
        // The issue still runs: the driver takes the answer when its turn ends.
        // A job can have two questions out, and both may be answered within one turn.
        let earlier = issue["pending_answer"].as_str().map(|a| format!("{a}\n"));
        issue["pending_answer"] = json!(earlier.unwrap_or_default() + answer);
        tx.save(&issue).await?;
    }
    Ok(())
}

/// Answers the chain of an escalation issue, or of the blocked issue that asked. Says whether
/// there was one.
pub async fn answer_chain(
    tx: &mut (impl Records + Events<Event> + Moment),
    issue: &Value,
    answer: &str,
) -> Result<bool> {
    let root = match text(issue, "escalates") {
        "" if issue["status"] == "blocked" && issue["chain_id"].is_string() => text(issue, "id"),
        root => root,
    };
    if root.is_empty() {
        return Ok(false);
    }
    let given = Answer {
        goal_id: text(issue, "goal_id"),
        chain_id: text(issue, "chain_id"),
        root_issue_id: root,
        answer: Some(answer),
        by: "you",
        completed_packet: None,
    };
    complete_chain(tx, given).await?;
    Ok(true)
}

pub async fn on_issue_started(
    tx: &mut (impl Records + Events<Event> + Moment),
    issue: &Value,
) -> Result<()> {
    let id = text(issue, "packet_id");
    if !id.is_empty()
        && let Ok(packet) = tx.packet(id).await
        && packet["status"] == "delivered"
    {
        packets::change(tx, id, "awaiting", |_| {}).await?;
    }
    Ok(())
}

pub async fn on_issue_done(
    tx: &mut (impl Records + Events<Event> + Moment),
    issue: &Value,
) -> Result<()> {
    let id = text(issue, "packet_id");
    let escalates = text(issue, "escalates");
    let summary = text(&issue["report"], "summary");
    let by = format!("agent:{}", text(issue, "agent_id"));
    if !id.is_empty()
        && let Ok(packet) = tx.packet(id).await
        && packet["status"] != "completed"
    {
        packets::change(tx, id, "completed", |packet| {
            if !escalates.is_empty() && !summary.is_empty() {
                packet["answer"] = json!(summary);
            }
            packet["completed_by"] = json!(by);
        })
        .await?;
    }
    if !escalates.is_empty() {
        let given = Answer {
            goal_id: text(issue, "goal_id"),
            chain_id: text(issue, "chain_id"),
            root_issue_id: escalates,
            answer: (!summary.is_empty()).then_some(summary),
            by: &by,
            completed_packet: (!id.is_empty()).then_some(id),
        };
        complete_chain(tx, given).await?;
    }
    Ok(())
}

impl<A: Adapters> Work<A> {
    /// A blocked issue asks one hop up, once. Says whether an agent has it now, so that the goal
    /// does not block yet.
    pub async fn escalate_blocked(
        &self,
        goal: &Value,
        issue: &Value,
        all: &[Value],
    ) -> Result<bool> {
        if issue["status"] != "blocked" {
            return Ok(false);
        }
        let escalation = issue["escalates"].is_string();
        let requested = issue["escalation_requested"].is_string();
        if let Some(id) = issue["escalation"].as_str()
            && let Some(esc) = all.iter().find(|i| text(i, "id") == id)
        {
            return Ok(matches!(
                text(esc, "status"),
                "todo" | "in_progress" | "in_review"
            ));
        }
        if issue["human_packet_id"].is_string() {
            return Ok(false);
        }
        // An issue has to say that it is blocked; an escalation issue goes on when it failed too.
        if !escalation && issue["report"]["status"] != "blocked" && !requested {
            return Ok(false);
        }
        let said = match text(&issue["report"], "status") {
            "blocked" => text(&issue["report"], "reason"),
            _ => "",
        };
        // The reason can be another stop, such as used-up tokens, and is no question then.
        let reason = [
            said,
            text(issue, "escalation_requested"),
            text(issue, "question"),
            text(issue, "reason"),
        ]
        .into_iter()
        .find(|text| !text.is_empty())
        .unwrap_or("Blocked and requires escalation")
        .to_owned();

        let mut tx = self.db.begin().await?;
        let space = open_space(&mut tx, text(goal, "space_id")).await?;
        let (agent, _) = tx.get(Table::Agent, text(issue, "agent_id")).await?;
        let (stored, _) = tx.get(Table::Issue, text(issue, "id")).await?;
        let asked = Question {
            goal,
            space: &space,
            caller: &agent,
            issue: Some(stored),
            question: &reason,
            token_budget: None,
            block_goal_on_human: false,
            only_human: issue["escalated"] == true,
        };
        let outcome = one_hop(&mut tx, asked).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(matches!(outcome, Outcome::ToAgent { .. }))
    }
}
