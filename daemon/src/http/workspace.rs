use std::path::{Path, PathBuf};
use std::time::Instant;

use axum::http::StatusCode;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::{Error, Result, assert_etag, body, json_response, required, snapshot};
use crate::{
    Daemon, acp, budget, chat, hub, observability,
    store::{self, field, items},
};

pub fn routes(route: &mut Router) {
    route.get("/engines", engines);
    route.get("/engines/{id}", engine);
    route.post("/engines/{id}/test", test_engine);
    route.post("/engines/{id}/prepare", prepare_engine);
    route.post("/engines/{id}/agent", engine_agent);
    route.get("/agents", agents);
    route.post("/agents", create_agent);
    route.get("/agents/{id}", agent);
    route.patch("/agents/{id}", update_agent);
    route.delete("/agents/{id}", delete_agent);
    route.get("/spaces", spaces);
    route.post("/spaces", create_space);
    route.get("/spaces/{id}", space);
    route.patch("/spaces/{id}", update_space);
    route.delete("/spaces/{id}", archive_space);
    route.get("/spaces/{id}/tree", tree);
    route.get("/spaces/{id}/sources", sources);
    route.post("/spaces/{id}/sources", attach_source);
    route.delete("/sources/{id}", detach_source);
    route.get("/fs/dirs", list_dirs);
    route.get("/sources/{id}/branches", branches);
}

use super::device::auth;

pub(crate) fn installed(engine: &acp::Engine) -> bool {
    crate::install::resolve(&engine.command).is_some()
}

pub(crate) async fn engine_ready(db: &mut SqliteConnection, engine: &acp::Engine) -> Result<bool> {
    Ok(installed(engine) && probe_result(db, engine).await?["ok"] != false)
}

async fn engine_view(db: &mut SqliteConnection, engine: &acp::Engine) -> Result<Value> {
    let probe = probe_result(db, engine).await?;
    let exists = installed(engine);
    let mut view = json!({"id":engine.id(),"key":engine.key,"name":engine.name,"command":engine.command,"args":engine.args,"installed":exists,
        "status":if !exists {"missing"} else if probe["ok"] == false {"degraded"} else {"ready"},
        "status_note":probe["detail"],"install_hint":engine.install_hint(),"driver":"acp","max_processes":2,"custom":engine.custom,
        "capabilities":{"read_only_mode":engine.read_only(),"mcp_http":probe["mcp_http"],"load_session":probe["agent_capabilities"]["loadSession"]}});
    if let Some(prepare) = crate::install::last(&engine.key) {
        view["prepare"] = prepare;
    }
    Ok(view)
}

async fn probe_result(db: &mut SqliteConnection, engine: &acp::Engine) -> Result<Value> {
    let data: Option<String> =
        sqlx::query_scalar("SELECT result FROM engine_probes WHERE engine_id = ?")
            .bind(engine.probe_key())
            .fetch_optional(db)
            .await?;
    data.map_or(Ok(Value::Null), |data| store::parse(&data))
}

async fn engines(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let mut found = vec![];
    for engine in &daemon.engines {
        found.push(engine_view(&mut tx, engine).await?);
    }
    Ok(snapshot(items(found), seq, None))
}

async fn engine(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let engine = daemon.engine(&id)?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let data = engine_view(&mut tx, engine).await?;
    let version = sqlx::query_scalar(
        "SELECT coalesce((SELECT rowid FROM engine_probes WHERE engine_id = ?),0)",
    )
    .bind(engine.probe_key())
    .fetch_one(&mut *tx)
    .await?;
    Ok(snapshot(data, seq, Some(version)))
}

async fn prepare_engine(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let engine = daemon.engine(&id)?.clone();
    crate::install::prepare(std::sync::Arc::from(daemon), engine);
    Ok(json_response(
        StatusCode::ACCEPTED,
        json!({"state":"preparing"}),
    ))
}

