//! Handoffs: an agent offers work to another one; accepting starts a session for it.

use domain::chat::{ChatInfo, ChatKind};
use domain::work::handoff as rules;
use domain::{Error, Kind, Result};
use serde_json::{Value, json};

use super::goals::Read;
use super::ports::{Adapters, Desk, Harness, Node, Records, Table, Turn};
use super::{Work, open_space, publish, text};
use crate::chat::ports::{ChatStore, Neighbours};
use crate::chat::send::Refusal;
use crate::chat::sessions::{self, Draft};
use crate::chat::{Author, Part, answering, level, say};
use crate::ports::{Changes, Database, Events, Moment, Transaction};
use crate::required;
use domain::chat::{PreparedWorktree, Repo, WorktreeAsk};

/// What the offer and the work of accepting need of one transaction.
pub trait Tx: Records + ChatStore + Moment + Events<super::ports::Event> {}
impl<T: Records + ChatStore + Moment + Events<super::ports::Event>> Tx for T {}

fn kind_name(kind: ChatKind) -> &'static str {
    match kind {
        ChatKind::Session => "session",
        ChatKind::Agent => "agent",
        ChatKind::Issue => "issue",
    }
}

fn parse_kind(raw: &str) -> Result<ChatKind> {
    match raw {
        "session" => Ok(ChatKind::Session),
        "agent" => Ok(ChatKind::Agent),
        _ => Err(invalid("chat_kind must be session or agent")),
    }
}

fn invalid(detail: impl Into<String>) -> Error {
    Error::new(Kind::Validation, detail)
}

fn optional(body: &Value, keys: &[&str], limit: usize) -> Result<Option<String>> {
    for key in keys {
        if let Some(value) = body.get(*key)
            && !value.is_null()
        {
            let text = value
                .as_str()
                .ok_or_else(|| invalid(format!("{key} must be a string")))?
                .trim();
            if text.is_empty() {
                return Ok(None);
            }
            if text.chars().count() > limit {
                return Err(invalid(format!("{key} is too long")));
            }
            return Ok(Some(text.to_owned()));
        }
    }
    Ok(None)
}

pub struct Offer {
    title: String,
    brief: String,
    summary: Option<String>,
    reason: Option<String>,
    model_id: Option<String>,
    target: Value,
}

/// MCP (`agent`, `engine`) and REST (`agent_id`, `engine_id`) share this shape.
fn parse(body: &Value, mcp: bool) -> Result<Offer> {
    let agent = optional(body, &["agent_id", "agent"], 128)?;
    let engine = optional(body, &["engine_id", "engine"], 128)?;
    let new_agent = body.get("new_agent").filter(|value| !value.is_null());
    let target = match (agent, new_agent, engine) {
        (Some(agent), None, None) => json!({"agent": agent}),
        (None, Some(new), None) => {
            let engine = optional(new, &["engine_id", "engine"], 128)?
                .ok_or_else(|| invalid("new_agent.engine is required"))?;
            // The limits `validate_agent` applies at accept, so a card can never be stuck.
            json!({"new_agent": {
                "name": required(new, "name", 40)?,
                "purpose": required(new, "purpose", 80)?,
                "engine": engine,
            }})
        }
        (None, None, Some(engine)) => json!({"engine": engine}),
        _ => return Err(invalid("Pass exactly one of agent, new_agent or engine")),
    };
    let text = |key: &str| -> Result<Option<String>> {
        if mcp {
            return Ok(Some(required(body, key, 500)?.to_owned()));
        }
        optional(body, &[key], 500)
    };
    Ok(Offer {
        title: required(body, "title", 200)?.to_owned(),
        brief: required(body, "brief", 8000)?.to_owned(),
        summary: text("summary")?,
        reason: text("reason")?,
        model_id: optional(body, &["model", "model_id"], 256)?,
        target,
    })
}

