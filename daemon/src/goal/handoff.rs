use super::*;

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
        Kind::Goals => "goals",
        Kind::Agent => "agent",
        Kind::Issue => "issue",
    }
}

fn parse_chat_kind(raw: &str) -> Result<Kind> {
    match raw {
        "session" => Ok(Kind::Session),
        "goals" => Ok(Kind::Goals),
        "agent" => Ok(Kind::Agent),
        _ => Err(Error::invalid("chat_kind must be session, goals, or agent")),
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
    if let Some(space) = explicit.filter(|s| !s.is_empty()) {
        workspace::get_space(db, space).await?;
        return Ok(space.to_owned());
    }
    if chat.kind != Kind::Agent {
        return Ok(chat.space().to_owned());
    }
    if !agent_id.is_empty()
        && let Ok((agent, _)) = store::get(db, "agent", agent_id).await
        && let Some(first) = agent["space_ids"]
            .as_array()
            .and_then(|ids| ids.first())
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
    {
        return Ok(first.to_owned());
    }
    Ok(store::list(db, "space", None)
        .await?
        .into_iter()
        .find_map(|space| {
            let id = field(&space, "id");
            (!id.is_empty()).then(|| id.to_owned())
        })
        .unwrap_or_default())
}

async fn emit_handoff(db: &mut SqliteConnection, handoff: &Value, event: &str) -> Result<()> {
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

#[allow(clippy::too_many_arguments)]
async fn create_offer(
    tx: &mut SqliteConnection,
    chat: &Chat,
    chat_external_id: &str,
    space_id: String,
    from_agent_id: String,
    from_engine_id: String,
    target: &crate::acp::Engine,
    model_id: Option<String>,
    title: String,
    brief: String,
) -> Result<Value> {
    let id = store::id("hof");
    let kind_str = chat_kind_str(chat.kind);
    let handoff = json!({
        "id": id,
        "chat_id": chat.id(),
        "chat_kind": kind_str,
        "chat_external_id": chat_external_id,
        "space_id": space_id,
        "from_agent_id": from_agent_id,
        "from_engine_id": from_engine_id,
        "engine_id": target.id(),
        "engine_name": target.name,
        "model_id": model_id,
        "title": title,
        "brief": brief,
        "state": "pending",
        "goal_id": Value::Null,
        "issue_id": Value::Null,
        "issue_status": Value::Null,
        "summary": Value::Null,
        "reason": Value::Null,
        "created_at": store::now(),
        "resolved_at": Value::Null,
    });
    store::add(tx, "handoff", chat.id(), &handoff).await?;
    let label = match &handoff["model_id"] {
        Value::String(model) => format!("{} ({model})", target.name),
        _ => target.name.clone(),
    };
    chat::write_message(
        tx,
        chat,
        json!({"kind":"system"}),
        json!([
            {"type":"text","text":format!("Handoff offer to {label}: {title}")},
            {"type":"card","card":"handoff","ref":id}
        ]),
        "completed",
    )
    .await?;
    emit_handoff(tx, &handoff, "handoff.created").await?;
    Ok(handoff)
}

pub async fn offer_from_mcp(daemon: &Daemon, scope: &Scope, args: &Value) -> Result<Value> {
    let engine_query = http::required(args, "engine", 128)?;
    let title = http::required(args, "title", 200)?.to_owned();
    let brief = http::required(args, "brief", 8000)?.to_owned();
    let model_id = optional_trimmed(args, &["model", "model_id"], 256)?;
    let target = daemon.find_engine(engine_query)?;
    if !workspace::engine_installed(target) {
        return Err(Error::conflict(format!(
            "Engine {} is not installed",
            target.name
        )));
    }
    let chat_external_id = match scope.chat.kind {
        Kind::Session => scope.chat.id().to_owned(),
        Kind::Goals => scope.chat.space().to_owned(),
        Kind::Agent => field(&scope.chat.data, "agent_id").to_owned(),
        Kind::Issue => {
            return Err(Error::new(
                StatusCode::FORBIDDEN,
                "forbidden",
                "Handoff is unavailable in issue sessions",
            ));
        }
    };
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let from_engine_id = store::get(&mut tx, "agent", &scope.agent)
        .await
        .map(|(agent, _)| field(&agent, "engine_id").to_owned())
        .unwrap_or_default();
    let space_id = resolve_space_id(&mut tx, &scope.chat, &scope.agent, None).await?;
    let handoff = create_offer(
        &mut tx,
        &scope.chat,
        &chat_external_id,
        space_id,
        scope.agent.clone(),
        from_engine_id,
        target,
        model_id,
        title,
        brief,
    )
    .await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(json!({
        "handoff_id": handoff["id"],
        "state": "pending",
        "engine_id": target.id(),
        "engine_name": target.name,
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
        handoff,
        store::head(&mut db).await?,
        Some(version),
    ))
}

async fn create(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let body = http::body(&req)?;
    let kind = parse_chat_kind(http::required(&body, "chat_kind", 32)?)?;
    let chat_external_id = http::required(&body, "chat_id", 128)?.to_owned();
    let engine_query = optional_trimmed(&body, &["engine_id", "engine"], 128)?
        .ok_or_else(|| Error::invalid("engine_id is required"))?;
    let title = http::required(&body, "title", 200)?.to_owned();
    let brief = http::required(&body, "brief", 8000)?.to_owned();
    let model_id = optional_trimmed(&body, &["model_id", "model"], 256)?;
    let explicit_space = optional_trimmed(&body, &["space_id"], 128)?;
    let target = daemon.find_engine(&engine_query)?;
    if !workspace::engine_installed(target) {
        return Err(Error::conflict(format!(
            "Engine {} is not installed",
            target.name
        )));
    }
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let chat = chat::ensure(&mut tx, kind, &chat_external_id).await?;
    let origin_agent = chat::pick_targets(&mut tx, &chat, "")
        .await
        .ok()
        .and_then(|list| list.into_iter().next());
    let from_agent_id = origin_agent
        .as_ref()
        .map(|a| field(a, "id").to_owned())
        .unwrap_or_default();
    let from_engine_id = origin_agent
        .as_ref()
        .map(|a| field(a, "engine_id").to_owned())
        .unwrap_or_default();
    let space_id =
        resolve_space_id(&mut tx, &chat, &from_agent_id, explicit_space.as_deref()).await?;
    let handoff = create_offer(
        &mut tx,
        &chat,
        &chat_external_id,
        space_id,
        from_agent_id,
        from_engine_id,
        target,
        model_id,
        title,
        brief,
    )
    .await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(json_response(StatusCode::CREATED, handoff))
}

async fn accept(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut handoff, _) = store::get(&mut tx, "handoff", &id).await?;
    if handoff["state"] != "pending" {
        return Err(Error::conflict("Only a pending handoff can be accepted"));
    }
    let target = daemon.engine(field(&handoff, "engine_id"))?;
    if !workspace::engine_installed(target) {
        return Err(Error::conflict(format!(
            "Engine {} is not installed",
            target.name
        )));
    }
    let space_id = field(&handoff, "space_id").to_owned();
    let mut agent = workspace::ensure_engine_agent(&mut tx, target).await?;
    if !space_id.is_empty() {
        workspace::get_space(&mut tx, &space_id).await?;
        let before = agent.clone();
        let ids = agent["space_ids"]
            .as_array_mut()
            .ok_or_else(Error::internal)?;
        if !ids.iter().any(|item| item == &space_id) {
            ids.push(json!(space_id));
            workspace::link_agent(&mut tx, &agent, Some(&before)).await?;
            store::save(&mut tx, &agent).await?;
        }
    }
    let git_source = if space_id.is_empty() {
        None
    } else {
        store::list(&mut tx, "source", Some(&space_id))
            .await?
            .into_iter()
            .find(|source| source["kind"] == "git")
    };
    let (goal_type, issue_kind, source_id) = match git_source {
        Some(source) => ("code", "edit", field(&source, "id").to_owned()),
        None => ("research", "read", String::new()),
    };
    let now = store::now();
    let goal_id = store::id("gol");
    let session_id = if handoff["chat_kind"] == "session" {
        field(&handoff, "chat_external_id").to_owned()
    } else {
        String::new()
    };
    let agent_chat_agent_id = if handoff["chat_kind"] == "agent" {
        field(&handoff, "chat_external_id").to_owned()
    } else {
        String::new()
    };
    let title = field(&handoff, "title").to_owned();
    let brief = field(&handoff, "brief").to_owned();
    let goal = json!({
        "id": goal_id,
        "space_id": space_id,
        "session_id": session_id,
        "agent_chat_agent_id": agent_chat_agent_id,
        "handoff_id": id,
        "title": title,
        "type": goal_type,
        "status": "running",
        "phase": "working",
        "blocked_reason": Value::Null,
        "outcome": Value::Null,
        "limits": {"minutes": 30, "tokens": 200000},
        "used": {"minutes": 0.0, "tokens": 0},
        "candidate": Value::Null,
        "delivery": Value::Null,
        "created_at": now,
        "started_at": now,
        "closed_at": Value::Null,
    });
    store::add(&mut tx, "goal", &space_id, &goal).await?;
    let issue_id = store::id("iss");
    let issue = json!({
        "id": issue_id,
        "goal_id": goal_id,
        "space_id": space_id,
        "key": "handoff",
        "agent_id": agent["id"],
        "model_id": handoff["model_id"],
        "kind": issue_kind,
        "title": title,
        "brief": brief,
        "blocked_by": [],
        "parent_id": Value::Null,
        "escalates": Value::Null,
        "source_id": source_id,
        "worktree_id": Value::Null,
        "status": "todo",
        "run_id": Value::Null,
        "reason": Value::Null,
        "attempt": 0,
        "report": Value::Null,
        "review_notes": [],
        "created_at": now,
    });
    store::add(&mut tx, "issue", &goal_id, &issue).await?;
    handoff["state"] = json!("accepted");
    handoff["goal_id"] = json!(goal_id);
    handoff["issue_id"] = json!(issue_id);
    handoff["issue_status"] = json!("todo");
    handoff["resolved_at"] = json!(now);
    store::save(&mut tx, &handoff).await?;
    if !space_id.is_empty() {
        hub::emit(&mut tx, &format!("space:{space_id}"), "goal.created", &goal).await?;
    }
    emit_issue(&mut tx, &issue, "issue.created", &issue).await?;
    emit_handoff(&mut tx, &handoff, "handoff.updated").await?;
    tx.commit().await?;
    hub::notify(&daemon);
    spawn(Arc::from(daemon.clone()), goal_id);
    Ok(json_response(StatusCode::ACCEPTED, handoff))
}

async fn decline(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut handoff, _) = store::get(&mut tx, "handoff", &id).await?;
    if handoff["state"] != "pending" {
        return Err(Error::conflict("Only a pending handoff can be declined"));
    }
    handoff["state"] = json!("declined");
    handoff["resolved_at"] = json!(store::now());
    store::save(&mut tx, &handoff).await?;
    emit_handoff(&mut tx, &handoff, "handoff.updated").await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(json_response(StatusCode::OK, handoff))
}

pub(super) async fn on_goal_finished(
    tx: &mut SqliteConnection,
    goal: &Value,
    latest: &Value,
) -> Result<Option<Value>> {
    let handoff_id = field(goal, "handoff_id");
    if handoff_id.is_empty() {
        return Ok(None);
    }
    let summary = latest["issues"]
        .as_array()
        .and_then(|issues| issues.first())
        .and_then(|issue| issue["report"]["summary"].as_str())
        .unwrap_or("")
        .trim()
        .to_owned();
    let (mut handoff, _) = store::get(tx, "handoff", handoff_id).await?;
    handoff["issue_status"] = json!("done");
    if !summary.is_empty() {
        handoff["summary"] = json!(summary);
    }
    store::save(tx, &handoff).await?;
    emit_handoff(tx, &handoff, "handoff.updated").await?;
    let engine = field(&handoff, "engine_name");
    let title = field(goal, "title");
    let text = if summary.is_empty() {
        format!("Handoff completed on {engine}: {title}")
    } else {
        format!("Handoff completed on {engine}: {title}\n{summary}")
    };
    let parts = if goal["candidate"].is_object() {
        json!([
            {"type":"text","text":text},
            {"type":"card","card":"goal_result","ref":goal["id"]}
        ])
    } else {
        json!([{"type":"text","text":text}])
    };
    Ok(Some(parts))
}

pub(super) async fn on_goal_blocked(
    tx: &mut SqliteConnection,
    goal: &Value,
    reason: &str,
) -> Result<()> {
    let handoff_id = field(goal, "handoff_id");
    if handoff_id.is_empty() {
        return Ok(());
    }
    if let Ok((mut handoff, _)) = store::get(tx, "handoff", handoff_id).await {
        handoff["issue_status"] = json!("blocked");
        handoff["reason"] = json!(reason);
        store::save(tx, &handoff).await?;
        emit_handoff(tx, &handoff, "handoff.updated").await?;
    }
    Ok(())
}
