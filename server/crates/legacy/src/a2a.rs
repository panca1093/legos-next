use std::sync::Arc;

use application::work::{escalate, packets, ports::Records};
use domain::work::packet as rules_of_packet;
use laravel::db::sqlx::SqliteConnection;
use serde_json::{Value, json};

use crate::{Daemon, chat::Kind, chat_area, http::Result, mcp::Scope, work_area};

pub fn tools(kind: Kind) -> Vec<Value> {
    let a2a_send = json!({
        "name": "a2a_send",
        "description": "Send a typed A2A coordination packet (DELEGATE, REVIEW_REQUEST, CHANGE_REQUEST, ESCALATE_APPROVAL, MEMORY_SYNC) routed and audited by the daemon.",
        "inputSchema": {
            "type": "object",
            "required": ["type", "summary"],
            "properties": {
                "type": {"enum": rules_of_packet::TYPES},
                "to": {"type": "string", "description": "Recipient agent name or ID (ignored for ESCALATE_APPROVAL, which routes along reports_to)"},
                "goal_id": {"type": "string", "description": "Goal ID (defaults to current issue's goal)"},
                "summary": {"type": "string"},
                "token_budget": {"type": "integer"},
                "input": {"type": "object"}
            }
        }
    });
    let issue_create = json!({
        "name": "issue_create",
        "description": "Delegate: create a sub-issue under your own issue for another agent in this space and emit a DELEGATE packet. Your issue waits until it is done.",
        "inputSchema": {
            "type": "object",
            "required": ["title", "assignee"],
            "properties": {
                "title": {"type": "string"},
                "brief": {"type": "string"},
                "assignee": {"type": "string"},
                "kind": {"enum": ["edit", "read"]}
            }
        }
    });
    match kind {
        Kind::Issue => vec![a2a_send, issue_create],
        Kind::Session => vec![a2a_send],
        Kind::Agent => vec![],
    }
}

pub async fn call(
    daemon: &Arc<Daemon>,
    scope: &Scope,
    name: &str,
    args: &Value,
) -> Option<Result<Value>> {
    match name {
        "a2a_send" | "issue_create" => {}
        _ => return None,
    }
    let cases = work_area::cases(daemon.clone());
    let chat = chat_area::info(&scope.chat);
    let sent = if name == "a2a_send" {
        cases.send(&chat, &scope.agent, args).await
    } else {
        cases.delegate(&chat, &scope.agent, args).await
    };
    Some(sent.map_err(Into::into))
}

pub(crate) async fn complete_from_issue_retry(
    tx: &mut SqliteConnection,
    issue: &Value,
    answer: Option<&str>,
) -> Result<bool> {
    let mut tx = work_area::within(tx);
    Ok(escalate::complete_from_retry(&mut tx, issue, answer).await?)
}

pub(crate) async fn on_issue_started(tx: &mut SqliteConnection, issue: &Value) -> Result<()> {
    Ok(escalate::on_issue_started(&mut work_area::within(tx), issue).await?)
}

pub(crate) async fn on_issue_done(tx: &mut SqliteConnection, issue: &Value) -> Result<()> {
    Ok(escalate::on_issue_done(&mut work_area::within(tx), issue).await?)
}

pub(crate) async fn maybe_escalate_blocked(
    daemon: &Arc<Daemon>,
    goal: &Value,
    issue: &Value,
    all: &[Value],
) -> Result<bool> {
    let cases = work_area::cases(daemon.clone());
    Ok(cases.escalate_blocked(goal, issue, all).await?)
}

pub(crate) async fn pending_human_packets(tx: &mut SqliteConnection) -> Result<Vec<Value>> {
    Ok(packets::asked(&mut work_area::within(tx)).await?)
}

pub(crate) async fn packets_for_agent(
    db: &mut SqliteConnection,
    goal_id: &str,
    agent_id: &str,
) -> Result<Vec<Value>> {
    Ok(work_area::within(db).packets_to(goal_id, agent_id).await?)
}
