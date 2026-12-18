use std::sync::Arc;

use axum::http::StatusCode;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::{
    Daemon,
    chat::Kind,
    goal,
    http::{self, Error, Result, device::auth, json_response, snapshot, workspace},
    hub,
    mcp::Scope,
    memory,
    store::{self, field},
};

pub const PACKET_TYPES: &[&str] = &[
    "DELEGATE",
    "REVIEW_REQUEST",
    "CHANGE_REQUEST",
    "ESCALATE_APPROVAL",
    "MEMORY_SYNC",
];

pub fn routes(route: &mut Router) {
    route.get("/packets", list_packets);
    route.post("/packets", dispatch_packet);
    route.get("/packets/{id}", get_packet);
    route.post("/packets/{id}/complete", complete_packet);
}

pub fn tools(kind: Kind) -> Vec<Value> {
    let a2a_send = json!({
        "name": "a2a_send",
        "description": "Send a typed A2A coordination packet (DELEGATE, REVIEW_REQUEST, CHANGE_REQUEST, ESCALATE_APPROVAL, MEMORY_SYNC) routed and audited by the daemon.",
        "inputSchema": {
            "type": "object",
            "required": ["type", "summary"],
            "properties": {
                "type": {"enum": PACKET_TYPES},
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
        "a2a_send" => Some(a2a_send(daemon, scope, args).await),
        "issue_create" => Some(issue_create(daemon, scope, args).await),
        _ => None,
    }
}

async fn emit_packet(tx: &mut SqliteConnection, packet: &Value, event: &str) -> Result<()> {
    let mut topics = vec![
        format!("goal:{}", field(packet, "goal_id")),
        format!("space:{}", field(packet, "space_id")),
        "node".to_owned(),
    ];
    if packet["to"]["kind"] == "human" {
        topics.push("needs".to_owned());
    }
    for topic in topics {
        hub::emit(tx, &topic, event, packet).await?;
    }
    Ok(())
}

pub(crate) async fn insert_packet(tx: &mut SqliteConnection, packet: &Value) -> Result<()> {
    sqlx::query(
        "INSERT INTO packets (id, type, from_kind, from_agent_id, to_kind, to_agent_id, goal_id, space_id, status, created_at, updated_at, data)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(field(packet, "id"))
    .bind(field(packet, "type"))
    .bind(field(&packet["from"], "kind"))
    .bind(packet["from"]["agent_id"].as_str())
    .bind(field(&packet["to"], "kind"))
    .bind(packet["to"]["agent_id"].as_str())
    .bind(field(packet, "goal_id"))
    .bind(field(packet, "space_id"))
    .bind(field(packet, "status"))
    .bind(field(packet, "created_at"))
    .bind(field(packet, "updated_at"))
    .bind(packet.to_string())
    .execute(&mut *tx)
    .await?;
    emit_packet(tx, packet, "packet.created").await
}

async fn load_packet(db: &mut SqliteConnection, id: &str) -> Result<Value> {
    let raw: String = sqlx::query_scalar("SELECT data FROM packets WHERE id = ?")
        .bind(id)
        .fetch_optional(&mut *db)
        .await?
        .ok_or_else(Error::not_found)?;
    store::parse(&raw)
}

pub(crate) async fn update_packet(
    tx: &mut SqliteConnection,
    id: &str,
    status: &str,
    change: impl FnOnce(&mut Value),
) -> Result<Value> {
    let mut packet = load_packet(tx, id).await?;
    let prev = field(&packet, "status").to_owned();
    packet["status"] = json!(status);
    packet["updated_at"] = json!(store::now());
    change(&mut packet);
    sqlx::query("UPDATE packets SET status = ?, updated_at = ?, data = ? WHERE id = ?")
        .bind(status)
        .bind(field(&packet, "updated_at"))
        .bind(packet.to_string())
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if prev != status || packet.get("answer").is_some() {
        emit_packet(tx, &packet, "packet.updated").await?;
    }
    Ok(packet)
}

fn agent_allowed(space: &Value, agent: &Value) -> bool {
    space["agent_ids"]
        .as_array()
        .is_some_and(|ids| ids.contains(&agent["id"]))
}

fn can_delegate(agent: &Value, goal: &Value) -> bool {
    agent["can_delegate"]
        .as_bool()
        .unwrap_or_else(|| agent["id"] == goal["proposed_by"])
}

fn can_receive(agent: &Value) -> bool {
    agent["can_receive"].as_bool().unwrap_or(true)
}

async fn resolve_agent_in_space(
    db: &mut SqliteConnection,
    space: &Value,
    name_or_id: &str,
) -> Result<Value> {
    let target = name_or_id.trim();
    if target.is_empty() {
        return Err(Error::invalid("Recipient agent is required"));
    }
    let roster = store::list(db, "agent", None).await?;
    let agent = roster
        .into_iter()
        .find(|a| field(a, "id") == target || field(a, "name").eq_ignore_ascii_case(target))
        .ok_or_else(|| {
            Error::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "outside_space",
                format!("Agent {target:?} is not in this space"),
            )
        })?;
    if !agent_allowed(space, &agent) {
        return Err(Error::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "outside_space",
            format!("Agent {target:?} is not allowed in this space"),
        ));
    }
    Ok(agent)
}

async fn resolve_edit_source(
    tx: &mut SqliteConnection,
    goal: &Value,
    space_id: &str,
    preferred: Option<&str>,
) -> Result<String> {
    if let Some(cand_src) = goal["candidate"]["source_id"]
        .as_str()
        .filter(|s| !s.is_empty())
    {
        if let Some(pref) = preferred.filter(|s| !s.is_empty())
            && pref != cand_src
        {
            return Err(Error::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "plan_invalid",
                "Edit issues may only modify the goal's candidate repository",
            ));
        }
        return Ok(cand_src.to_owned());
    }
    let repos: Vec<Value> = store::list(tx, "source", Some(space_id))
        .await?
        .into_iter()
        .filter(|s| s["kind"] == "repo")
        .collect();
    if let Some(pref) = preferred.filter(|s| !s.is_empty()) {
        if let Some(repo) = repos.iter().find(|r| field(r, "id") == pref) {
            return Ok(field(repo, "id").to_owned());
        }
        return Err(Error::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "outside_space",
            "Source is not a repository in this space",
        ));
    }
    if repos.len() == 1 {
        return Ok(field(&repos[0], "id").to_owned());
    }
    Err(Error::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "plan_invalid",
        "An edit issue requires a single repository source in the space",
    ))
}

