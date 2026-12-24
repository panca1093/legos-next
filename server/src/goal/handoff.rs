use super::*;
use crate::http::session;

pub(super) fn routes(route: &mut Router) {
    route.get("/handoffs", list);
    route.post("/handoffs", create);
    route.get("/handoffs/{id}", get);
    route.post("/handoffs/{id}/accept", accept);
    route.post("/handoffs/{id}/decline", decline);
}

fn chat_kind_str(kind: Kind) -> &'static str {
    match kind {
        Kind::Session => "session",
        Kind::Agent => "agent",
        Kind::Issue => "issue",
    }
}

fn parse_chat_kind(raw: &str) -> Result<Kind> {
    match raw {
        "session" => Ok(Kind::Session),
        "agent" => Ok(Kind::Agent),
        _ => Err(Error::invalid("chat_kind must be session or agent")),
    }
}

fn chat_topic(kind: &str, external_id: &str) -> String {
    format!("{kind}:{external_id}")
}

fn optional_trimmed(body: &Value, keys: &[&str], limit: usize) -> Result<Option<String>> {
    for key in keys {
        if let Some(value) = body.get(*key)
            && !value.is_null()
        {
            let text = value
                .as_str()
                .ok_or_else(|| Error::invalid(format!("{key} must be a string")))?
                .trim();
            if text.is_empty() {
                return Ok(None);
            }
            if text.chars().count() > limit {
                return Err(Error::invalid(format!("{key} is too long")));
            }
            return Ok(Some(text.to_owned()));
        }
    }
    Ok(None)
}

async fn resolve_space_id(
    db: &mut SqliteConnection,
    chat: &Chat,
    agent_id: &str,
    explicit: Option<&str>,
) -> Result<String> {
    if chat.kind != Kind::Agent {
        return Ok(chat.space().to_owned());
    }
    if let Some(space) = explicit {
        return Ok(space.to_owned());
    }
    if let Ok((agent, _)) = store::get(db, "agent", agent_id).await {
        for id in agent["space_ids"].as_array().into_iter().flatten() {
            let id = id.as_str().unwrap_or_default();
            if workspace::get_space(db, id).await.is_ok() {
                return Ok(id.to_owned());
            }
        }
    }
    Ok(String::new())
}

struct Offer {
    title: String,
    brief: String,
    summary: Option<String>,
    reason: Option<String>,
    model_id: Option<String>,
    target: Value,
}

/// MCP (`agent`, `engine`) and REST (`agent_id`, `engine_id`) share this shape.
fn parse(body: &Value, mcp: bool) -> Result<Offer> {
    let agent = optional_trimmed(body, &["agent_id", "agent"], 128)?;
    let engine = optional_trimmed(body, &["engine_id", "engine"], 128)?;
    let new_agent = body.get("new_agent").filter(|value| !value.is_null());
    let target = match (agent, new_agent, engine) {
        (Some(agent), None, None) => json!({"agent": agent}),
        (None, Some(new), None) => {
            let engine = optional_trimmed(new, &["engine_id", "engine"], 128)?
                .ok_or_else(|| Error::invalid("new_agent.engine is required"))?;
            // The limits `validate_agent` applies at accept, so a card can never be stuck.
            json!({"new_agent": {
                "name": http::required(new, "name", 40)?,
                "purpose": http::required(new, "purpose", 80)?,
                "engine": engine,
            }})
        }
        (None, None, Some(engine)) => json!({"engine": engine}),
        _ => {
            return Err(Error::invalid(
                "Pass exactly one of agent, new_agent or engine",
            ));
        }
    };
    let text = |key: &str| -> Result<Option<String>> {
        if mcp {
            return Ok(Some(http::required(body, key, 500)?.to_owned()));
        }
        optional_trimmed(body, &[key], 500)
    };
    Ok(Offer {
        title: http::required(body, "title", 200)?.to_owned(),
        brief: http::required(body, "brief", 8000)?.to_owned(),
        summary: text("summary")?,
        reason: text("reason")?,
        model_id: optional_trimmed(body, &["model", "model_id"], 256)?,
        target,
    })
}