fn find_engine<'a>(engines: &'a [Harness], query: &str) -> Result<&'a Harness> {
    let needle = query.trim();
    engines
        .iter()
        .find(|engine| {
            engine.id == needle
                || engine.key.eq_ignore_ascii_case(needle)
                || engine.name.eq_ignore_ascii_case(needle)
        })
        .ok_or_else(|| invalid(format!("Unknown engine: {needle}")))
}

async fn space_of(
    tx: &mut impl Records,
    chat: &ChatInfo,
    agent_id: &str,
    explicit: Option<&str>,
) -> Result<String> {
    if chat.kind != ChatKind::Agent {
        return Ok(chat.space_id.clone());
    }
    if let Some(space) = explicit {
        return Ok(space.to_owned());
    }
    if let Ok((agent, _)) = Records::get(tx, Table::Agent, agent_id).await {
        for id in agent["space_ids"].as_array().into_iter().flatten() {
            let id = id.as_str().unwrap_or_default();
            if open_space(tx, id).await.is_ok() {
                return Ok(id.to_owned());
            }
        }
    }
    Ok(String::new())
}

/// Turns names into ids, so accept acts on exactly what the card showed.
async fn resolve_target(tx: &mut impl Records, engines: &[Harness], raw: &Value) -> Result<Value> {
    if let Some(query) = raw["agent"].as_str() {
        let matches = |agent: &Value| {
            text(agent, "id") == query || text(agent, "name").eq_ignore_ascii_case(query)
        };
        let mut found = Records::list(tx, Table::Agent, None).await?;
        found.retain(matches);
        return match found.as_slice() {
            [agent] => Ok(json!({"agent_id": agent["id"]})),
            [] if Records::list(tx, Table::ArchivedAgent, None)
                .await?
                .iter()
                .any(matches) =>
            {
                Err(invalid(format!(
                    "Agent {query} is archived. Pick another agent"
                )))
            }
            [] => Err(invalid(format!(
                "Unknown agent: {query}. Use an agent name or id from the roster, or new_agent"
            ))),
            _ => Err(invalid(format!(
                "Agent name {query} is ambiguous. Pass the agent id"
            ))),
        };
    }
    if let Some(engine) = raw["engine"].as_str() {
        return Ok(json!({"engine_id": find_engine(engines, engine)?.id}));
    }
    let mut new_agent = raw["new_agent"].clone();
    let engine = &find_engine(engines, text(&new_agent, "engine"))?.id;
    new_agent.as_object_mut().map(|new| new.remove("engine"));
    new_agent["engine_id"] = json!(engine);
    Ok(json!({"new_agent": new_agent}))
}

pub struct Checked {
    space: Value,
    pub engine: Harness,
    /// None when accepting creates the agent.
    pub agent: Option<Value>,
}

/// Run at offer and again at accept, since agents and spaces change in between.
pub async fn check_target(
    tx: &mut impl Records,
    engines: &[Harness],
    space_id: &str,
    from_agent_id: &str,
    level: &str,
    target: &Value,
) -> Result<Checked> {
    if space_id.is_empty() {
        return Err(invalid(
            "This chat has no space. Add the agent to a space first",
        ));
    }
    let space = open_space(tx, space_id).await?;
    let mut agent = None;
    let engine_id = if let Some(id) = target["agent_id"].as_str() {
        let Ok((found, _)) = Records::get(tx, Table::Agent, id).await else {
            return Err(invalid("The agent is archived or gone. Pick another agent"));
        };
        let engine_id = text(&found, "engine_id").to_owned();
        agent = Some(found);
        engine_id
    } else if let Some(new) = target.get("new_agent") {
        let name = text(new, "name").to_lowercase();
        if Records::list(tx, Table::Agent, None)
            .await?
            .iter()
            .any(|other| text(other, "name").to_lowercase() == name)
        {
            return Err(Error::new(
                Kind::InvalidTransition,
                format!(
                    "An agent named {} already exists. Offer it with agent, or pick another name",
                    text(new, "name")
                ),
            ));
        }
        text(new, "engine_id").to_owned()
    } else {
        let id = text(target, "engine_id");
        agent = Records::list(tx, Table::Agent, None)
            .await?
            .into_iter()
            .find(|agent| agent["implicit_engine"] == id);
        id.to_owned()
    };
    let engine = eligible(engines, agent.as_ref(), &engine_id, from_agent_id, level)?.clone();
    Ok(Checked {
        space,
        engine,
        agent,
    })
}