fn validate_token_budget(args: &Value) -> Result<Option<i64>> {
    match args.get("token_budget") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => {
            let n = value
                .as_i64()
                .filter(|&n| (1..=10_000_000).contains(&n))
                .ok_or_else(|| Error::invalid("token_budget must be between 1 and 10000000"))?;
            Ok(Some(n))
        }
    }
}

fn new_packet(
    kind: &str,
    from: Value,
    to: Value,
    goal_id: &str,
    space_id: &str,
    summary: &str,
    token_budget: Option<i64>,
) -> Value {
    let now = store::now();
    json!({
        "id": store::id("pkt"),
        "type": kind,
        "from": from,
        "to": to,
        "goal_id": goal_id,
        "space_id": space_id,
        "summary": summary,
        "token_budget": token_budget,
        "status": "delivered",
        "created_at": now,
        "updated_at": now,
    })
}

/// Validates every note_id before any write: must exist, be `saved`, and lie in an allowed scope.
async fn load_syncable_notes(
    tx: &mut SqliteConnection,
    note_ids: &[String],
    allowed_scopes: &[String],
) -> Result<Vec<Value>> {
    if note_ids.is_empty() {
        return Err(Error::invalid("input.note_ids must be a non-empty array"));
    }
    let mut notes = Vec::with_capacity(note_ids.len());
    for nid in note_ids {
        let (note, _) = store::get(tx, "memory", nid).await?;
        if note["state"] != "saved" {
            return Err(Error::new(
                StatusCode::FORBIDDEN,
                "forbidden",
                format!("Memory note {nid} is not in saved state"),
            ));
        }
        let scope_key = field(&note, "scope_key");
        if !allowed_scopes.iter().any(|s| s == scope_key) {
            return Err(Error::new(
                StatusCode::FORBIDDEN,
                "forbidden",
                format!("Memory note {nid} is outside the sender's visible scope"),
            ));
        }
        notes.push(note);
    }
    Ok(notes)
}

async fn list_packets(req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let space_id = http::query(&req, "space_id");
    let goal_id = http::query(&req, "goal_id");
    let agent_id = http::query(&req, "agent_id");
    let kind = http::query(&req, "type");
    let status = http::query(&req, "status");
    let limit = http::query(&req, "limit")
        .map(|v| {
            v.parse::<i64>()
                .map_err(|_| Error::invalid("Invalid limit"))
        })
        .transpose()?
        .unwrap_or(50);
    if !(1..=200).contains(&limit) {
        return Err(Error::invalid("limit must be between 1 and 200"));
    }
    let cursor = http::query(&req, "cursor")
        .map(|v| {
            v.parse::<i64>()
                .map_err(|_| Error::invalid("Invalid cursor"))
        })
        .transpose()?;
    if let Some(ref t) = kind
        && !PACKET_TYPES.contains(&t.as_str())
    {
        return Err(Error::invalid("Unknown packet type"));
    }
    if let Some(ref s) = status
        && !matches!(s.as_str(), "delivered" | "awaiting" | "completed")
    {
        return Err(Error::invalid("Unknown packet status"));
    }

    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT seq, data FROM packets
         WHERE (? IS NULL OR space_id = ?)
           AND (? IS NULL OR goal_id = ?)
           AND (? IS NULL OR from_agent_id = ? OR to_agent_id = ?)
           AND (? IS NULL OR type = ?)
           AND (? IS NULL OR status = ?)
           AND (? IS NULL OR seq < ?)
         ORDER BY seq DESC
         LIMIT ?",
    )
    .bind(&space_id)
    .bind(&space_id)
    .bind(&goal_id)
    .bind(&goal_id)
    .bind(&agent_id)
    .bind(&agent_id)
    .bind(&agent_id)
    .bind(&kind)
    .bind(&kind)
    .bind(&status)
    .bind(&status)
    .bind(cursor)
    .bind(cursor)
    .bind(limit + 1)
    .fetch_all(&mut *tx)
    .await?;

    let has_more = rows.len() as i64 > limit;
    let take_count = if has_more { limit as usize } else { rows.len() };
    let next_cursor = if has_more {
        rows.get(take_count.saturating_sub(1))
            .map(|(s, _)| s.to_string())
    } else {
        None
    };
    let mut items = Vec::with_capacity(take_count);
    for (_, raw) in rows.into_iter().take(take_count) {
        items.push(store::parse(&raw)?);
    }
    Ok(snapshot(
        json!({"items": items, "next_cursor": next_cursor}),
        seq,
        None,
    ))
}

async fn get_packet(Params(id): Params<String>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let packet = load_packet(&mut tx, &id).await?;
    Ok(snapshot(packet, seq, None))
}