async fn probe_session(
    engine: &acp::Engine,
    path: &Path,
    skill_dirs: &[PathBuf],
) -> anyhow::Result<(acp::Peer, Value, Value)> {
    let at = Instant::now();
    let mut peer = acp::Peer::spawn(engine, path, false)?;
    let spawn = at.elapsed().as_millis();
    let at = Instant::now();
    let caps = peer.initialize(path, false).await?;
    let timings = json!({"spawn": spawn, "initialize": at.elapsed().as_millis()});
    let dirs = if peer.supports_additional_directories() {
        skill_dirs
    } else {
        &[]
    };
    peer.session(engine, path, false, json!([]), dirs, None)
        .await?;
    Ok((peer, caps, timings))
}

async fn test_engine(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let input = req.json::<Value>().unwrap_or_else(|_| json!({}));
    if !input.is_object() {
        return Err(Error::invalid("Expected a JSON object"));
    }
    let engine = daemon.engine(&id)?;
    let (agent, space, skill_refs) = {
        let mut db = store::connection().await?;
        let agent = match input["agent_id"].as_str() {
            Some(id) => Some(store::get(&mut db, "agent", id).await?.0),
            None => None,
        };
        let space = match input["space_id"].as_str() {
            Some(id) => Some(store::get(&mut db, "space", id).await?.0),
            None => None,
        };
        let refs = match &agent {
            Some(a) => crate::skills::agent_skills(&mut db, field(a, "id")).await?,
            None => vec![],
        };
        (agent, space, refs)
    };
    let skill_dirs = crate::skills::skill_dirs(&daemon.config.data, &skill_refs);
    let tmp = tempfile::tempdir_in(&daemon.config.data)?;
    let run = async {
        let (mut peer, caps, timings) = probe_session(engine, tmp.path(), &skill_dirs).await?;
        let supports_dirs = peer.supports_additional_directories();
        let commands = if supports_dirs && !skill_dirs.is_empty() {
            peer.collect_available_commands(std::time::Duration::from_secs(3))
                .await
        } else {
            vec![]
        };
        let listed = crate::skills::skill_listing(&skill_refs, &commands, supports_dirs);
        let agent_caps = caps["agentCapabilities"].clone();
        anyhow::Ok(json!({
            "ok": true,
            "protocol_version": 1,
            "agent_capabilities": agent_caps,
            "mcp_http": agent_caps["mcpCapabilities"]["http"] == true,
            "available_commands": commands,
            "models": peer.models.response(),
            "skills": listed,
            "timings_ms": timings,
            "welcome_started": false,
        }))
    }
    .await;
    let result = match &run {
        Ok(result) => result.clone(),
        Err(error) => json!({"ok":false,"detail":error.to_string()}),
    };
    {
        let mut db = store::connection().await?;
        sqlx::query("INSERT OR REPLACE INTO engine_probes VALUES (?,?)")
            .bind(engine.probe_key())
            .bind(result.to_string())
            .execute(&mut *db)
            .await?;
    }
    let mut result = run.map_err(|error| Error::engine(error.to_string()))?;
    if let Some(agent) = agent.filter(|agent| field(agent, "engine_id") == id) {
        let started = match chat::welcome(&daemon, agent, space).await {
            Ok(started) => started,
            Err(error) if error.1 == "budget_exhausted" => false,
            Err(error) => return Err(error),
        };
        result["welcome_started"] = json!(started);
    }
    Ok(json_response(StatusCode::OK, result))
}

async fn agent_view(db: &mut SqliteConnection, daemon: &Daemon, mut data: Value) -> Result<Value> {
    data["ready"] = json!(match daemon.engine(field(&data, "engine_id")) {
        Ok(engine) => probe_result(db, engine).await?["ok"] == true && installed(engine),
        Err(_) => false,
    });
    let status = daemon.turns.status(field(&data, "id"));
    data["status"] = json!(status);
    data["doing"] = json!(match status {
        "working" => "Responding",
        "waiting" => "Waiting for permission",
        _ => "",
    });
    data["spend"] = observability::spend(db, None, data["id"].as_str()).await?;
    Ok(data)
}

async fn agents(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let mut rows = store::list(&mut tx, "agent", None).await?;
    for row in &mut rows {
        *row = agent_view(&mut tx, &daemon, row.take()).await?;
    }
    Ok(snapshot(items(rows), seq, None))
}