/// The one eligibility rule for both offers and the lead's roster.
fn eligible<'a>(
    engines: &'a [Harness],
    agent: Option<&Value>,
    engine_id: &str,
    from_agent_id: &str,
    level: &str,
) -> Result<&'a Harness> {
    if let Some(agent) = agent {
        rules::agent(&rules::Taker {
            name: text(agent, "name"),
            is_the_sender: text(agent, "id") == from_agent_id,
            refuses_work: agent["can_receive"] == false,
            can_lead: agent["can_lead"] == true,
        })?;
    }
    let engine = engines
        .iter()
        .find(|engine| engine.id == engine_id)
        .ok_or_else(Error::not_found)?;
    rules::engine(
        &engine.name,
        engine.installed,
        level == "plan",
        engine.read_only,
    )?;
    Ok(engine)
}

/// What the card shows about the target.
pub fn display(checked: &Checked, target: &Value) -> Value {
    let new = &target["new_agent"];
    let (id, name, role, character, placement) = match &checked.agent {
        Some(agent) => {
            let member = checked.space["agent_ids"]
                .as_array()
                .is_some_and(|ids| ids.contains(&agent["id"]));
            (
                agent["id"].clone(),
                agent["name"].clone(),
                agent["role"].clone(),
                agent["character"].clone(),
                if member { "in_space" } else { "join" },
            )
        }
        None if new.is_object() => (
            Value::Null,
            new["name"].clone(),
            json!("Specialist"),
            Value::Null,
            "new",
        ),
        None => (
            Value::Null,
            json!(checked.engine.name),
            json!("lead"),
            Value::Null,
            "new",
        ),
    };
    let mut display = json!({"id":id,"name":name,"role":role,"engine_id":checked.engine.id,
        "engine_name":checked.engine.name,"placement":placement});
    if !character.is_null() {
        display["character"] = character;
    }
    display
}

/// Rows written before agent handoffs targeted an engine and ran as a goal.
fn upgrade(row: &mut Value) {
    if row.get("target").is_some() {
        return;
    }
    let status = match text(row, "issue_status") {
        "done" => json!("done"),
        "blocked" => json!("failed"),
        _ => Value::Null,
    };
    row["status"] = status;
    row["result"] = row["summary"].take();
    row["error"] = row["reason"].take();
    row["session_id"] = Value::Null;
    row["target"] = json!({"engine_id": row["engine_id"]});
    row["agent"] = json!({"id":null,"name":row["engine_name"],"role":"lead",
        "engine_id":row["engine_id"],"engine_name":row["engine_name"],"placement":"in_space"});
    if let Some(row) = row.as_object_mut() {
        for key in ["goal_id", "issue_id", "issue_status"] {
            row.remove(key);
        }
    }
}

/// A handoff as clients see it.
pub fn view(mut row: Value) -> Value {
    upgrade(&mut row);
    row.as_object_mut().map(|row| row.remove("target"));
    row
}

/// Tells a handoff to its chat, to what needs the user, and to its space.
pub async fn tell(
    tx: &mut impl Events<super::ports::Event>,
    row: &Value,
    event: &'static str,
) -> Result<()> {
    let handoff = view(row.clone());
    let mut topics = vec![
        format!(
            "{}:{}",
            text(&handoff, "chat_kind"),
            text(&handoff, "chat_external_id")
        ),
        "needs".to_owned(),
    ];
    let space_id = text(&handoff, "space_id");
    if !space_id.is_empty() {
        topics.push(format!("space:{space_id}"));
    }
    publish(tx, topics, event, &handoff).await
}