async fn dispatch_packet(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let input = http::body(&req)?;
    let kind = http::required(&input, "type", 32)?;
    if !PACKET_TYPES.contains(&kind) {
        return Err(Error::invalid("Unknown packet type"));
    }
    let to_agent = http::required(&input, "to_agent_id", 64)?;
    let goal_id = http::required(&input, "goal_id", 64)?;
    let summary = http::required(&input, "summary", 4000)?;
    let token_budget = validate_token_budget(&input)?;
    let extra = input.get("input").cloned().unwrap_or_else(|| json!({}));

    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (goal, _) = store::get(&mut tx, "goal", goal_id).await?;
    let space_id = field(&goal, "space_id").to_owned();
    let (space, _) = workspace::get_space(&mut tx, &space_id).await?;
    let recipient = resolve_agent_in_space(&mut tx, &space, to_agent).await?;
    if !can_receive(&recipient) {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "The recipient agent does not accept packets",
        ));
    }
    let recipient_id = field(&recipient, "id").to_owned();
    let mut packet = new_packet(
        kind,
        json!({"kind": "human"}),
        json!({"kind": "agent", "agent_id": recipient_id}),
        goal_id,
        &space_id,
        summary,
        token_budget,
    );
    let packet_id = field(&packet, "id").to_owned();
    let mut spawn_goal = false;
    let mut index_notes = vec![];

    match kind {
        "MEMORY_SYNC" => {
            let note_ids: Vec<String> = extra["note_ids"]
                .as_array()
                .ok_or_else(|| Error::invalid("input.note_ids must be a non-empty array"))?
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect();
            let target_scope = match field(&extra, "scope") {
                "space" => format!("space:{space_id}"),
                "agent" | "" => format!("agent:{recipient_id}"),
                _ => return Err(Error::invalid("input.scope must be agent or space")),
            };
            let allowed = vec![
                "user".to_owned(),
                format!("space:{space_id}"),
                format!("agent:{recipient_id}"),
            ];
            let notes = load_syncable_notes(&mut tx, &note_ids, &allowed).await?;
            insert_packet(&mut tx, &packet).await?;
            update_packet(&mut tx, &packet_id, "awaiting", |_| {}).await?;
            for note in &notes {
                let saved = memory::insert(
                    &mut tx,
                    &memory::Input {
                        scope_key: &target_scope,
                        title: field(note, "title"),
                        body: field(note, "body"),
                        by: "you",
                        pinned: note["pinned"] == true,
                        goal: None,
                        source: None,
                        evidence: None,
                        review: false,
                    },
                )
                .await?;
                index_notes.push(field(&saved, "id").to_owned());
            }
            packet = update_packet(&mut tx, &packet_id, "completed", |p| {
                p["completed_by"] = json!("you");
            })
            .await?;
        }
        "DELEGATE" | "REVIEW_REQUEST" | "CHANGE_REQUEST" | "ESCALATE_APPROVAL" => {
            goal::editable(&goal)?;
            if kind == "REVIEW_REQUEST" && field(&recipient, "engine_id") == "eng_pi" {
                return Err(Error::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "engine_unsupported",
                    "Recipient runs on an engine without MCP over HTTP and cannot review",
                ));
            }
            let issue_kind = match kind {
                "REVIEW_REQUEST" => "review",
                "CHANGE_REQUEST" => "edit",
                "ESCALATE_APPROVAL" => "read",
                _ => match field(&extra, "kind") {
                    "edit" => "edit",
                    "read" | "" => "read",
                    _ => return Err(Error::invalid("kind must be edit or read")),
                },
            };
            let source_id = if issue_kind == "edit" {
                json!(
                    resolve_edit_source(&mut tx, &goal, &space_id, extra["source_id"].as_str())
                        .await?
                )
            } else {
                goal["candidate"]["source_id"].clone()
            };
            let title = match field(&extra, "title") {
                "" => summary.chars().take(120).collect::<String>(),
                t => t.to_owned(),
            };
            let brief = match field(&extra, "brief") {
                "" => summary.to_owned(),
                b => b.to_owned(),
            };
            let issue = goal::add_issue_in(
                &mut tx,
                &goal,
                json!({
                    "key": store::id("pktkey"),
                    "agent_id": recipient_id,
                    "kind": issue_kind,
                    "source_id": source_id,
                    "title": title,
                    "brief": brief,
                    "wake_reason": "packet",
                    "packet_id": packet_id,
                    "token_budget": token_budget,
                }),
            )
            .await?;
            packet["issue_id"] = issue["id"].clone();
            insert_packet(&mut tx, &packet).await?;
            if goal["status"] == "review" {
                let before = goal.clone();
                let mut reopened = goal.clone();
                reopened["status"] = json!("running");
                goal::drive_state(&mut reopened, Some("working"), None);
                store::save(&mut tx, &reopened).await?;
                goal::emit_changes(&mut tx, &before, &reopened).await?;
            }
            spawn_goal = true;
        }
        _ => unreachable!(),
    }

    tx.commit().await?;
    hub::notify(&daemon);
    for note_id in index_notes {
        memory::index(&daemon.embedder, &note_id).await;
    }
    if spawn_goal {
        goal::spawn(Arc::from(daemon.clone()), goal_id.to_owned());
    }
    Ok(json_response(StatusCode::CREATED, packet))
}

async fn complete_packet(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let body_val = match req.json::<Value>() {
        Ok(Value::Object(map)) => Value::Object(map),
        Ok(_) => return Err(Error::invalid("Expected a JSON object")),
        Err(_) => json!({}),
    };
    let answer = match body_val.get("answer") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return Err(Error::invalid("answer must not be empty"));
            }
            Some(trimmed.to_owned())
        }
        Some(_) => return Err(Error::invalid("answer must be a string")),
    };

    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let current = load_packet(&mut tx, &id).await?;
    if current["to"]["kind"] != "human" {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Only packets addressed to the human may be completed via this endpoint",
        ));
    }
    if current["status"] == "completed" {
        return Err(Error::conflict("Packet is already completed"));
    }
    let goal_id = field(&current, "goal_id").to_owned();
    let is_escalation = current["type"] == "ESCALATE_APPROVAL";
    if is_escalation && answer.is_none() {
        return Err(Error::invalid(
            "answer is required to complete an ESCALATE_APPROVAL packet",
        ));
    }
    let chain_id = field(&current, "chain_id").to_owned();
    let escalates_issue = field(&current, "escalates_issue_id").to_owned();

    let updated = update_packet(&mut tx, &id, "completed", |p| {
        if let Some(ref ans) = answer {
            p["answer"] = json!(ans);
        }
        p["completed_by"] = json!("you");
    })
    .await?;

    let mut spawn_goal = false;
    if is_escalation {
        complete_escalation_chain(
            &mut tx,
            &goal_id,
            &chain_id,
            &escalates_issue,
            answer.as_deref(),
            "you",
            Some(&id),
        )
        .await?;
        if let Ok((before, _)) = store::get(&mut tx, "goal", &goal_id).await
            && before["status"] == "running"
        {
            if before["phase"] == "blocked" {
                let mut after = before.clone();
                goal::drive_state(&mut after, Some("working"), None);
                store::save(&mut tx, &after).await?;
                goal::emit_changes(&mut tx, &before, &after).await?;
            }
            spawn_goal = true;
        }
    }

    tx.commit().await?;
    hub::notify(&daemon);
    if spawn_goal {
        goal::spawn(Arc::from(daemon.clone()), goal_id);
    }
    Ok(json_response(StatusCode::OK, updated))
}