async fn agent(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let (data, version) = store::get(&mut tx, "agent", &id).await?;
    Ok(snapshot(
        agent_view(&mut tx, &daemon, data).await?,
        seq,
        Some(version),
    ))
}

async fn validate_agent(
    db: &mut SqliteConnection,
    daemon: &Daemon,
    data: &mut Value,
) -> Result<()> {
    required(data, "name", 40)?;
    validate_character(data)?;
    budget::validate_usd(data, "budget_monthly_usd")?;
    required(data, "role", 48)?;
    if let Some(title) = data.get("title") {
        if !title.is_null() {
            let text = title
                .as_str()
                .ok_or_else(|| Error::invalid("title must be a string"))?;
            if text.chars().count() > 80 {
                return Err(Error::invalid("title must contain at most 80 characters"));
            }
        } else {
            data["title"] = json!("");
        }
    }
    if !matches!(field(data, "access"), "edits" | "commands" | "none") {
        return Err(Error::invalid("Unknown agent access"));
    }
    for flag in ["can_lead", "can_delegate", "can_receive", "memory_on"] {
        if let Some(value) = data.get(flag)
            && !value.is_null()
            && !value.is_boolean()
        {
            return Err(Error::invalid(format!("{flag} must be a boolean")));
        }
    }
    daemon.engine(required(data, "engine_id", 60)?)?;
    if data["reports_to"].is_null() {
        data["reports_to"] = json!("human");
    }
    let Some(initial_manager) = data["reports_to"].as_str().map(str::trim) else {
        return Err(Error::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_failed",
            "reports_to must be \"human\" or an agent ID",
        ));
    };
    if initial_manager.is_empty() {
        return Err(Error::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_failed",
            "reports_to must be \"human\" or an agent ID",
        ));
    }
    let mut manager = initial_manager.to_owned();
    data["reports_to"] = json!(manager);
    let mut seen = std::collections::HashSet::from([field(data, "id").to_owned()]);
    while manager != "human" {
        if !seen.insert(manager.clone()) {
            return Err(Error::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation_failed",
                "reports_to would create a cycle",
            ));
        }
        let (parent, _) = store::get(db, "agent", &manager).await.map_err(|_| {
            Error::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation_failed",
                "reports_to must reference an existing agent or human",
            )
        })?;
        manager = match field(&parent, "reports_to") {
            "" => "human".to_owned(),
            next => next.to_owned(),
        };
    }
    if let Some(ids) = data["space_ids"].as_array() {
        for id in ids {
            store::get(
                db,
                "space",
                id.as_str()
                    .ok_or_else(|| Error::invalid("Invalid space ID"))?,
            )
            .await?;
        }
    } else {
        return Err(Error::invalid("space_ids must be an array"));
    }
    Ok(())
}

fn pick(data: &mut Value, input: &Value, keys: &[&str]) {
    for key in keys {
        if let Some(value) = input.get(key) {
            data[*key] = value.clone();
        }
    }
}

const AGENT_FIELDS: &[&str] = &[
    "name",
    "role",
    "title",
    "reports_to",
    "soul",
    "skills",
    "memory_on",
    "access",
    "engine_id",
    "space_ids",
    "can_lead",
    "can_delegate",
    "can_receive",
    "budget_monthly_usd",
    "color",
    "character",
];

fn validate_character(data: &Value) -> Result<()> {
    match &data["character"] {
        Value::Null => Ok(()),
        Value::String(c) if matches!(c.as_str(), "mechanic" | "planner" | "flyer" | "maker") => {
            Ok(())
        }
        _ => Err(Error::invalid(
            "character must be mechanic, planner, flyer or maker",
        )),
    }
}

pub const DEFAULT_SOUL: &str = "Ask what done looks like. Propose the smallest useful plan and concrete checks. Ask before consequential actions and report the evidence.";

async fn create_agent(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let input = body(&req)?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let data = create_agent_in(&mut tx, &daemon, &input).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(json_response(
        StatusCode::CREATED,
        agent_view(&mut db, &daemon, data).await?,
    ))
}