/// A handoff that still waits for the user.
pub async fn pending(tx: &mut impl Records, id: &str, action: &str) -> Result<(Value, i64)> {
    let (mut handoff, version) = Records::get(tx, Table::Handoff, id).await?;
    if handoff["state"] != "pending" {
        return Err(Error::new(
            Kind::InvalidTransition,
            format!("Only a pending handoff can be {action}"),
        ));
    }
    upgrade(&mut handoff);
    Ok((handoff, version))
}

/// The chat that the offer came from, and its access level.
pub async fn origin(tx: &mut impl Tx, handoff: &Value) -> Result<(ChatInfo, &'static str)> {
    let kind = parse_kind(text(handoff, "chat_kind"))?;
    let chat = tx.ensure(kind, text(handoff, "chat_external_id")).await?;
    let level = level(tx, &chat).await?.name();
    Ok((chat, level))
}

async fn create_offer(
    tx: &mut impl Tx,
    engines: &[Harness],
    chat: &ChatInfo,
    from_agent_id: &str,
    explicit_space: Option<&str>,
    offer: Offer,
) -> Result<Value> {
    let chat_external_id = match chat.kind {
        ChatKind::Session => chat.id.clone(),
        ChatKind::Agent => chat.agent_id.clone(),
        ChatKind::Issue => {
            return Err(Error::new(
                Kind::Forbidden,
                "Handoff is unavailable in issue sessions",
            ));
        }
    };
    let from_engine_id = Records::get(tx, Table::Agent, from_agent_id)
        .await
        .map(|(agent, _)| text(&agent, "engine_id").to_owned())
        .unwrap_or_default();
    let space_id = space_of(tx, chat, from_agent_id, explicit_space).await?;
    let level = level(tx, chat).await?.name();
    let target = resolve_target(tx, engines, &offer.target).await?;
    let checked = check_target(tx, engines, &space_id, from_agent_id, level, &target).await?;
    let agent = display(&checked, &target);
    let id = tx.new_id("hof");
    let label = match &offer.model_id {
        Some(model) => format!("{} ({model})", text(&agent, "name")),
        None => text(&agent, "name").to_owned(),
    };
    let words = format!("Handoff offer to {label}: {}", offer.title);
    let mut handoff = json!({
        "id": id,
        "chat_id": chat.id,
        "chat_kind": kind_name(chat.kind),
        "chat_external_id": chat_external_id,
        "space_id": space_id,
        "from_agent_id": from_agent_id,
        "from_engine_id": from_engine_id,
        "engine_id": checked.engine.id,
        "engine_name": checked.engine.name,
        "agent": agent,
        "target": target,
        "model_id": offer.model_id,
        "title": offer.title,
        "summary": offer.summary,
        "reason": offer.reason,
        "brief": offer.brief,
        "state": "pending",
        "status": Value::Null,
        "session_id": Value::Null,
        "result": Value::Null,
        "error": Value::Null,
        "created_at": tx.now(),
        "resolved_at": Value::Null,
    });
    // Told now, so that the user sees where it will work; without one, accepting looks again.
    if let Ok(Some(repo)) = origin_repo(tx, chat, text(&handoff, "space_id")).await {
        handoff["source_id"] = json!(repo.id);
    }
    Records::add(tx, Table::Handoff, &chat.id, &handoff).await?;
    let card = Part::Card {
        card: "handoff",
        reference: &id,
    };
    say(tx, chat, Author::System, &[Part::Text(&words), card]).await?;
    tell(tx, &handoff, "handoff.created").await?;
    Ok(handoff)
}