/// Turns names into ids, so accept acts on exactly what the card showed.
async fn resolve_target(db: &mut SqliteConnection, daemon: &Daemon, raw: &Value) -> Result<Value> {
    if let Some(query) = raw["agent"].as_str() {
        let matches = |agent: &Value| {
            field(agent, "id") == query || field(agent, "name").eq_ignore_ascii_case(query)
        };
        let mut found = store::list(db, "agent", None).await?;
        found.retain(matches);
        return match found.as_slice() {
            [agent] => Ok(json!({"agent_id": agent["id"]})),
            [] if store::list(db, "archived_agent", None)
                .await?
                .iter()
                .any(matches) =>
            {
                Err(Error::invalid(format!(
                    "Agent {query} is archived. Pick another agent"
                )))
            }
            [] => Err(Error::invalid(format!(
                "Unknown agent: {query}. Use an agent name or id from the roster, or new_agent"
            ))),
            _ => Err(Error::invalid(format!(
                "Agent name {query} is ambiguous. Pass the agent id"
            ))),
        };
    }
    if let Some(engine) = raw["engine"].as_str() {
        return Ok(json!({"engine_id": daemon.find_engine(engine)?.id()}));
    }
    let mut new_agent = raw["new_agent"].clone();
    let engine = daemon.find_engine(field(&new_agent, "engine"))?.id();
    new_agent.as_object_mut().map(|new| new.remove("engine"));
    new_agent["engine_id"] = json!(engine);
    Ok(json!({"new_agent": new_agent}))
}

struct Checked<'a> {
    space: Value,
    engine: &'a crate::acp::Engine,
    /// None when accepting creates the agent.
    agent: Option<Value>,
}

/// Run at offer and again at accept, since agents and spaces change in between.
async fn check_target<'a>(
    db: &mut SqliteConnection,
    daemon: &'a Daemon,
    space_id: &str,
    from_agent_id: &str,
    level: &str,
    target: &Value,
) -> Result<Checked<'a>> {
    if space_id.is_empty() {
        return Err(Error::invalid(
            "This chat has no space. Add the agent to a space first",
        ));
    }
    let (space, _) = workspace::get_space(db, space_id).await?;
    let mut agent = None;
    let engine_id = if let Some(id) = target["agent_id"].as_str() {
        let found = match store::get(db, "agent", id).await {
            Ok((found, _)) => found,
            Err(_) => {
                return Err(Error::invalid(
                    "The agent is archived or gone. Pick another agent",
                ));
            }
        };
        let engine_id = field(&found, "engine_id").to_owned();
        agent = Some(found);
        engine_id
    } else if let Some(new) = target.get("new_agent") {
        let name = field(new, "name").to_lowercase();
        if store::list(db, "agent", None)
            .await?
            .iter()
            .any(|other| field(other, "name").to_lowercase() == name)
        {
            return Err(Error::conflict(format!(
                "An agent named {} already exists. Offer it with agent, or pick another name",
                field(new, "name")
            )));
        }
        field(new, "engine_id").to_owned()
    } else {
        let id = field(target, "engine_id");
        agent = store::list(db, "agent", None)
            .await?
            .into_iter()
            .find(|agent| agent["implicit_engine"] == id);
        id.to_owned()
    };
    let engine = eligible(daemon, agent.as_ref(), &engine_id, from_agent_id, level)?;
    Ok(Checked {
        space,
        engine,
        agent,
    })
}

/// The one eligibility rule for both offers and the lead's roster.
fn eligible<'a>(
    daemon: &'a Daemon,
    agent: Option<&Value>,
    engine_id: &str,
    from_agent_id: &str,
    level: &str,
) -> Result<&'a crate::acp::Engine> {
    if let Some(agent) = agent {
        let name = field(agent, "name");
        if field(agent, "id") == from_agent_id {
            return Err(Error::invalid(
                "An agent cannot hand off to itself. Pick another agent or engine",
            ));
        }
        if agent["can_receive"] == false {
            return Err(Error::invalid(format!(
                "Agent {name} cannot receive work. Pick another agent"
            )));
        }
        if agent["can_lead"] != true {
            return Err(Error::invalid(format!(
                "Agent {name} cannot lead a session. Pick an agent that can lead"
            )));
        }
    }
    let engine = daemon.engine(engine_id)?;
    if !workspace::engine_installed(engine) {
        return Err(Error::conflict(format!(
            "Engine {} is not installed. Pick an installed engine",
            engine.name
        )));
    }
    if level == "plan" && !engine.read_only() {
        return Err(Error::invalid(format!(
            "This chat is in plan mode and {} cannot enforce read-only. Pick another engine",
            engine.name
        )));
    }
    Ok(engine)
}