pub(crate) async fn create_agent_in(
    tx: &mut SqliteConnection,
    daemon: &Daemon,
    input: &Value,
) -> Result<Value> {
    let mut data = json!({"id":store::id("agt"),"role":"lead","title":"","reports_to":"human","soul":DEFAULT_SOUL,
        "access":"edits","skills":[],"memory_on":true,"can_lead":true,"can_receive":true,"space_ids":[],"created_at":store::now()});
    pick(&mut data, input, AGENT_FIELDS);
    validate_agent(tx, daemon, &mut data).await?;
    store::add(tx, "agent", "", &data).await?;
    link_agent(tx, &data, None).await?;
    hub::emit(tx, "node", "agent.created", &data).await?;
    Ok(data)
}

pub(crate) async fn ensure_engine_agent(
    db: &mut SqliteConnection,
    engine: &acp::Engine,
) -> Result<Value> {
    let existing: Option<String> = sqlx::query_scalar(
        "SELECT id FROM entities WHERE kind = 'agent' AND json_extract(data, '$.implicit_engine') = ?",
    )
    .bind(engine.id())
    .fetch_optional(&mut *db)
    .await?;
    if let Some(id) = existing {
        return Ok(store::get(db, "agent", &id).await?.0);
    }
    let data = json!({"id":store::id("agt"),"name":engine.name,"role":"lead","title":"","reports_to":"human",
        "soul":DEFAULT_SOUL,"access":"edits","skills":[],"memory_on":true,"can_lead":true,"can_receive":true,
        "space_ids":[],"engine_id":engine.id(),"implicit_engine":engine.id(),"created_at":store::now()});
    store::add(db, "agent", "", &data).await?;
    hub::emit(db, "node", "agent.created", &data).await?;
    Ok(data)
}

async fn engine_agent(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let engine = daemon.engine(&id)?;
    if !installed(engine) {
        return Err(Error::conflict("Engine is not installed"));
    }
    let input = match req.header("content-length") {
        None | Some("0") => json!({}),
        _ => body(&req)?,
    };
    let space = match &input["space_id"] {
        Value::Null => None,
        Value::String(space) => Some(space.clone()),
        _ => return Err(Error::invalid("space_id must be a string")),
    };
    // Verify the model before taking SQLite's writer lock or changing an existing teammate.
    let selected = if input.get("model_id").is_some() {
        let wanted = required(&input, "model_id", 256)?;
        let tmp = tempfile::tempdir_in(&daemon.config.data)?;
        let (mut peer, _, _) = probe_session(engine, tmp.path(), &[])
            .await
            .map_err(|err| Error::engine(err.to_string()))?;
        crate::model::select(&mut peer, wanted).await?;
        Some((wanted, peer.models.response()))
    } else {
        None
    };
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let mut data = ensure_engine_agent(&mut tx, engine).await?;
    let before = data.clone();
    if input.get("name").is_some() {
        data["name"] = json!(required(&input, "name", 40)?);
    }
    if let Some(character) = input.get("character") {
        data["character"] = character.clone();
        validate_character(&data)?;
    }
    if data != before {
        store::save(&mut tx, &data).await?;
        hub::emit(&mut tx, "node", "agent.updated", &data).await?;
    }
    if let Some(space) = space {
        get_space(&mut tx, &space).await?;
        let before = data.clone();
        let ids = data["space_ids"]
            .as_array_mut()
            .ok_or_else(Error::internal)?;
        if !ids.iter().any(|id| id == &space) {
            ids.push(json!(space));
            link_agent(&mut tx, &data, Some(&before)).await?;
            store::save(&mut tx, &data).await?;
        }
    }
    let reservation = if let Some((wanted, models)) = selected {
        let chat = chat::ensure(&mut tx, chat::Kind::Agent, field(&data, "id")).await?;
        let reservation = daemon.turns.reserve(&chat, &data, engine)?;
        crate::model::save_selection(&mut tx, &chat, &data, wanted, &models).await?;
        Some(reservation)
    } else {
        None
    };
    tx.commit().await?;
    if let Some(reservation) = reservation {
        daemon.peers.evict(&reservation);
    }
    hub::notify(&daemon);
    Ok(json_response(
        StatusCode::OK,
        agent_view(&mut db, &daemon, data).await?,
    ))
}

pub(crate) fn engine_installed(engine: &acp::Engine) -> bool {
    installed(engine)
}