pub(crate) async fn complete_escalation_chain(
    tx: &mut SqliteConnection,
    goal_id: &str,
    chain_id: &str,
    root_issue_id: &str,
    answer: Option<&str>,
    completed_by: &str,
    already_completed_packet: Option<&str>,
) -> Result<()> {
    if !chain_id.is_empty() || !root_issue_id.is_empty() {
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT id, data FROM packets WHERE goal_id = ? AND type = 'ESCALATE_APPROVAL' AND status != 'completed'",
        )
        .bind(goal_id)
        .fetch_all(&mut *tx)
        .await?;
        for (pid, raw) in rows {
            if already_completed_packet == Some(pid.as_str()) {
                continue;
            }
            let pkt = store::parse(&raw)?;
            let matches_chain = !chain_id.is_empty() && field(&pkt, "chain_id") == chain_id;
            let matches_root = chain_id.is_empty()
                && !root_issue_id.is_empty()
                && field(&pkt, "escalates_issue_id") == root_issue_id;
            if matches_chain || matches_root {
                update_packet(tx, &pid, "completed", |p| {
                    if let Some(ans) = answer {
                        p["answer"] = json!(ans);
                    }
                    p["completed_by"] = json!(completed_by);
                })
                .await?;
            }
        }
    }

    if root_issue_id.is_empty() {
        return Ok(());
    }

    let issues = goal::issues_of(tx, goal_id).await?;
    for issue in &issues {
        let same_chain = (!chain_id.is_empty() && field(issue, "chain_id") == chain_id)
            || (chain_id.is_empty() && field(issue, "escalates") == root_issue_id);
        if same_chain
            && field(issue, "id") != root_issue_id
            && matches!(field(issue, "status"), "blocked" | "todo")
        {
            let _ = goal::set_issue_in(tx, field(issue, "id"), "cancelled", |_| {}).await;
        }
    }

    if let Ok((mut root, _)) = store::get(tx, "issue", root_issue_id).await {
        if root["status"] == "blocked" {
            let label = if completed_by == "you" {
                "Answer"
            } else {
                "Lead"
            };
            goal::set_issue_in(tx, root_issue_id, "todo", |issue| {
                if let Some(ans) = answer {
                    let brief = format!("{}\n\n{label}: {ans}", field(issue, "brief"));
                    issue["brief"] = json!(brief);
                }
                issue["reason"] = Value::Null;
                issue["report"] = Value::Null;
                issue["wake_reason"] = json!("answered");
                issue["escalation"] = Value::Null;
                issue["human_packet_id"] = Value::Null;
                issue["escalation_requested"] = Value::Null;
                issue["pending_answer"] = Value::Null;
            })
            .await?;
        } else if matches!(field(&root, "status"), "in_progress" | "in_review")
            && let Some(ans) = answer
        {
            // Fast answer arrived while root issue is still running; drive.rs will consume it on turn end.
            root["pending_answer"] = json!(ans);
            store::save(tx, &root).await?;
        }
    }
    Ok(())
}

pub(crate) async fn complete_from_issue_retry(
    tx: &mut SqliteConnection,
    issue: &Value,
    answer: Option<&str>,
) -> Result<bool> {
    let root_id = field(issue, "escalates");
    if root_id.is_empty() {
        return Ok(false);
    }
    let goal_id = field(issue, "goal_id");
    let chain_id = field(issue, "chain_id");
    complete_escalation_chain(tx, goal_id, chain_id, root_id, answer, "you", None).await?;
    Ok(true)
}

async fn issue_create(daemon: &Arc<Daemon>, scope: &Scope, args: &Value) -> Result<Value> {
    if scope.chat.kind != Kind::Issue {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "issue_create is only available inside an issue",
        ));
    }
    let title = http::required(args, "title", 200)?;
    let assignee = http::required(args, "assignee", 64)?;
    let brief = field(args, "brief");
    let kind = match field(args, "kind") {
        "" => "read",
        k @ ("edit" | "read") => k,
        _ => return Err(Error::invalid("kind must be edit or read")),
    };
    let delegate_args = json!({
        "type": "DELEGATE",
        "to": assignee,
        "goal_id": scope.chat.data["goal_id"],
        "summary": title,
        "input": {
            "title": title,
            "brief": brief,
            "kind": kind,
        }
    });
    a2a_send(daemon, scope, &delegate_args).await
}