/// Ends a handoff's turn in its session: only the target agent's turns count, and `done` is final.
pub async fn on_turn(
    tx: &mut impl Tx,
    chat: &ChatInfo,
    id: &str,
    agent_id: &str,
    stop: &str,
    error: Option<&str>,
    reply: &str,
) -> Result<()> {
    let Ok((mut handoff, _)) = Records::get(tx, Table::Handoff, id).await else {
        return Ok(());
    };
    if handoff["agent"]["id"] != agent_id || handoff["status"] == "done" {
        return Ok(());
    }
    if stop == "completed" {
        let mut waiting = false;
        for table in [Table::Question, Table::Permission] {
            waiting |= Records::list(tx, table, Some(&chat.id))
                .await?
                .iter()
                .any(|card| card["state"] == "pending" && card["agent_id"] == agent_id);
        }
        handoff["status"] = json!(if waiting { "working" } else { "done" });
        handoff["error"] = Value::Null;
        if !waiting {
            let reply: String = reply.trim().chars().take(8000).collect();
            handoff["result"] = json!((!reply.is_empty()).then_some(reply));
        }
    } else {
        handoff["status"] = json!("failed");
        handoff["error"] = json!(error.unwrap_or("Stopped"));
    }
    Records::save(tx, &handoff).await?;
    tell(tx, &handoff, "handoff.updated").await?;
    if handoff["status"] != "done" {
        return Ok(());
    }
    let external = text(&handoff, "chat_external_id");
    let kind = parse_kind(text(&handoff, "chat_kind"))?;
    // `ensure` leaves a stray row behind for a deleted session, and refuses an archived space.
    let origin = match kind {
        ChatKind::Session => tx.find(kind, external).await.ok().flatten(),
        _ => tx.ensure(kind, external).await.ok(),
    };
    if let Some(origin) = origin {
        let mut words = format!(
            "{} finished “{}”",
            text(&handoff["agent"], "name"),
            text(&handoff, "title"),
        );
        if let Some(result) = handoff["result"].as_str() {
            words.push_str(&format!(":\n\n{result}"));
        }
        say(tx, &origin, Author::System, &[Part::Text(&words)]).await?;
    }
    Ok(())
}

/// The lead's view of who can take work. Never includes busy state: the preamble is hashed.
pub async fn roster(
    tx: &mut impl Tx,
    engines: &[Harness],
    chat: &ChatInfo,
    from_handoff: bool,
    agent_id: &str,
) -> Result<String> {
    let space_id = space_of(tx, chat, agent_id, None).await?;
    let Ok(space) = open_space(tx, &space_id).await else {
        return Ok(String::new());
    };
    let level = level(tx, chat).await?.name();
    let mut agents = Records::list(tx, Table::Agent, None).await?;
    agents.sort_by_key(|agent| {
        (
            text(agent, "name").to_lowercase(),
            text(agent, "id").to_owned(),
        )
    });
    let (mut inside, mut outside) = (vec![], vec![]);
    let name = |agent: &Value| text(agent, "name").to_lowercase();
    for agent in &agents {
        let engine_id = text(agent, "engine_id");
        let Ok(engine) = eligible(engines, Some(agent), engine_id, agent_id, level) else {
            continue;
        };
        let shared = agents.iter().filter(|a| name(a) == name(agent)).count() > 1;
        let id = if shared {
            format!(", id {}", text(agent, "id"))
        } else {
            String::new()
        };
        let line = format!(
            "- {} ({}, {}{id})\n",
            text(agent, "name"),
            text(agent, "role"),
            engine.name
        );
        let member = space["agent_ids"]
            .as_array()
            .is_some_and(|ids| ids.contains(&agent["id"]));
        if member {
            inside.push(line);
        } else {
            outside.push(line);
        }
    }
    let installed: Vec<&str> = engines
        .iter()
        .filter(|engine| eligible(engines, None, &engine.id, agent_id, level).is_ok())
        .map(|engine| engine.name.as_str())
        .collect();
    let mut words = String::from("Handoffs (`handoff` tool). Agents in this space:\n");
    words.push_str(&inside.concat());
    words.push_str("Other agents:\n");
    words.extend(outside.iter().take(20).map(String::as_str));
    if outside.len() > 20 {
        words.push_str(&format!("and {} more\n", outside.len() - 20));
    }
    words.push_str(&format!("Installed engines: {}\n", installed.join(", ")));
    words.push_str("Do small work yourself. Offer a handoff when another agent's role fits clearly better, the work can run separately, or an independent check is useful. Prefer an agent in the space, then an existing one, then a new one. Never say work was handed off before the user accepts. ");
    words.push_str(if chat.kind == ChatKind::Session && !from_handoff {
        "Splitting work among agents already in the space stays `goal_propose`; otherwise one handoff per piece.\n"
    } else {
        "Offer one handoff per piece.\n"
    });
    Ok(words)
}