pub(crate) async fn link_agent(
    db: &mut SqliteConnection,
    agent: &Value,
    previous: Option<&Value>,
) -> Result<()> {
    let spaces = agent["space_ids"]
        .as_array()
        .ok_or_else(|| Error::invalid("space_ids must be an array"))?;
    let old = previous.and_then(|data| data["space_ids"].as_array());
    let id = &agent["id"];
    for space in spaces
        .iter()
        .chain(old.into_iter().flatten())
        .filter_map(Value::as_str)
        .collect::<std::collections::BTreeSet<_>>()
    {
        let (mut data, _) = store::get(db, "space", space).await?;
        if let Some(ids) = data["agent_ids"].as_array_mut() {
            if spaces.iter().any(|id| id == space) && !ids.contains(id) {
                ids.push(id.clone());
            }
            if !spaces.iter().any(|id| id == space) {
                ids.retain(|other| other != id);
            }
        }
        if data["lead_agent_id"].is_null()
            && spaces.iter().any(|id| id == space)
            && agent["can_lead"] == true
        {
            data["lead_agent_id"] = id.clone();
        } else if &data["lead_agent_id"] == id
            && (!spaces.iter().any(|id| id == space) || agent["can_lead"] != true)
        {
            data["lead_agent_id"] = find_lead(db, &data, None).await?;
        }
        store::save(db, &data).await?;
    }
    Ok(())
}

async fn update_agent(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let input = body(&req)?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (before, version) = store::get(&mut tx, "agent", &id).await?;
    assert_etag(req.headers(), version)?;
    let mut after = before.clone();
    pick(&mut after, &input, AGENT_FIELDS);
    if after["engine_id"] != before["engine_id"] && !before["implicit_engine"].is_null() {
        return Err(Error::conflict(
            "An engine's built-in agent cannot change engine",
        ));
    }
    if after["engine_id"] != before["engine_id"] && daemon.turns.status(&id) != "idle" {
        return Err(Error::conflict("Agent is busy"));
    }
    validate_agent(&mut tx, &daemon, &mut after).await?;
    store::save(&mut tx, &after).await?;
    link_agent(&mut tx, &after, Some(&before)).await?;
    hub::emit(&mut tx, "node", "agent.updated", &after).await?;
    budget::reconcile(&mut tx, None, Some(&id)).await?;
    tx.commit().await?;
    if after["skills"] != before["skills"] {
        daemon.invalidate_peers();
    }
    budget::wake_waiting(std::sync::Arc::from(daemon.clone()));
    hub::notify(&daemon);
    Ok(json_response(
        StatusCode::OK,
        agent_view(&mut db, &daemon, after).await?,
    ))
}

async fn delete_agent(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    if daemon.turns.status(&id) != "idle" {
        return Err(Error::conflict("Agent is busy"));
    }
    let (agent, _) = store::get(&mut tx, "agent", &id).await?;
    if !agent["implicit_engine"].is_null() {
        return Err(Error::conflict(
            "An engine's built-in agent cannot be deleted",
        ));
    }
    let active: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM entities WHERE kind = 'session' AND json_extract(data, '$.lead_agent_id') = ?)")
        .bind(&id).fetch_one(&mut *tx).await?;
    if active {
        return Err(Error::conflict(
            "Change the lead of this agent's sessions first",
        ));
    }
    for mut child in store::list(&mut tx, "agent", None).await? {
        if child["reports_to"] == id {
            child["reports_to"] = agent["reports_to"].clone();
            store::save(&mut tx, &child).await?;
            hub::emit(&mut tx, "node", "agent.updated", &child).await?;
        }
    }
    let mut removed = agent.clone();
    removed["space_ids"] = json!([]);
    link_agent(&mut tx, &removed, Some(&agent)).await?;
    sqlx::query("DELETE FROM entities WHERE id = ?")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    hub::emit(&mut tx, "node", "agent.deleted", &json!({"id":id})).await?;
    budget::reconcile(&mut tx, None, Some(&id)).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    budget::wake_waiting(daemon.into());
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn find_lead(
    db: &mut SqliteConnection,
    space: &Value,
    explicit: Option<&str>,
) -> Result<Value> {
    let agent_ids = space["agent_ids"]
        .as_array()
        .ok_or_else(|| Error::invalid("agent_ids must be an array"))?;
    let mut first = Value::Null;
    for id in agent_ids {
        let id = id
            .as_str()
            .ok_or_else(|| Error::invalid("Invalid agent ID"))?;
        let (agent, _) = store::get(db, "agent", id).await?;
        if agent["can_lead"] == true && (first.is_null() || explicit == Some(id)) {
            first = json!(id);
        }
    }
    if explicit.is_some_and(|id| first != id) {
        return Err(Error::invalid(
            "Lead agent must be in this space and able to lead",
        ));
    }
    Ok(first)
}