/// What the card shows about the target.
fn display(checked: &Checked, target: &Value) -> Value {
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
    let mut display = json!({"id":id,"name":name,"role":role,"engine_id":checked.engine.id(),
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
    let status = match field(row, "issue_status") {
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

fn view(mut row: Value) -> Value {
    upgrade(&mut row);
    row.as_object_mut().map(|row| row.remove("target"));
    row
}

async fn emit_handoff(db: &mut SqliteConnection, row: &Value, event: &str) -> Result<()> {
    let handoff = &view(row.clone());
    let topic = chat_topic(
        field(handoff, "chat_kind"),
        field(handoff, "chat_external_id"),
    );
    hub::emit(db, &topic, event, handoff).await?;
    hub::emit(db, "needs", event, handoff).await?;
    let space_id = field(handoff, "space_id");
    if !space_id.is_empty() {
        hub::emit(db, &format!("space:{space_id}"), event, handoff).await?;
    }
    Ok(())
}

async fn create_offer(
    tx: &mut SqliteConnection,
    daemon: &Daemon,
    chat: &Chat,
    from_agent_id: &str,
    explicit_space: Option<&str>,
    offer: Offer,
) -> Result<Value> {
    let chat_external_id = match chat.kind {
        Kind::Session => chat.id().to_owned(),
        Kind::Agent => field(&chat.data, "agent_id").to_owned(),
        Kind::Issue => {
            return Err(Error::new(
                StatusCode::FORBIDDEN,
                "forbidden",
                "Handoff is unavailable in issue sessions",
            ));
        }
    };
    let from_engine_id = store::get(tx, "agent", from_agent_id)
        .await
        .map(|(agent, _)| field(&agent, "engine_id").to_owned())
        .unwrap_or_default();
    let space_id = resolve_space_id(tx, chat, from_agent_id, explicit_space).await?;
    let level = crate::access::level(tx, chat).await?;
    let target = resolve_target(tx, daemon, &offer.target).await?;
    let checked = check_target(tx, daemon, &space_id, from_agent_id, level, &target).await?;
    let agent = display(&checked, &target);
    let id = store::id("hof");
    let label = match &offer.model_id {
        Some(model) => format!("{} ({model})", field(&agent, "name")),
        None => field(&agent, "name").to_owned(),
    };
    let text = format!("Handoff offer to {label}: {}", offer.title);
    let handoff = json!({
        "id": id,
        "chat_id": chat.id(),
        "chat_kind": chat_kind_str(chat.kind),
        "chat_external_id": chat_external_id,
        "space_id": space_id,
        "from_agent_id": from_agent_id,
        "from_engine_id": from_engine_id,
        "engine_id": checked.engine.id(),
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
        "created_at": store::now(),
        "resolved_at": Value::Null,
    });
    store::add(tx, "handoff", chat.id(), &handoff).await?;
    chat::write_message(
        tx,
        chat,
        json!({"kind":"system"}),
        json!([
            {"type":"text","text":text},
            {"type":"card","card":"handoff","ref":id}
        ]),
        "completed",
    )
    .await?;
    emit_handoff(tx, &handoff, "handoff.created").await?;
    Ok(handoff)
}

pub async fn offer_from_mcp(daemon: &Daemon, scope: &Scope, args: &Value) -> Result<Value> {
    let offer = parse(args, true)?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let handoff = create_offer(&mut tx, daemon, &scope.chat, &scope.agent, None, offer).await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(json!({
        "handoff_id": handoff["id"],
        "state": "pending",
        "agent": handoff["agent"]["name"],
        "engine_id": handoff["engine_id"],
        "engine_name": handoff["engine_name"],
    }))
}

async fn list(req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let chat_id = http::query(&req, "chat_id");
    let space_id = http::query(&req, "space_id");
    let state = http::query(&req, "state");
    let mut db = store::connection().await?;
    let items: Vec<Value> = store::list(&mut db, "handoff", None)
        .await?
        .into_iter()
        .filter(|h| {
            chat_id
                .as_deref()
                .is_none_or(|id| field(h, "chat_id") == id || field(h, "chat_external_id") == id)
        })
        .filter(|h| {
            space_id
                .as_deref()
                .is_none_or(|id| field(h, "space_id") == id)
        })
        .filter(|h| state.as_deref().is_none_or(|s| field(h, "state") == s))
        .map(view)
        .collect();
    Ok(snapshot(
        json!({"items": items}),
        store::head(&mut db).await?,
        None,
    ))
}

async fn get(Params(id): Params<String>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let (handoff, version) = store::get(&mut db, "handoff", &id).await?;
    Ok(snapshot(
        view(handoff),
        store::head(&mut db).await?,
        Some(version),
    ))
}

async fn create(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let body = http::body(&req)?;
    let kind = parse_chat_kind(http::required(&body, "chat_kind", 32)?)?;
    let chat_external_id = http::required(&body, "chat_id", 128)?.to_owned();
    let explicit_space = optional_trimmed(&body, &["space_id"], 128)?;
    let offer = parse(&body, false)?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let chat = chat::ensure(&mut tx, kind, &chat_external_id).await?;
    let from_agent_id = chat::pick_targets(&mut tx, &chat, "")
        .await
        .ok()
        .and_then(|list| list.first().map(|agent| field(agent, "id").to_owned()))
        .unwrap_or_default();
    let handoff = create_offer(
        &mut tx,
        &daemon,
        &chat,
        &from_agent_id,
        explicit_space.as_deref(),
        offer,
    )
    .await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(json_response(StatusCode::CREATED, view(handoff)))
}

async fn pending(db: &mut SqliteConnection, id: &str, action: &str) -> Result<Value> {
    let (mut handoff, _) = store::get(db, "handoff", id).await?;
    if handoff["state"] != "pending" {
        return Err(Error::conflict(format!(
            "Only a pending handoff can be {action}"
        )));
    }
    upgrade(&mut handoff);
    Ok(handoff)
}

/// Ends a handoff's turn in its session: only the target agent's turns count, and `done` is final.
pub(crate) async fn on_turn(
    db: &mut SqliteConnection,
    chat: &Chat,
    agent_id: &str,
    stop: &str,
    error: Option<&str>,
    reply: &str,
) -> Result<()> {
    let (Kind::Session, Some(id)) = (chat.kind, chat.data["handoff_id"].as_str()) else {
        return Ok(());
    };
    let Ok((mut handoff, _)) = store::get(db, "handoff", id).await else {
        return Ok(());
    };
    if handoff["agent"]["id"] != agent_id || handoff["status"] == "done" {
        return Ok(());
    }
    if stop == "completed" {
        let mut waiting = false;
        for kind in ["question", "permission"] {
            waiting |= store::list(db, kind, Some(chat.id()))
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
    store::save(db, &handoff).await?;
    emit_handoff(db, &handoff, "handoff.updated").await?;
    if handoff["status"] != "done" {
        return Ok(());
    }
    let external = field(&handoff, "chat_external_id");
    let origin = match parse_chat_kind(field(&handoff, "chat_kind"))? {
        // `ensure` would leave a stray row behind for a deleted session.
        Kind::Session => store::get(db, "session", external)
            .await
            .map(|(data, _)| Chat {
                kind: Kind::Session,
                data,
            })
            .ok(),
        kind => chat::ensure(db, kind, external).await.ok(),
    };
    if let Some(origin) = origin {
        let mut text = format!(
            "{} finished “{}”",
            field(&handoff["agent"], "name"),
            field(&handoff, "title"),
        );
        if let Some(result) = handoff["result"].as_str() {
            text.push_str(&format!(":\n\n{result}"));
        }
        chat::write_message(
            db,
            &origin,
            json!({"kind":"system"}),
            json!([{"type":"text","text":text}]),
            "completed",
        )
        .await?;
    }
    Ok(())
}

/// For a turn that broke before it could record its own end.
pub(crate) async fn turn_failed(
    daemon: &Daemon,
    chat: &Chat,
    agent_id: &str,
    error: &str,
) -> Result<()> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    on_turn(&mut tx, chat, agent_id, "failed", Some(error), "").await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(())
}

/// The lead's view of who can take work. Never includes busy state: the preamble is hashed.
pub(crate) async fn roster(
    db: &mut SqliteConnection,
    daemon: &Daemon,
    chat: &Chat,
    agent_id: &str,
) -> Result<String> {
    let space_id = resolve_space_id(db, chat, agent_id, None).await?;
    let Ok((space, _)) = workspace::get_space(db, &space_id).await else {
        return Ok(String::new());
    };
    let level = crate::access::level(db, chat).await?;
    let mut agents = store::list(db, "agent", None).await?;
    agents.sort_by_key(|agent| {
        (
            field(agent, "name").to_lowercase(),
            field(agent, "id").to_owned(),
        )
    });
    let (mut inside, mut outside) = (vec![], vec![]);
    let name = |agent: &Value| field(agent, "name").to_lowercase();
    for agent in &agents {
        let engine_id = field(agent, "engine_id");
        let Ok(engine) = eligible(daemon, Some(agent), engine_id, agent_id, level) else {
            continue;
        };
        let shared = agents.iter().filter(|a| name(a) == name(agent)).count() > 1;
        let id = if shared {
            format!(", id {}", field(agent, "id"))
        } else {
            String::new()
        };
        let line = format!(
            "- {} ({}, {}{id})\n",
            field(agent, "name"),
            field(agent, "role"),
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
    let engines: Vec<&str> = daemon
        .engines
        .iter()
        .filter(|engine| eligible(daemon, None, &engine.id(), agent_id, level).is_ok())
        .map(|engine| engine.name.as_str())
        .collect();
    let mut text = String::from("Handoffs (`handoff` tool). Agents in this space:\n");
    text.push_str(&inside.concat());
    text.push_str("Other agents:\n");
    text.extend(outside.iter().take(20).map(String::as_str));
    if outside.len() > 20 {
        text.push_str(&format!("and {} more\n", outside.len() - 20));
    }
    text.push_str(&format!("Installed engines: {}\n", engines.join(", ")));
    text.push_str("Do small work yourself. Offer a handoff when another agent's role fits clearly better, the work can run separately, or an independent check is useful. Prefer an agent in the space, then an existing one, then a new one. Never say work was handed off before the user accepts. ");
    text.push_str(if chat.kind == Kind::Session && chat.data["handoff_id"].is_null() {
        "Splitting work among agents already in the space stays `goal_propose`; otherwise one handoff per piece.\n"
    } else {
        "Offer one handoff per piece.\n"
    });
    Ok(text)
}

/// The chat's latest handoffs, sent every turn so the lead learns how they ended.
pub(crate) async fn outcomes(db: &mut SqliteConnection, chat_id: &str) -> Result<String> {
    let mut rows = store::list(db, "handoff", Some(chat_id)).await?;
    if rows.is_empty() {
        return Ok(String::new());
    }
    rows.sort_by(|a, b| field(a, "created_at").cmp(field(b, "created_at")));
    let mut text = String::from("Latest handoffs from this chat:\n");
    for mut row in rows.into_iter().rev().take(5) {
        upgrade(&mut row);
        let state = match field(&row, "state") {
            "accepted" => row["status"].as_str().unwrap_or("accepted"),
            other => other,
        };
        let detail = match state {
            "done" => field(&row, "result"),
            "failed" => field(&row, "error"),
            _ => "",
        };
        let detail: String = detail
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(500)
            .collect();
        text.push_str(&format!(
            "- “{}” to {}: {state}",
            field(&row, "title"),
            field(&row["agent"], "name")
        ));
        if !detail.is_empty() {
            text.push_str(&format!(" — {detail}"));
        }
        text.push('\n');
    }
    Ok(text)
}

struct Origin {
    chat: Chat,
    level: &'static str,
}

async fn origin(db: &mut SqliteConnection, handoff: &Value) -> Result<Origin> {
    let kind = parse_chat_kind(field(handoff, "chat_kind"))?;
    let chat = chat::ensure(db, kind, field(handoff, "chat_external_id")).await?;
    let level = crate::access::level(db, &chat).await?;
    Ok(Origin { chat, level })
}

/// The origin session's own repository; an agent chat has one only when the space has exactly one.
async fn origin_repo(
    db: &mut SqliteConnection,
    chat: &Chat,
    space_id: &str,
) -> Result<Option<Value>> {
    if chat.kind == Kind::Session {
        return match chat.data["source_id"].as_str() {
            Some(id) => Ok(Some(session::repository(db, space_id, id).await?)),
            None => Ok(None),
        };
    }
    let mut repos = store::list(db, "source", Some(space_id)).await?;
    repos.retain(|source| source["kind"] == "repo");
    Ok(repos.pop().filter(|_| repos.is_empty()))
}

async fn accept(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    // Spawned so a dropped client connection cannot leave a worktree behind.
    let handoff = laravel::task::spawn(async move { accept_offer(&daemon, &id).await })
        .await
        .map_err(|_| Error::internal())??;
    Ok(json_response(StatusCode::ACCEPTED, handoff))
}

async fn accept_offer(daemon: &Inject<Daemon>, id: &str) -> Result<Value> {
    // Refuse what can be refused before doing any git work.
    let source = {
        let mut db = store::connection().await?;
        let handoff = pending(&mut db, id, "accepted").await?;
        let origin = origin(&mut db, &handoff).await?;
        let space_id = field(&handoff, "space_id");
        check_target(
            &mut db,
            daemon,
            space_id,
            field(&handoff, "from_agent_id"),
            origin.level,
            &handoff["target"],
        )
        .await?;
        origin_repo(&mut db, &origin.chat, space_id).await?
    };
    let session_id = store::id("ses");
    let prepared = match &source {
        Some(source) => Some(
            session::prepare_worktree(daemon, source, &json!({}), &session_id, "branch").await?,
        ),
        None => None,
    };
    let committed = {
        let _paths = daemon.terminal_paths.lock().await;
        commit_accept(daemon, id, &session_id, source.as_ref(), prepared.as_ref()).await
    };
    match committed {
        Ok(accepted) => {
            hub::notify(daemon);
            turn::launch(
                daemon,
                accepted.chat,
                accepted.reservation,
                accepted.brief,
                accepted.trigger,
            );
            Ok(view(accepted.handoff))
        }
        Err(error) => {
            session::discard_worktree(source.as_ref(), prepared.as_ref()).await;
            Err(error)
        }
    }
}

struct Accepted {
    handoff: Value,
    chat: Chat,
    reservation: turn::Reservation,
    brief: String,
    trigger: String,
}

async fn commit_accept(
    daemon: &Daemon,
    id: &str,
    session_id: &str,
    source: Option<&Value>,
    prepared: Option<&session::PreparedWorktree>,
) -> Result<Accepted> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let mut handoff = pending(&mut tx, id, "accepted").await?;
    let origin = origin(&mut tx, &handoff).await?;
    let space_id = field(&handoff, "space_id").to_owned();
    let from = field(&handoff, "from_agent_id").to_owned();
    let target = handoff["target"].clone();
    let checked = check_target(&mut tx, daemon, &space_id, &from, origin.level, &target).await?;
    let mut card = display(&checked, &target);
    let engine = checked.engine;
    let agent = match checked.agent {
        Some(agent) => agent,
        None if target["new_agent"].is_object() => {
            let mut spec = target["new_agent"].clone();
            spec["why"] = json!(field(&handoff, "reason"));
            crate::draft::make_agent(&mut tx, daemon, &spec).await?
        }
        None => workspace::ensure_engine_agent(&mut tx, daemon, engine).await?,
    };
    card["id"] = agent["id"].clone();
    let title: String = field(&handoff, "title").chars().take(120).collect();
    let input = json!({"mode": if source.is_some() { "branch" } else { "none" },
        "title": title, "lead_agent_id": agent["id"]});
    let mut extra = json!({"handoff_id": id, "access": origin.level});
    if let Some(model) = handoff["model_id"].as_str() {
        extra["model"] =
            json!({"id":model,"engine_id":engine.id(),"agent_id":agent["id"],"required":true});
    }
    let data = session::insert_session(
        &mut tx, &space_id, session_id, &input, source, prepared, &extra,
    )
    .await?;
    let chat = Chat {
        kind: Kind::Session,
        data,
    };
    let author = if store::get(&mut tx, "agent", &from).await.is_ok() {
        json!({"kind":"agent","agent_id":from})
    } else {
        json!({"kind":"user"})
    };
    let brief = field(&handoff, "brief").to_owned();
    let message = chat::write_message(
        &mut tx,
        &chat,
        author,
        json!([{"type":"text","text":brief}]),
        "completed",
    )
    .await?;
    let reservation = daemon.turns.admit(&mut tx, &chat, &agent, engine).await?;
    handoff["agent"] = card;
    handoff["state"] = json!("accepted");
    handoff["status"] = json!("working");
    handoff["session_id"] = json!(session_id);
    handoff["resolved_at"] = json!(store::now());
    store::save(&mut tx, &handoff).await?;
    emit_handoff(&mut tx, &handoff, "handoff.updated").await?;
    tx.commit().await?;
    Ok(Accepted {
        handoff,
        chat,
        reservation,
        brief,
        trigger: field(&message, "id").to_owned(),
    })
}

async fn decline(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let mut handoff = pending(&mut tx, &id, "declined").await?;
    handoff["state"] = json!("declined");
    handoff["resolved_at"] = json!(store::now());
    store::save(&mut tx, &handoff).await?;
    emit_handoff(&mut tx, &handoff, "handoff.updated").await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(json_response(StatusCode::OK, view(handoff)))
}
