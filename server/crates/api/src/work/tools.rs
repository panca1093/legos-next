//! The tools of work that agents call over MCP.

use domain::chat::ChatKind;
use domain::work::packet as rules_of_packet;
use serde_json::{Value, json};

/// What a chat of this kind may call of work, `ask_user` among them: the order is part of the list.
pub fn tools(kind: ChatKind) -> Vec<Value> {
    let ask = json!({"name":"ask_user","description":"Ask the user a question in this conversation, then end the turn.",
        "inputSchema":{"type":"object","required":["question"],"properties":{"question":{"type":"string"},"options":{"type":"array","items":{"type":"string"}}}}});
    let propose = json!({"name":"goal_propose","description":"Propose a goal: done_criteria, issues, checks and limits. The user starts it. Pass goal_id to edit an existing proposed goal in place. Always include 1-12 concrete done_criteria saying when the task is done. Use it for deep reviews and for work that changes files or ends in a PR; answer quick read-only requests directly. A review is one `review` issue. Do not add issues or checks that change anything the user did not ask for.",
        "inputSchema":{"type":"object","required":["title","done_criteria","issues"],"properties":{
        "goal_id":{"type":"string","description":"Optional id of an existing proposed goal to revise in place instead of creating a new one"},
        "title":{"type":"string"},
        "type":{"enum":["code","doc","research","decision","ops","data"]},
        "done_criteria":{"type":"array","items":{"type":"string"},"description":"1-12 concrete acceptance criteria saying when the task is done"},
        "checks":{"type":"array","items":{"type":"object","required":["kind"],"properties":{"kind":{"enum":["command","http","review"]},
            "spec":{"type":"object","description":"command: {run (required), timeout_s}; http: {url (required), method, expect_status}; review: {agent}"}}}},
        "issues":{"type":"array","items":{"type":"object","required":["key","agent","title"],"properties":{"key":{"type":"string"},"agent":{"type":"string"},
            "kind":{"enum":["edit","review","read"]},"source":{"type":"string"},"title":{"type":"string"},"brief":{"type":"string"},
            "blocked_by":{"type":"array","items":{"type":"string"}}}}},
        "limits":{"type":"object","properties":{"minutes":{"type":"integer"},"tokens":{"type":"integer"}}}}}});
    let report = json!({"name":"issue_report","description":"Report the result of your issue before you end your turn.",
        "inputSchema":{"type":"object","required":["status","summary"],"properties":{"status":{"enum":["done","blocked"]},"summary":{"type":"string"},
        "reason":{"type":"string"},"verdict":{"enum":["approve","changes"]},
        "notes":{"type":"array","items":{"type":"object","required":["text"],"properties":{"file":{"type":"string"},"line":{"type":"integer"},"text":{"type":"string"}}}}}}});
    let handoff = json!({"name":"handoff","description":"Offer to hand off separate work to another agent. Pass exactly one of agent, new_agent or engine. Posts an offer card; nothing starts until the user accepts it, and accepting opens a new session led by that agent in its own branch, which cannot see unmerged work.",
        "inputSchema":{"type":"object","required":["title","summary","brief","reason"],"properties":{
            "agent":{"type":"string","description":"Name or id of an existing agent"},
            "new_agent":{"type":"object","required":["name","purpose","engine"],"properties":{
                "name":{"type":"string"},"purpose":{"type":"string","description":"At most 80 characters"},
                "engine":{"type":"string","description":"Engine id, key, or name"}}},
            "engine":{"type":"string","description":"Engine id, key, or name, when no particular agent is needed"},
            "model":{"type":"string","description":"Optional model id advertised by the target engine"},
            "title":{"type":"string"},
            "summary":{"type":"string","description":"One sentence for the user: what is handed off"},
            "reason":{"type":"string","description":"Why this agent"},
            "brief":{"type":"string","description":"The full instruction for the agent; it sees nothing else from this chat"}}}});
    let mut list = match kind {
        ChatKind::Session => vec![propose, ask, handoff],
        ChatKind::Issue => vec![report],
        ChatKind::Agent => vec![handoff],
    };
    list.extend(packet_tools(kind));
    list
}

/// The tools a session may call, without those of its memory.
pub fn session_tools(kind: ChatKind, home: bool, from_handoff: bool) -> Vec<Value> {
    let mut list = if home { draft_tools() } else { tools(kind) };
    // The user already approved a handoff's brief, so its session does the work itself.
    if from_handoff {
        list.retain(|tool| tool["name"] != "goal_propose");
    }
    list.push(crate::agents::tool());
    list
}

/// The only action of the home chat.
pub fn draft_tools() -> Vec<Value> {
    let goal = json!({"type":"object","properties":{"title":{"type":"string"},"outcome":{"type":"string"},"scope":{"type":"string"},
        "done_criteria":{"type":"array","items":{"type":"string"}},"type":{"enum":["code","doc","research","decision","ops","data"]},
        "space_id":{"type":"string","description":"Existing space; omit it and accepting creates one (a code goal then gets its repo folder from the user in the card)"}}});
    vec![json!({"name":"draft_propose",
        "description":"Propose a goal, a plan of 2-4 ordered goals, or a specialist agent as a card. Nothing is created or started until the user accepts. Pass draft_id to supersede an earlier draft with a revision.",
        "inputSchema":{"type":"object","required":["kind","title","payload"],"properties":{
            "kind":{"enum":["goal","plan","agent"]},"title":{"type":"string"},"draft_id":{"type":"string"},
            "payload":{"type":"object","description":"goal: {title,outcome,scope,done_criteria[],type?,space_id?}; plan: {title,goals:[same as goal],space_id?}; agent: {name,purpose,why,engine_id}","properties":{"goals":{"type":"array","items":goal}}}}}})]
}

pub fn repair() -> Value {
    json!({
        "name":"propose_repair",
        "description":"Offer a repair for a listed blocker in this task. Only the owner can run it. Use the exact blocker_id. For answer, give the proposed answer. For message, give instructions to send before retrying a failed job. Never supply secrets, spending decisions or product choices.",
        "inputSchema":{"type":"object","additionalProperties":false,"required":["blocker_id","kind"],"properties":{
            "blocker_id":{"type":"string"},
            "kind":{"enum":["retry","continue","answer","message"]},
            "text":{"type":"string","description":"Required only for answer or message"}
        }}
    })
}

fn packet_tools(kind: ChatKind) -> Vec<Value> {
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
        ChatKind::Issue => vec![a2a_send, issue_create],
        ChatKind::Session => vec![a2a_send],
        ChatKind::Agent => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_handoff_session_cannot_propose_a_goal() {
        let names = |from_handoff| {
            session_tools(ChatKind::Session, false, from_handoff)
                .iter()
                .map(|tool| tool["name"].as_str().unwrap_or_default().to_owned())
                .collect::<Vec<_>>()
        };
        assert!(names(false).contains(&"goal_propose".to_owned()));
        assert!(!names(true).contains(&"goal_propose".to_owned()));
    }
}