pub async fn get_space(db: &mut SqliteConnection, id: &str) -> Result<(Value, i64)> {
    let value = store::get(db, "space", id).await?;
    if value.0["archived"] == true {
        return Err(Error::not_found());
    }
    Ok(value)
}

async fn spaces(req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let mut values = store::list(&mut tx, "space", None).await?;
    values.retain(|value| value["archived"] != true);
    for value in &mut values {
        value["spend"] = observability::spend(&mut tx, value["id"].as_str(), None).await?;
    }
    Ok(snapshot(items(values), seq, None))
}

async fn space(Params(id): Params<String>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let (mut space, version) = get_space(&mut tx, &id).await?;
    space["spend"] = observability::spend(&mut tx, Some(&id), None).await?;
    Ok(snapshot(space, seq, Some(version)))
}

const EMBLEM_COLORS: &[&str] = &["teal", "blue", "indigo", "orange", "slate"];

fn validate_look(space: &Value) -> Result<()> {
    if space["description"]
        .as_str()
        .is_some_and(|text| text.chars().count() > 280)
    {
        return Err(Error::invalid("description is limited to 280 characters"));
    }
    match space["color"].as_str() {
        Some(color) if !EMBLEM_COLORS.contains(&color) => Err(Error::invalid(
            "color must be teal, blue, indigo, orange or slate",
        )),
        _ => Ok(()),
    }
}

const SPACE_FIELDS: &[&str] = &[
    "name",
    "icon",
    "description",
    "color",
    "agent_ids",
    "lead_agent_id",
    "budget_monthly_usd",
];

async fn create_space(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let input = body(&req)?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let value = create_space_in(&mut tx, &input).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(json_response(StatusCode::CREATED, value))
}

pub(crate) async fn create_space_in(tx: &mut SqliteConnection, input: &Value) -> Result<Value> {
    let mut value = json!({"id":store::id("spc"),"icon":"","description":"","color":"teal","agent_ids":[],"lead_agent_id":null});
    pick(&mut value, input, SPACE_FIELDS);
    required(&value, "name", 64)?;
    validate_look(&value)?;
    budget::validate_usd(&value, "budget_monthly_usd")?;
    value["lead_agent_id"] = find_lead(tx, &value, value["lead_agent_id"].as_str()).await?;
    store::add(tx, "space", "", &value).await?;
    link_space(tx, &value, &json!({"agent_ids":[]})).await?;
    hub::emit(tx, "node", "space.created", &value).await?;
    Ok(value)
}