async fn a2a_send(daemon: &Arc<Daemon>, scope: &Scope, args: &Value) -> Result<Value> {
    let kind = http::required(args, "type", 32)?;
    if !PACKET_TYPES.contains(&kind) {
        return Err(Error::invalid("Unknown packet type"));
    }
    let summary = http::required(args, "summary", 4000)?;
    let token_budget = validate_token_budget(args)?;
    let supplied_goal = field(args, "goal_id").trim();
    let goal_id = if scope.chat.kind == Kind::Issue {
        let active_goal = field(&scope.chat.data, "goal_id");
        if !supplied_goal.is_empty() && supplied_goal != active_goal {
            return Err(Error::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "outside_space",
                "goal_id must match the active issue's goal",
            ));
        }
        active_goal.to_owned()
    } else {
        supplied_goal.to_owned()
    };
    if goal_id.is_empty() {
        return Err(Error::invalid("goal_id is required"));
    }
    let input = args.get("input").cloned().unwrap_or_else(|| json!({}));

    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (goal, _) = store::get(&mut tx, "goal", &goal_id).await?;
    let space_id = field(&goal, "space_id").to_owned();
    let (space, _) = workspace::get_space(&mut tx, &space_id).await?;
    let (caller, _) = store::get(&mut tx, "agent", &scope.agent).await?;
    if !agent_allowed(&space, &caller) {
        return Err(Error::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "outside_space",
            "Sender is not allowed in this space",
        ));
    }

    if kind == "ESCALATE_APPROVAL" {
        return handle_escalate_send(
            daemon,
            tx,
            scope,
            &goal,
            &space,
            &caller,
            summary,
            token_budget,
            &input,
        )
        .await;
    }

    let to_raw = http::required(args, "to", 64)?;
    if to_raw.eq_ignore_ascii_case("human") {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Only ESCALATE_APPROVAL may be addressed to human",
        ));
    }
    let recipient = resolve_agent_in_space(&mut tx, &space, to_raw).await?;
    if recipient["id"] == caller["id"] {
        return Err(Error::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "self_assign",
            "An agent cannot send a packet to itself",
        ));
    }
    if !can_receive(&recipient) {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "The recipient agent does not accept packets",
        ));
    }
    let recipient_id = field(&recipient, "id").to_owned();

    let mut packet = new_packet(
        kind,
        json!({"kind": "agent", "agent_id": scope.agent}),
        json!({"kind": "agent", "agent_id": recipient_id}),
        &goal_id,
        &space_id,
        summary,
        token_budget,
    );
    let packet_id = field(&packet, "id").to_owned();

    match kind {
        "DELEGATE" => {
            if scope.chat.kind != Kind::Issue {
                return Err(Error::new(
                    StatusCode::FORBIDDEN,
                    "forbidden",
                    "DELEGATE is only available inside an issue",
                ));
            }
            let (mut current_issue, _) = store::get(&mut tx, "issue", scope.chat.id()).await?;
            if field(&current_issue, "goal_id") != goal_id
                || field(&current_issue, "agent_id") != scope.agent
            {
                return Err(Error::new(
                    StatusCode::FORBIDDEN,
                    "forbidden",
                    "Active issue does not match caller and goal",
                ));
            }
            if !matches!(field(&current_issue, "status"), "in_progress" | "in_review") {
                return Err(Error::conflict("The issue is not running"));
            }
            if goal["status"] != "running" || goal::limit_reached(&goal).is_some() {
                return Err(Error::new(
                    StatusCode::CONFLICT,
                    "limit_reached",
                    "The goal is not running or reached its limit",
                ));
            }
            if current_issue["parent_id"].is_string() {
                return Err(Error::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "depth_exceeded",
                    "A sub-issue cannot delegate further (depth <= 2)",
                ));
            }
            if !can_delegate(&caller, &goal) {
                return Err(Error::new(
                    StatusCode::FORBIDDEN,
                    "forbidden",
                    "This agent cannot delegate",
                ));
            }
            let title = match field(&input, "title") {
                "" => summary.chars().take(200).collect::<String>(),
                t => t.to_owned(),
            };
            let brief = match field(&input, "brief") {
                "" => summary.to_owned(),
                b => b.to_owned(),
            };
            let sub_kind = match field(&input, "kind") {
                "" => "read",
                k @ ("edit" | "read") => k,
                _ => return Err(Error::invalid("kind must be edit or read")),
            };
            let source_id = if sub_kind == "edit" {
                json!(
                    resolve_edit_source(
                        &mut tx,
                        &goal,
                        &space_id,
                        current_issue["source_id"].as_str(),
                    )
                    .await?
                )
            } else {
                current_issue["source_id"].clone()
            };
            let key = store::id("sub");
            let sub_issue = goal::add_issue_in(
                &mut tx,
                &goal,
                json!({
                    "key": key,
                    "agent_id": recipient_id,
                    "kind": sub_kind,
                    "source_id": source_id,
                    "parent_id": current_issue["id"],
                    "title": title,
                    "brief": brief,
                    "wake_reason": "packet",
                    "packet_id": packet_id,
                    "token_budget": token_budget,
                }),
            )
            .await?;
            let sub_key = field(&sub_issue, "key").to_owned();
            let sub_id = field(&sub_issue, "id").to_owned();
            if let Some(blocked) = current_issue["blocked_by"].as_array_mut() {
                blocked.push(json!(sub_key));
            } else {
                current_issue["blocked_by"] = json!([sub_key]);
            }
            store::save(&mut tx, &current_issue).await?;
            packet["issue_id"] = json!(sub_id);
            insert_packet(&mut tx, &packet).await?;
            tx.commit().await?;
            hub::notify(daemon);
            goal::spawn(daemon.clone(), goal_id);
            Ok(json!({
                "packet_id": packet_id,
                "issue_id": sub_id,
                "status": "delivered",
            }))
        }
        "REVIEW_REQUEST" => {
            if field(&recipient, "engine_id") == "eng_pi" {
                return Err(Error::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "engine_unsupported",
                    "Recipient runs on an engine without MCP over HTTP and cannot review",
                ));
            }
            goal::editable(&goal)?;
            let target_issue_id = http::required(&input, "issue_id", 64)?;
            let (edit_issue, _) = store::get(&mut tx, "issue", target_issue_id).await?;
            if field(&edit_issue, "goal_id") != goal_id {
                return Err(Error::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "outside_space",
                    "issue_id does not belong to this goal",
                ));
            }
            if edit_issue["kind"] != "edit" || field(&edit_issue, "agent_id") != scope.agent {
                return Err(Error::new(
                    StatusCode::FORBIDDEN,
                    "forbidden",
                    "Only the assignee of that edit issue may send REVIEW_REQUEST",
                ));
            }
            let blocked_by = if edit_issue["status"] == "done" {
                json!([])
            } else {
                json!([edit_issue["key"]])
            };
            let review_issue = goal::add_issue_in(
                &mut tx,
                &goal,
                json!({
                    "key": store::id("rev"),
                    "agent_id": recipient_id,
                    "kind": "review",
                    "source_id": edit_issue["source_id"],
                    "review_for": target_issue_id,
                    "title": format!("Review: {}", field(&edit_issue, "title")),
                    "brief": summary,
                    "blocked_by": blocked_by,
                    "wake_reason": "packet",
                    "packet_id": packet_id,
                    "token_budget": token_budget,
                }),
            )
            .await?;
            let review_id = field(&review_issue, "id").to_owned();
            packet["issue_id"] = json!(review_id);
            insert_packet(&mut tx, &packet).await?;
            tx.commit().await?;
            hub::notify(daemon);
            goal::spawn(daemon.clone(), goal_id);
            Ok(json!({
                "packet_id": packet_id,
                "issue_id": review_id,
                "status": "delivered",
            }))
        }
        "CHANGE_REQUEST" => {
            goal::editable(&goal)?;
            let note_id = http::required(&input, "note_id", 64)?;
            let all_issues = goal::issues_of(&mut tx, &goal_id).await?;
            let (review_issue, note) = all_issues
                .iter()
                .find_map(|issue| {
                    issue["review_notes"]
                        .as_array()?
                        .iter()
                        .find(|n| n["id"] == note_id)
                        .map(|n| (issue.clone(), n.clone()))
                })
                .ok_or_else(Error::not_found)?;
            if review_issue["kind"] != "review" || field(&review_issue, "agent_id") != scope.agent {
                return Err(Error::new(
                    StatusCode::FORBIDDEN,
                    "forbidden",
                    "Only the reviewer of the review issue that note belongs to may send CHANGE_REQUEST",
                ));
            }
            // Derive the edit assignee from review_for (or last_editor for goal-wide reviews).
            let expected_editor = review_issue["review_for"]
                .as_str()
                .and_then(|eid| {
                    all_issues
                        .iter()
                        .find(|i| field(i, "id") == eid)
                        .map(|i| field(i, "agent_id").to_owned())
                })
                .or_else(|| {
                    let mut goal_with_issues = goal.clone();
                    goal_with_issues["issues"] = json!(all_issues);
                    goal::last_editor(&goal_with_issues)
                })
                .ok_or_else(|| {
                    Error::new(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "plan_invalid",
                        "No edit assignee found for this review note",
                    )
                })?;
            if recipient_id != expected_editor {
                return Err(Error::new(
                    StatusCode::FORBIDDEN,
                    "forbidden",
                    "CHANGE_REQUEST must be addressed to the edit assignee",
                ));
            }
            let source_id = resolve_edit_source(
                &mut tx,
                &goal,
                &space_id,
                review_issue["source_id"].as_str(),
            )
            .await?;
            let blocked_by = if review_issue["status"] == "done" {
                json!([])
            } else {
                json!([review_issue["key"]])
            };
            let note_ref = if field(&note, "file").is_empty() {
                field(&note, "text").to_owned()
            } else {
                format!(
                    "{}:{} {}",
                    field(&note, "file"),
                    note["line"],
                    field(&note, "text")
                )
            };
            let fix_issue = goal::add_issue_in(
                &mut tx,
                &goal,
                json!({
                    "key": store::id("fix"),
                    "agent_id": expected_editor,
                    "kind": "edit",
                    "source_id": source_id,
                    "title": format!("Fix: {}", field(&note, "text").chars().take(80).collect::<String>()),
                    "brief": format!("{summary}\n\nReview note: {note_ref}"),
                    "blocked_by": blocked_by,
                    "wake_reason": "packet",
                    "packet_id": packet_id,
                    "token_budget": token_budget,
                }),
            )
            .await?;
            let fix_id = field(&fix_issue, "id").to_owned();
            for mut check in store::list(&mut tx, "check", Some(&goal_id)).await? {
                if check["state"] == "passed" || check["state"] == "failed" {
                    check["state"] = json!("pending");
                    check["candidate_sha"] = Value::Null;
                    store::save(&mut tx, &check).await?;
                }
            }
            packet["issue_id"] = json!(fix_id);
            insert_packet(&mut tx, &packet).await?;
            tx.commit().await?;
            hub::notify(daemon);
            goal::spawn(daemon.clone(), goal_id);
            Ok(json!({
                "packet_id": packet_id,
                "issue_id": fix_id,
                "status": "delivered",
            }))
        }
        "MEMORY_SYNC" => {
            if !memory::memory_on(&mut tx, &scope.agent).await {
                return Err(Error::new(
                    StatusCode::FORBIDDEN,
                    "forbidden",
                    "Memory is disabled for this agent",
                ));
            }
            let note_ids: Vec<String> = input["note_ids"]
                .as_array()
                .ok_or_else(|| Error::invalid("input.note_ids must be a non-empty array"))?
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect();
            let target_scope = match field(&input, "scope") {
                "agent" => format!("agent:{recipient_id}"),
                "space" => format!("space:{space_id}"),
                _ => return Err(Error::invalid("input.scope must be agent or space")),
            };
            if scope.chat.space() != space_id {
                return Err(Error::new(
                    StatusCode::FORBIDDEN,
                    "forbidden",
                    "Memory sync requires the current space",
                ));
            }
            let mut allowed = vec!["user".to_owned(), format!("space:{space_id}")];
            if target_scope.starts_with("space:") {
                allowed.push(format!("agent:{}", scope.agent));
            }
            let notes = load_syncable_notes(&mut tx, &note_ids, &allowed).await?;
            insert_packet(&mut tx, &packet).await?;
            update_packet(&mut tx, &packet_id, "awaiting", |_| {}).await?;
            let by = format!("agent:{}", scope.agent);
            let mut created_notes = Vec::with_capacity(notes.len());
            let turn = daemon.turns.memory(scope.chat.id(), &scope.agent);
            for note in &notes {
                let shared = target_scope.starts_with("space:");
                let goal = if shared {
                    memory::current_goal(&mut tx, &goal_id).await?
                } else {
                    None
                };
                let saved = memory::insert(
                    &mut tx,
                    &memory::Input {
                        scope_key: &target_scope,
                        title: field(note, "title"),
                        body: field(note, "body"),
                        by: &by,
                        pinned: note["pinned"] == true,
                        goal,
                        source: turn.as_deref().map(|turn| memory::source(scope, turn)),
                        evidence: shared.then(|| json!({"kind":"unverified","reference":format!("Memory note {}", field(note, "id"))})),
                        review: shared,
                    },
                )
                .await?;
                created_notes.push(field(&saved, "id").to_owned());
            }
            update_packet(&mut tx, &packet_id, "completed", |p| {
                p["completed_by"] = json!(by);
            })
            .await?;
            tx.commit().await?;
            hub::notify(daemon);
            for note_id in &created_notes {
                memory::index(&daemon.embedder, note_id).await;
            }
            Ok(json!({
                "packet_id": packet_id,
                "status": "completed",
                "note_ids": created_notes,
            }))
        }
        _ => unreachable!(),
    }
}