/// The chat's latest handoffs, sent every turn so the lead learns how they ended.
pub async fn outcomes(tx: &mut impl Records, chat_id: &str) -> Result<String> {
    let mut rows = Records::list(tx, Table::Handoff, Some(chat_id)).await?;
    if rows.is_empty() {
        return Ok(String::new());
    }
    rows.sort_by(|a, b| text(a, "created_at").cmp(text(b, "created_at")));
    let mut words = String::from("Latest handoffs from this chat:\n");
    for mut row in rows.into_iter().rev().take(5) {
        upgrade(&mut row);
        let state = match text(&row, "state") {
            "accepted" => row["status"].as_str().unwrap_or("accepted"),
            other => other,
        };
        let detail = match state {
            "done" => text(&row, "result"),
            "failed" => text(&row, "error"),
            _ => "",
        };
        let detail: String = detail
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(500)
            .collect();
        words.push_str(&format!(
            "- “{}” to {}: {state}",
            text(&row, "title"),
            text(&row["agent"], "name")
        ));
        if !detail.is_empty() {
            words.push_str(&format!(" — {detail}"));
        }
        words.push('\n');
    }
    Ok(words)
}

impl<A: Adapters> Work<A> {
    /// An agent offers a handoff with its `handoff` tool.
    pub async fn offer(&self, chat: &ChatInfo, from: &str, args: &Value) -> Result<Value> {
        let offer = parse(args, true)?;
        let engines = self.node.engines();
        let mut tx = self.db.begin().await?;
        let handoff = create_offer(&mut tx, &engines, chat, from, None, offer).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(json!({
            "handoff_id": handoff["id"],
            "state": "pending",
            "agent": handoff["agent"]["name"],
            "engine_id": handoff["engine_id"],
            "engine_name": handoff["engine_name"],
        }))
    }

    /// The user offers a handoff from a chat.
    pub async fn create_handoff(&self, body: &Value) -> Result<Value> {
        let kind = parse_kind(required(body, "chat_kind", 32)?)?;
        let external = required(body, "chat_id", 128)?;
        let explicit = optional(body, &["space_id"], 128)?;
        let offer = parse(body, false)?;
        let engines = self.node.engines();
        let mut tx = self.db.begin().await?;
        let chat = tx.ensure(kind, external).await?;
        let lead = match kind {
            ChatKind::Session => {
                let session = Records::get(&mut tx, Table::Session, external).await?.0;
                text(&session, "lead_agent_id").to_owned()
            }
            _ => String::new(),
        };
        let from = answering(&mut tx, &chat, &lead, "")
            .await
            .ok()
            .and_then(|agents| agents.first().map(|agent| agent.id.clone()))
            .unwrap_or_default();
        let handoff =
            create_offer(&mut tx, &engines, &chat, &from, explicit.as_deref(), offer).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(view(handoff))
    }