async fn link_space(db: &mut SqliteConnection, space: &Value, previous: &Value) -> Result<()> {
    let agents = space["agent_ids"]
        .as_array()
        .ok_or_else(|| Error::invalid("agent_ids must be an array"))?;
    for id in agents
        .iter()
        .chain(previous["agent_ids"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .collect::<std::collections::BTreeSet<_>>()
    {
        let (mut agent, _) = store::get(db, "agent", id).await?;
        let space_id = &space["id"];
        let ids = agent["space_ids"]
            .as_array_mut()
            .ok_or_else(Error::internal)?;
        ids.retain(|value| value != space_id);
        if agents.contains(&json!(id)) {
            ids.push(space_id.clone());
        }
        store::save(db, &agent).await?;
    }
    Ok(())
}

async fn update_space(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let input = body(&req)?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (before, version) = get_space(&mut tx, &id).await?;
    assert_etag(req.headers(), version)?;
    let mut after = before.clone();
    pick(&mut after, &input, SPACE_FIELDS);
    required(&after, "name", 64)?;
    validate_look(&after)?;
    budget::validate_usd(&after, "budget_monthly_usd")?;
    let explicit = input["lead_agent_id"].as_str().or_else(|| {
        let current = &before["lead_agent_id"];
        after["agent_ids"]
            .as_array()
            .filter(|ids| ids.contains(current))
            .and_then(|_| current.as_str())
    });
    after["lead_agent_id"] = find_lead(&mut tx, &after, explicit).await?;
    store::save(&mut tx, &after).await?;
    link_space(&mut tx, &after, &before).await?;
    hub::emit(&mut tx, "node", "space.updated", &after).await?;
    budget::reconcile(&mut tx, Some(&id), None).await?;
    tx.commit().await?;
    budget::wake_waiting(std::sync::Arc::from(daemon.clone()));
    hub::notify(&daemon);
    Ok(json_response(StatusCode::OK, after))
}

async fn archive_space(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut data, _) = get_space(&mut tx, &id).await?;
    data["archived"] = json!(true);
    store::save(&mut tx, &data).await?;
    hub::emit(&mut tx, "node", "space.archived", &json!({"id":id})).await?;
    budget::reconcile(&mut tx, Some(&id), None).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn sources(Params(id): Params<String>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    get_space(&mut tx, &id).await?;
    Ok(snapshot(
        items(store::list(&mut tx, "source", Some(&id)).await?),
        seq,
        None,
    ))
}

async fn attach_source(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let input = body(&req)?;
    let kind = required(&input, "kind", 16)?;
    let name = required(&input, "name", 128)?;
    let mut data = json!({"id":store::id("src"),"kind":kind,"name":name,"space_id":id});
    match kind {
        "repo" | "folder" | "doc" => {
            let path = required(&input, "path", 4096)?;
            let mut path = match path.strip_prefix("~/") {
                Some(rest) => PathBuf::from(
                    std::env::var_os("HOME").ok_or_else(|| Error::invalid("HOME is not set"))?,
                )
                .join(rest),
                None => PathBuf::from(path),
            };
            if !path.is_absolute() {
                return Err(Error::invalid("The source path must be absolute"));
            }
            path = path
                .canonicalize()
                .map_err(|_| Error::invalid("Source path does not exist"))?;
            if kind == "repo" {
                path = PathBuf::from(git(&path, &["rev-parse", "--show-toplevel"]).await?);
                data["base_branch"] = json!(git(&path, &["branch", "--show-current"]).await?);
                data["remote_url"] = json!(git(&path, &["remote", "get-url", "origin"]).await.ok());
            } else if (kind == "folder" && !path.is_dir()) || (kind == "doc" && !path.is_file()) {
                return Err(Error::invalid("The source path has the wrong file type"));
            }
            data["path"] = json!(path);
        }
        "link" => {
            let url = required(&input, "url", 4096)?;
            if !url::Url::parse(url).is_ok_and(|url| matches!(url.scheme(), "http" | "https")) {
                return Err(Error::invalid("Enter an HTTP(S) URL"));
            }
            data["url"] = json!(url);
        }
        _ => return Err(Error::invalid("Unknown source kind")),
    }
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    get_space(&mut tx, &id).await?;
    store::add(&mut tx, "source", &id, &data).await?;
    hub::emit(&mut tx, &format!("space:{id}"), "source.attached", &data).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(json_response(StatusCode::CREATED, data))
}

async fn list_dirs(req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let home =
        PathBuf::from(std::env::var_os("HOME").ok_or_else(|| Error::invalid("HOME is not set"))?);
    let path = match super::query(&req, "path").filter(|path| !path.trim().is_empty()) {
        None => home,
        Some(path) => match path.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None if path == "~" => home,
            None => PathBuf::from(path),
        },
    };
    if !path.is_absolute() {
        return Err(Error::invalid("The path must be absolute"));
    }
    let path = path
        .canonicalize()
        .map_err(|_| Error::invalid("Directory does not exist"))?;
    let mut entries = Vec::new();
    let mut read = tokio::fs::read_dir(&path)
        .await
        .map_err(|_| Error::invalid("Directory cannot be read"))?;
    while let Ok(Some(entry)) = read.next_entry().await {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !entry.metadata().await.is_ok_and(|meta| meta.is_dir()) {
            continue;
        }
        let repo = entry.path().join(".git").exists();
        entries.push(json!({"name":name,"is_repo":repo}));
    }
    entries.sort_by_key(|entry| entry["name"].as_str().unwrap_or_default().to_lowercase());
    Ok(json_response(
        StatusCode::OK,
        json!({"path":path,"parent":path.parent(),"is_repo":path.join(".git").exists(),"entries":entries}),
    ))
}

async fn detach_source(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let _paths = daemon.terminal_paths.lock().await;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (source, _) = store::get(&mut tx, "source", &id).await?;
    let active: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM entities WHERE kind = 'worktree' AND parent = ?)",
    )
    .bind(&id)
    .fetch_one(&mut *tx)
    .await?;
    if active {
        return Err(Error::conflict("Source has an active worktree"));
    }
    sqlx::query("DELETE FROM entities WHERE id = ?")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    hub::emit(
        &mut tx,
        &format!("space:{}", field(&source, "space_id")),
        "source.detached",
        &json!({"id":id}),
    )
    .await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(StatusCode::NO_CONTENT.into_response())
}