enum EscalationOutcome {
    ToAgent {
        packet_id: String,
        issue_id: String,
        to_agent_id: String,
    },
    ToHuman {
        packet_id: String,
    },
}

/// Unified transactional one-hop escalation along `reports_to` with per-chain & visited-hop guards.
#[allow(clippy::too_many_arguments)]
async fn escalate_one_hop(
    tx: &mut SqliteConnection,
    goal: &Value,
    space: &Value,
    caller: &Value,
    current_issue: Option<Value>,
    question: &str,
    token_budget: Option<i64>,
    block_goal_on_human: bool,
) -> Result<EscalationOutcome> {
    let goal_id = field(goal, "id").to_owned();
    let space_id = field(goal, "space_id").to_owned();
    let caller_id = field(caller, "id").to_owned();
    let all_issues = goal::issues_of(tx, &goal_id).await?;

    let root_issue_id = current_issue
        .as_ref()
        .map(|i| match field(i, "escalates") {
            "" => field(i, "id").to_owned(),
            root => root.to_owned(),
        })
        .unwrap_or_default();

    let chain_id = current_issue
        .as_ref()
        .and_then(|i| i["chain_id"].as_str().filter(|s| !s.is_empty()))
        .map(str::to_owned)
        .unwrap_or_else(|| store::id("chn"));

    // Idempotent guard: if this issue already spawned an active escalation issue or human packet, return it.
    if let Some(ref cur) = current_issue {
        if let Some(esc_id) = cur["escalation"].as_str()
            && let Some(esc) = all_issues.iter().find(|i| field(i, "id") == esc_id)
            && matches!(field(esc, "status"), "todo" | "in_progress" | "in_review")
        {
            return Ok(EscalationOutcome::ToAgent {
                packet_id: field(esc, "packet_id").to_owned(),
                issue_id: esc_id.to_owned(),
                to_agent_id: field(esc, "agent_id").to_owned(),
            });
        }
        if let Some(hp_id) = cur["human_packet_id"].as_str() {
            return Ok(EscalationOutcome::ToHuman {
                packet_id: hp_id.to_owned(),
            });
        }
    }

    // Collect every agent already visited in this escalation chain (issues + packets).
    let mut visited = std::collections::HashSet::from([caller_id.clone()]);
    for issue in &all_issues {
        if (!chain_id.is_empty() && field(issue, "chain_id") == chain_id)
            || (!root_issue_id.is_empty()
                && (field(issue, "id") == root_issue_id
                    || field(issue, "escalates") == root_issue_id))
        {
            visited.insert(field(issue, "agent_id").to_owned());
        }
    }
    let existing_chain_pkts: Vec<String> = sqlx::query_scalar(
        "SELECT data FROM packets WHERE goal_id = ? AND type = 'ESCALATE_APPROVAL'",
    )
    .bind(&goal_id)
    .fetch_all(&mut *tx)
    .await?;
    for raw in existing_chain_pkts {
        if let Ok(pkt) = store::parse(&raw)
            && field(&pkt, "chain_id") == chain_id
        {
            if pkt["to"]["kind"] == "human" && pkt["status"] == "awaiting" {
                return Ok(EscalationOutcome::ToHuman {
                    packet_id: field(&pkt, "id").to_owned(),
                });
            }
            if let Some(aid) = pkt["from"]["agent_id"].as_str() {
                visited.insert(aid.to_owned());
            }
            if let Some(aid) = pkt["to"]["agent_id"].as_str() {
                visited.insert(aid.to_owned());
            }
        }
    }

    let reports_to = match field(caller, "reports_to") {
        "" => "human",
        r => r,
    };
    let manager = if reports_to != "human" && !visited.contains(reports_to) {
        store::get(tx, "agent", reports_to)
            .await
            .ok()
            .map(|(a, _)| a)
            .filter(|a| agent_allowed(space, a) && can_receive(a))
    } else {
        None
    };

    if let Some(mgr) = manager {
        let mgr_id = field(&mgr, "id").to_owned();
        let mut packet = new_packet(
            "ESCALATE_APPROVAL",
            json!({"kind": "agent", "agent_id": caller_id}),
            json!({"kind": "agent", "agent_id": mgr_id}),
            &goal_id,
            &space_id,
            question,
            token_budget,
        );
        let packet_id = field(&packet, "id").to_owned();
        packet["chain_id"] = json!(chain_id);
        if !root_issue_id.is_empty() {
            packet["escalates_issue_id"] = json!(root_issue_id);
        }
        let esc_title = current_issue
            .as_ref()
            .map(|i| format!("Escalation: {}", field(i, "title")))
            .unwrap_or_else(|| format!("Escalation from {}", field(caller, "name")));
        let esc_issue = goal::add_issue_in(
            tx,
            goal,
            json!({
                "key": store::id("esc"),
                "agent_id": mgr_id,
                "kind": "read",
                "chain_id": chain_id,
                "escalates": (!root_issue_id.is_empty()).then_some(&root_issue_id),
                "title": esc_title,
                "brief": format!(
                    "Escalated approval request from {}: {question}\n\nIf you can resolve it, call issue_report with status done and your answer in summary. Otherwise escalate further with a2a_send(ESCALATE_APPROVAL) or issue_report(blocked).",
                    field(caller, "name")
                ),
                "wake_reason": "packet",
                "packet_id": packet_id,
                "token_budget": token_budget,
            }),
        )
        .await?;
        let esc_id = field(&esc_issue, "id").to_owned();
        packet["issue_id"] = json!(esc_id);
        insert_packet(tx, &packet).await?;
        if let Some(mut cur) = current_issue {
            cur["chain_id"] = json!(chain_id);
            cur["escalation"] = json!(esc_id);
            cur["escalated"] = json!(true);
            cur["escalation_requested"] = json!(question);
            store::save(tx, &cur).await?;
        }
        Ok(EscalationOutcome::ToAgent {
            packet_id,
            issue_id: esc_id,
            to_agent_id: mgr_id,
        })
    } else {
        let mut packet = new_packet(
            "ESCALATE_APPROVAL",
            json!({"kind": "agent", "agent_id": caller_id}),
            json!({"kind": "human"}),
            &goal_id,
            &space_id,
            question,
            token_budget,
        );
        let packet_id = field(&packet, "id").to_owned();
        packet["chain_id"] = json!(chain_id);
        if !root_issue_id.is_empty() {
            packet["escalates_issue_id"] = json!(root_issue_id);
        }
        insert_packet(tx, &packet).await?;
        update_packet(tx, &packet_id, "awaiting", |_| {}).await?;
        if let Some(mut cur) = current_issue {
            cur["chain_id"] = json!(chain_id);
            cur["human_packet_id"] = json!(packet_id);
            cur["escalated"] = json!(true);
            cur["escalation_requested"] = json!(question);
            store::save(tx, &cur).await?;
        }
        if block_goal_on_human && goal["status"] == "running" {
            let before = goal.clone();
            let mut blocked = goal.clone();
            goal::drive_state(&mut blocked, Some("blocked"), Some(question));
            store::save(tx, &blocked).await?;
            goal::emit_changes(tx, &before, &blocked).await?;
            goal::say(
                tx,
                &blocked,
                goal::words(&format!("Needs you: {} ({question})", field(goal, "title"))),
            )
            .await?;
        }
        Ok(EscalationOutcome::ToHuman { packet_id })
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle_escalate_send(
    daemon: &Arc<Daemon>,
    mut tx: sqlx::Transaction<'_, sqlx::Sqlite>,
    scope: &Scope,
    goal: &Value,
    space: &Value,
    caller: &Value,
    summary: &str,
    token_budget: Option<i64>,
    input: &Value,
) -> Result<Value> {
    let goal_id = field(goal, "id").to_owned();
    let question = match field(input, "question").trim() {
        "" => summary.trim(),
        q => q,
    };
    if question.is_empty() {
        return Err(Error::invalid("question is required for ESCALATE_APPROVAL"));
    }

    let all_issues = goal::issues_of(&mut tx, &goal_id).await?;
    let on_goal = field(goal, "proposed_by") == scope.agent
        || all_issues
            .iter()
            .any(|i| field(i, "agent_id") == scope.agent);
    if !on_goal {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Only an agent working on this goal may escalate",
        ));
    }

    let current_issue = if scope.chat.kind == Kind::Issue {
        let (cur, _) = store::get(&mut tx, "issue", scope.chat.id()).await?;
        if field(&cur, "goal_id") != goal_id || field(&cur, "agent_id") != scope.agent {
            return Err(Error::new(
                StatusCode::FORBIDDEN,
                "forbidden",
                "Active issue does not match caller and goal",
            ));
        }
        Some(cur)
    } else {
        None
    };

    let outcome = escalate_one_hop(
        &mut tx,
        goal,
        space,
        caller,
        current_issue,
        question,
        token_budget,
        true,
    )
    .await?;
    tx.commit().await?;
    hub::notify(daemon);
    match outcome {
        EscalationOutcome::ToAgent {
            packet_id,
            issue_id,
            to_agent_id,
        } => {
            goal::spawn(daemon.clone(), goal_id);
            Ok(json!({
                "packet_id": packet_id,
                "issue_id": issue_id,
                "to": to_agent_id,
                "status": "delivered",
            }))
        }
        EscalationOutcome::ToHuman { packet_id } => Ok(json!({
            "packet_id": packet_id,
            "to": "human",
            "status": "awaiting",
        })),
    }
}