    /// `chat` matches the chat's own id or the id of its session or agent.
    pub async fn handoffs(
        &self,
        chat: Option<&str>,
        space: Option<&str>,
        state: Option<&str>,
    ) -> Read<Vec<Value>> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        let items = Records::list(&mut tx, Table::Handoff, None)
            .await?
            .into_iter()
            .filter(|h| {
                chat.is_none_or(|id| text(h, "chat_id") == id || text(h, "chat_external_id") == id)
            })
            .filter(|h| space.is_none_or(|id| text(h, "space_id") == id))
            .filter(|h| state.is_none_or(|s| text(h, "state") == s))
            .map(view)
            .collect();
        Ok((items, head))
    }

    pub async fn handoff(&self, id: &str) -> Result<(Value, i64, i64)> {
        let mut tx = self.db.read().await?;
        let (handoff, version) = Records::get(&mut tx, Table::Handoff, id).await?;
        let head = tx.head().await?;
        Ok((view(handoff), head, version))
    }

    pub async fn decline_handoff(&self, id: &str) -> Result<Value> {
        let mut tx = self.db.begin().await?;
        let (mut handoff, _) = pending(&mut tx, id, "declined").await?;
        handoff["state"] = json!("declined");
        handoff["resolved_at"] = json!(tx.now());
        Records::save(&mut tx, &handoff).await?;
        tell(&mut tx, &handoff, "handoff.updated").await?;
        tx.commit().await?;
        self.node.notify();
        Ok(view(handoff))
    }

    /// The user changes an offer that still waits: its words, who gets it, or its repository.
    pub async fn change_handoff(&self, id: &str, input: &Value) -> Result<Value> {
        let mut tx = self.db.begin().await?;
        let (mut handoff, _) = pending(&mut tx, id, "changed").await?;
        for (key, limit) in [("title", 200), ("brief", 8000)] {
            if input.get(key).is_some() {
                handoff[key] = json!(required(input, key, limit)?);
            }
        }
        if let Some(source) = input.get("source_id") {
            match source {
                Value::Null => {}
                Value::String(id) => {
                    tx.repository(text(&handoff, "space_id"), id).await?;
                }
                _ => return Err(invalid("source_id must be a string or null")),
            }
            handoff["source_id"] = source.clone();
        }
        if let Some(agent) = optional(input, &["agent_id"], 128)? {
            let (_, level) = origin(&mut tx, &handoff).await?;
            let engines = self.node.engines();
            let target = resolve_target(&mut tx, &engines, &json!({"agent": agent})).await?;
            let (space, from) = (text(&handoff, "space_id"), text(&handoff, "from_agent_id"));
            let checked = check_target(&mut tx, &engines, space, from, level, &target).await?;
            if handoff["engine_id"] != json!(checked.engine.id) {
                handoff["model_id"] = Value::Null;
            }
            handoff["agent"] = display(&checked, &target);
            handoff["engine_id"] = json!(checked.engine.id);
            handoff["engine_name"] = json!(checked.engine.name);
            handoff["target"] = target;
        }
        Records::save(&mut tx, &handoff).await?;
        tell(&mut tx, &handoff, "handoff.updated").await?;
        tx.commit().await?;
        self.node.notify();
        Ok(view(handoff))
    }

    /// The user takes an offer: a session starts for the agent with the brief.
    pub async fn accept_handoff(&self, id: &str) -> std::result::Result<Value, Refusal<Error>> {
        // Refuse what can be refused before doing any git work.
        let (source, version) = {
            let mut tx = self.db.read().await?;
            let (handoff, version) = pending(&mut tx, id, "accepted").await?;
            let (chat, level) = origin(&mut tx, &handoff).await?;
            let space_id = text(&handoff, "space_id");
            check_target(
                &mut tx,
                &self.node.engines(),
                space_id,
                text(&handoff, "from_agent_id"),
                level,
                &handoff["target"],
            )
            .await?;
            let source = match handoff.get("source_id") {
                Some(Value::Null) => None,
                Some(source) => {
                    let source = source.as_str().unwrap_or_default();
                    Some(tx.repository(space_id, source).await?)
                }
                None => origin_repo(&mut tx, &chat, space_id).await?,
            };
            (source, version)
        };
        let session_id = self.db.read().await?.new_id("ses");
        let prepared = match &source {
            Some(source) => Some(self.node.prepare_worktree(source, &session_id).await?),
            None => None,
        };
        let accepted = {
            let _trees = self.node.hold_trees().await;
            self.commit_accept(id, version, &session_id, source.as_ref(), prepared.as_ref())
                .await
        };
        match accepted {
            Ok((handoff, turn, brief, message)) => {
                self.node.notify();
                turn(brief, message).await;
                Ok(view(handoff))
            }
            Err(error) => {
                self.node
                    .discard_worktree(source.as_ref(), prepared.as_ref())
                    .await;
                Err(error)
            }
        }
    }

    async fn commit_accept(
        &self,
        id: &str,
        expected: i64,
        session_id: &str,
        source: Option<&Repo>,
        prepared: Option<&PreparedWorktree>,
    ) -> std::result::Result<(Value, Turn, String, String), Refusal<Error>> {
        let mut tx = self.db.begin().await?;
        let (mut handoff, version) = pending(&mut tx, id, "accepted").await?;
        if version != expected {
            return Err(Error::new(
                Kind::InvalidTransition,
                "The handoff changed during session creation. Check the offer and try again.",
            )
            .into());
        }
        let (_, level) = origin(&mut tx, &handoff).await?;
        let space_id = text(&handoff, "space_id").to_owned();
        let from = text(&handoff, "from_agent_id").to_owned();
        let target = handoff["target"].clone();
        let engines = self.node.engines();
        let checked = check_target(&mut tx, &engines, &space_id, &from, level, &target).await?;
        let mut card = display(&checked, &target);
        let engine = checked.engine.id;
        let agent = match checked.agent {
            Some(agent) => agent,
            None if target["new_agent"].is_object() => {
                let mut spec = target["new_agent"].clone();
                spec["why"] = json!(text(&handoff, "reason"));
                self.node.create_agent(&mut tx, &spec).await?
            }
            None => self.node.engine_agent(&mut tx, &engine).await?,
        };
        card["id"] = agent["id"].clone();
        let draft = Draft {
            mode: if source.is_some() { "branch" } else { "none" }.into(),
            title: text(&handoff, "title")
                .chars()
                .take(120)
                .collect::<String>()
                .trim()
                .into(),
            lead_agent_id: agent["id"].as_str().map(Into::into),
            source_id: None,
            worktree: WorktreeAsk::default(),
        };
        let mut extra = json!({"handoff_id": id, "access": level});
        if let Some(model) = handoff["model_id"].as_str() {
            extra["model"] =
                json!({"id":model,"engine_id":engine,"agent_id":agent["id"],"required":true});
        }
        let record = sessions::insert(
            &mut tx,
            &space_id,
            session_id,
            &draft,
            source,
            prepared,
            Some(extra.to_string()),
        )
        .await?;
        let record: Value = serde_json::from_str(&record).map_err(|_| Error::internal())?;
        let author = if Records::get(&mut tx, Table::Agent, &from).await.is_ok() {
            Author::Agent(&from)
        } else {
            Author::User { device: None }
        };
        let brief = text(&handoff, "brief").to_owned();
        let chat = tx.ensure(ChatKind::Session, session_id).await?;
        let message = say(&mut tx, &chat, author, &[Part::Text(&brief)]).await?;
        let turn = self
            .node
            .admit_chat(&mut tx, ChatKind::Session, &record, &agent)
            .await?;
        handoff["agent"] = card;
        handoff["state"] = json!("accepted");
        handoff["status"] = json!("working");
        handoff["session_id"] = json!(session_id);
        handoff["resolved_at"] = json!(tx.now());
        tx.save(&handoff).await?;
        tell(&mut tx, &handoff, "handoff.updated").await?;
        tx.commit().await?;
        Ok((handoff, turn, brief, message))
    }
}

/// The origin session's own repository; an agent chat has one only when the space has exactly one.
async fn origin_repo(tx: &mut impl Tx, chat: &ChatInfo, space_id: &str) -> Result<Option<Repo>> {
    let id = if chat.kind == ChatKind::Session {
        chat.source_id.clone()
    } else {
        let mut repos = Records::list(tx, Table::Source, Some(space_id)).await?;
        repos.retain(|source| source["kind"] == "repo");
        repos
            .pop()
            .filter(|_| repos.is_empty())
            .map(|source| text(&source, "id").to_owned())
    };
    match id {
        Some(id) => Ok(Some(tx.repository(space_id, &id).await?)),
        None => Ok(None),
    }
}