pub async fn git(path: &Path, args: &[&str]) -> Result<String> {
    git_for(path, args, 20).await
}

pub async fn git_for(path: &Path, args: &[&str], seconds: u64) -> Result<String> {
    let out = crate::exec::run("git", args, path, seconds, true).await;
    if !out.ok {
        return Err(Error::invalid(out.stderr.trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

async fn branches(Params(id): Params<String>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let (source, worktrees, seq) = {
        let mut db = store::connection().await?;
        let mut tx = db.begin().await?;
        let seq = store::head(&mut tx).await?;
        (
            store::get(&mut tx, "source", &id).await?.0,
            store::list(&mut tx, "worktree", Some(&id)).await?,
            seq,
        )
    };
    if source["kind"] != "repo" {
        return Err(Error::invalid("Source is not a Git repository"));
    }
    let path = Path::new(field(&source, "path"));
    let current = git(path, &["branch", "--show-current"]).await?;
    let refs = git(
        path,
        &["for-each-ref", "--format=%(refname:short)", "refs/heads"],
    )
    .await?;
    let branches = refs.lines().map(|name| {
        let worktree = worktrees.iter().find(|item| item["branch"] == name && item["external"] != true && item["state"] == "active");
        json!({"name":name,"current":name == current,"branch":name,"worktree_id":worktree.map(|value| value["id"].clone())})
    }).collect::<Vec<_>>();
    Ok(snapshot(
        json!({"items":branches,"current_branch":current,"current":current,"checked_out_branch":current}),
        seq,
        None,
    ))
}

async fn tree(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let (mut space, _) = get_space(&mut tx, &id).await?;
    space["spend"] = observability::spend(&mut tx, Some(&id), None).await?;
    let mut sessions = store::list(&mut tx, "session", Some(&id)).await?;
    for session in &mut sessions {
        *session = super::session::summary(&mut tx, &daemon, session.take()).await?;
    }
    let mut repos = vec![];
    let mut other = vec![];
    for source in store::list(&mut tx, "source", Some(&id)).await? {
        if source["kind"] != "repo" {
            other.push(source);
            continue;
        }
        let mut worktrees = store::list(&mut tx, "worktree", Some(field(&source, "id"))).await?;
        for worktree in &mut worktrees {
            let id = worktree["id"].clone();
            worktree["sessions"] = json!(
                sessions
                    .iter()
                    .filter(|session| session["worktree_id"] == id)
                    .collect::<Vec<_>>()
            );
        }
        repos.push(json!({"source":source,"worktrees":worktrees}));
    }
    let loose = sessions
        .into_iter()
        .filter(|session| session["worktree_id"].is_null())
        .collect::<Vec<_>>();
    Ok(snapshot(
        json!({"space":space,"repos":repos,"other_sources":other,"loose_sessions":loose}),
        seq,
        None,
    ))
}