pub(crate) async fn on_issue_started(tx: &mut SqliteConnection, issue: &Value) -> Result<()> {
    let packet_id = field(issue, "packet_id");
    if packet_id.is_empty() {
        return Ok(());
    }
    if let Ok(packet) = load_packet(tx, packet_id).await
        && packet["status"] == "delivered"
    {
        update_packet(tx, packet_id, "awaiting", |_| {}).await?;
    }
    Ok(())
}

pub(crate) async fn on_issue_done(tx: &mut SqliteConnection, issue: &Value) -> Result<()> {
    let packet_id = field(issue, "packet_id");
    let escalates = field(issue, "escalates");
    let chain_id = field(issue, "chain_id");
    let summary = field(&issue["report"], "summary");
    if !packet_id.is_empty()
        && let Ok(packet) = load_packet(tx, packet_id).await
        && packet["status"] != "completed"
    {
        update_packet(tx, packet_id, "completed", |p| {
            if !escalates.is_empty() && !summary.is_empty() {
                p["answer"] = json!(summary);
            }
            p["completed_by"] = json!(format!("agent:{}", field(issue, "agent_id")));
        })
        .await?;
    }
    if !escalates.is_empty() {
        let answer = (!summary.is_empty()).then_some(summary);
        let by = format!("agent:{}", field(issue, "agent_id"));
        complete_escalation_chain(
            tx,
            field(issue, "goal_id"),
            chain_id,
            escalates,
            answer,
            &by,
            (!packet_id.is_empty()).then_some(packet_id),
        )
        .await?;
    }
    Ok(())
}

/// Handles a blocked sub-issue or escalation issue by walking `reports_to` one hop at a time.
/// Returns `Ok(true)` if an agent hop now owns it (goal should stay running, not block yet).
/// Returns `Ok(false)` if it reached the human (or cannot escalate further) so the goal blocks once.
pub(crate) async fn maybe_escalate_blocked(
    daemon: &Daemon,
    goal: &Value,
    issue: &Value,
    all: &[Value],
) -> Result<bool> {
    if issue["status"] != "blocked" {
        return Ok(false);
    }
    let is_escalation_issue = issue["escalates"].is_string();
    let is_sub_or_esc = issue["parent_id"].is_string()
        || is_escalation_issue
        || issue["escalation_requested"].is_string();
    if !is_sub_or_esc {
        return Ok(false);
    }
    if let Some(esc_id) = issue["escalation"].as_str()
        && let Some(esc) = all.iter().find(|i| field(i, "id") == esc_id)
    {
        return match field(esc, "status") {
            "todo" | "in_progress" | "in_review" => Ok(true),
            _ => Ok(false),
        };
    }
    if issue["human_packet_id"].is_string() {
        return Ok(false);
    }
    // For sub-issues, require explicit blocked report or escalation request; for escalation issues, also forward on turn failure.
    if !is_escalation_issue
        && issue["report"]["status"] != "blocked"
        && !issue["escalation_requested"].is_string()
    {
        return Ok(false);
    }
    if issue["escalated"] == true {
        return Ok(false);
    }

    let reason = match field(issue, "reason") {
        "" => match field(issue, "escalation_requested") {
            "" => "Blocked and requires escalation".to_owned(),
            q => q.to_owned(),
        },
        r => r.to_owned(),
    };

    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (space, _) = workspace::get_space(&mut tx, field(goal, "space_id")).await?;
    let (agent, _) = store::get(&mut tx, "agent", field(issue, "agent_id")).await?;
    let (stored_issue, _) = store::get(&mut tx, "issue", field(issue, "id")).await?;

    let outcome = escalate_one_hop(
        &mut tx,
        goal,
        &space,
        &agent,
        Some(stored_issue),
        &reason,
        None,
        false,
    )
    .await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(matches!(outcome, EscalationOutcome::ToAgent { .. }))
}

/// Settles any awaiting human packets when a goal closes (`done` or `discarded`).
pub(crate) async fn settle_goal_packets(tx: &mut SqliteConnection, goal_id: &str) -> Result<()> {
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM packets WHERE goal_id = ? AND to_kind = 'human' AND status = 'awaiting'",
    )
    .bind(goal_id)
    .fetch_all(&mut *tx)
    .await?;
    for id in rows {
        update_packet(tx, &id, "completed", |p| {
            p["answer"] = json!("Goal closed");
            p["completed_by"] = json!("daemon");
        })
        .await?;
    }
    Ok(())
}

pub(crate) async fn pending_human_packets(tx: &mut SqliteConnection) -> Result<Vec<Value>> {
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT p.data FROM packets p
         JOIN entities g ON g.id = p.goal_id AND g.kind = 'goal'
         WHERE p.to_kind = 'human' AND p.status = 'awaiting'
           AND json_extract(g.data, '$.status') = 'running'
         ORDER BY p.seq ASC",
    )
    .fetch_all(&mut *tx)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for raw in rows {
        let pkt = store::parse(&raw)?;
        out.push(json!({
            "id": pkt["id"],
            "kind": "packet",
            "packet_id": pkt["id"],
            "packet_type": pkt["type"],
            "goal_id": pkt["goal_id"],
            "space_id": pkt["space_id"],
            "from": pkt["from"],
            "question": pkt["summary"],
            "summary": pkt["summary"],
            "state": "pending",
            "created_at": pkt["created_at"],
        }));
    }
    Ok(out)
}

pub(crate) async fn packets_for_agent(
    db: &mut SqliteConnection,
    goal_id: &str,
    agent_id: &str,
) -> Result<Vec<Value>> {
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT data FROM packets WHERE goal_id = ? AND to_kind = 'agent' AND to_agent_id = ? ORDER BY seq ASC",
    )
    .bind(goal_id)
    .bind(agent_id)
    .fetch_all(&mut *db)
    .await?;
    rows.into_iter().map(|raw| store::parse(&raw)).collect()
}
