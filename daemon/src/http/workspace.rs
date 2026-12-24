use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::http::StatusCode;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::{Error, Result, assert_etag, body, json_response, required, snapshot};
use crate::{
    Daemon, acp, budget, chat, hub, identity, observability,
    store::{self, field, items},
};

pub fn routes(route: &mut Router) {
    route.get("/engines", engines);
    route.get("/engines/{id}", engine);
    route.post("/engines/{id}/test", test_engine);
    route.post("/engines/{id}/prepare", prepare_engine);
    route.post("/engines/{id}/agent", engine_agent);
    super::identity::routes(route);
    route.get("/agents", agents);
    route.post("/agents", create_agent);
    route.get("/agents/{id}", agent);
    route.patch("/agents/{id}", update_agent);
    route.post("/agents/{id}/archive", archive_agent);
    route.post("/agents/{id}/restore", restore_agent);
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

pub(crate) async fn probe_session(
    engine: &acp::Engine,
    path: &Path,
    skill_dirs: &[PathBuf],
) -> anyhow::Result<(acp::Peer, Value, Value)> {
    probe_session_with_auth(engine, path, skill_dirs, None).await
}

pub(crate) async fn probe_session_with_auth(
    engine: &acp::Engine,
    path: &Path,
    skill_dirs: &[PathBuf],
    auth: Option<&acp::EngineAuth>,
) -> anyhow::Result<(acp::Peer, Value, Value)> {
    let at = Instant::now();
    let mut peer = acp::Peer::spawn_with_auth(engine, path, false, auth)?;
    let spawn = at.elapsed().as_millis();
    let at = Instant::now();
    let caps = peer.initialize(path, false).await?;
    peer.authenticate(auth).await?;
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
            Some(a) => {
                crate::skills::agent_skills_for(
                    &mut db,
                    field(a, "id"),
                    crate::mcp::harness_of(&engine.key),
                )
                .await?
            }
            None => vec![],
        };
        (agent, space, refs)
    };
    let engine_auth = daemon.apikeys.engine_auth(&engine.key).map_err(|err| {
        Error::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "keychain_unavailable",
            err.to_string(),
        )
    })?;
    let skill_dirs = crate::skills::skill_dirs(&daemon.config.data, &skill_refs);
    let tmp = tempfile::tempdir_in(&daemon.config.data)?;
    let run = async {
        let (mut peer, caps, timings) =
            probe_session_with_auth(engine, tmp.path(), &skill_dirs, engine_auth.as_ref()).await?;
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
    let mut result = run.map_err(|error| match error.downcast_ref::<acp::AuthRequired>() {
        Some(auth) => Error::new(StatusCode::BAD_GATEWAY, "auth_required", auth.to_string()),
        None => Error::engine(error.to_string()),
    })?;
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
    data["identity_folder"] = json!(identity::root(&daemon.config.data)?.join(field(&data, "id")));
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
    let kind = if super::query(&req, "archived").as_deref() == Some("true") {
        "archived_agent"
    } else {
        "agent"
    };
    let mut rows = store::list(&mut tx, kind, None).await?;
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
    validate_reporting(db, data).await?;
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

async fn validate_reporting(db: &mut SqliteConnection, data: &mut Value) -> Result<()> {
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
        let (parent, _) = match store::get(db, "agent", &manager).await {
            Err(error) if error.1 == "not_found" => {
                return Err(Error::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "validation_failed",
                    "reports_to must reference an existing agent or human",
                ));
            }
            result => result?,
        };
        manager = match field(&parent, "reports_to") {
            "" => "human".to_owned(),
            next => next.to_owned(),
        };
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

async fn create_agent(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let input = body(&req)?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let level = input
        .get("access_level")
        .map(crate::access::parse_level)
        .transpose()?;
    if level == Some("plan")
        && !daemon
            .engine(required(&input, "engine_id", 60)?)?
            .read_only()
    {
        return Err(crate::turn::read_only_unsupported());
    }
    let data = create_agent_in(&mut tx, &daemon, &input).await?;
    if let Some(level) = level {
        let mut chat = chat::ensure(&mut tx, chat::Kind::Agent, field(&data, "id")).await?;
        chat.data["access"] = json!(level);
        store::save(&mut tx, &chat.data).await?;
    }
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
    let mut data = json!({"id":store::id("agt"),"role":"lead","title":"","reports_to":"human",
        "access":"edits","skills":[],"memory_on":true,"can_lead":true,"can_receive":true,"space_ids":[],"created_at":store::now()});
    pick(&mut data, input, AGENT_FIELDS);
    if let Some(soul) = input.get("soul") {
        identity::Name::Soul.validate(soul)?;
    }
    validate_agent(tx, daemon, &mut data).await?;
    identity::provision(&daemon.config.data, &mut data).await?;
    store::add(tx, "agent", "", &data).await?;
    link_agent(tx, &data, None).await?;
    hub::emit(tx, "node", "agent.created", &data).await?;
    Ok(data)
}

pub(crate) async fn ensure_engine_agent(
    db: &mut SqliteConnection,
    daemon: &Daemon,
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
    let mut data = json!({"id":store::id("agt"),"name":engine.name,"role":"lead","title":"","reports_to":"human",
        "access":"edits","skills":[],"memory_on":true,"can_lead":true,"can_receive":true,
        "space_ids":[],"engine_id":engine.id(),"implicit_engine":engine.id(),"created_at":store::now()});
    identity::provision(&daemon.config.data, &mut data).await?;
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
        let engine_auth = daemon.apikeys.engine_auth(&engine.key).map_err(|err| {
            Error::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "keychain_unavailable",
                err.to_string(),
            )
        })?;
        let tmp = tempfile::tempdir_in(&daemon.config.data)?;
        let (mut peer, _, _) =
            probe_session_with_auth(engine, tmp.path(), &[], engine_auth.as_ref())
                .await
                .map_err(|err| Error::engine(err.to_string()))?;
        crate::model::select(&mut peer, wanted).await?;
        Some((wanted, peer.models.response()))
    } else {
        None
    };
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let mut data = ensure_engine_agent(&mut tx, &daemon, engine).await?;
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
    let soul = input
        .get("soul")
        .map(|text| {
            Ok::<_, Error>((
                super::identity::precondition(req.headers())?,
                identity::Name::Soul.validate(text)?,
            ))
        })
        .transpose()?;
    if soul.is_none() {
        assert_etag(req.headers(), version)?;
    }
    let mut after = before.clone();
    pick(&mut after, &input, AGENT_FIELDS);
    if input.get("reports_to").is_some() {
        after.as_object_mut().unwrap().remove("archived_managers");
    }
    if soul.is_some() {
        after["soul"] = before["soul"].clone();
    }
    if after["engine_id"] != before["engine_id"] {
        if daemon.turns.status(&id) != "idle" {
            return Err(Error::conflict("Agent is busy"));
        }
        // It no longer backs its old engine; that engine gets a fresh built-in agent when next needed.
        after["implicit_engine"] = Value::Null;
    }
    validate_agent(&mut tx, &daemon, &mut after).await?;
    let changed = if let Some((expected, text)) = soul {
        let folder = identity::folder(&daemon.config.data, &id)?;
        identity::save(&folder, identity::Name::Soul, expected, text, &mut after)
            .await?
            .1
    } else {
        vec![]
    };
    store::save(&mut tx, &after).await?;
    link_agent(&mut tx, &after, Some(&before)).await?;
    identity::announce(&mut tx, &after, &changed, None).await?;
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

async fn check_removal(db: &mut SqliteConnection, daemon: &Daemon, agent: &Value) -> Result<()> {
    let id = field(agent, "id");
    if daemon.turns.status(id) != "idle" {
        return Err(Error::conflict("Agent is busy"));
    }

    if !agent["implicit_engine"].is_null() {
        return Err(Error::conflict(
            "An engine's built-in agent cannot be archived or deleted",
        ));
    }
    let home: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM entities WHERE kind = 'home' AND json_extract(data, '$.agent_id') = ?)")
        .bind(id).fetch_one(&mut *db).await?;
    if home {
        return Err(Error::conflict(
            "The home agent cannot be archived or deleted",
        ));
    }
    let active: bool = sqlx::query_scalar("SELECT EXISTS (
        SELECT 1 FROM entities s WHERE s.kind='session' AND json_extract(s.data,'$.lead_agent_id')=?
        AND NOT EXISTS (SELECT 1 FROM entities r WHERE r.kind='routine' AND json_extract(r.data,'$.session_id')=s.id)
    )").bind(id).fetch_one(&mut *db).await?;
    if active {
        return Err(Error::conflict(
            "Change the lead of this agent's sessions first",
        ));
    }
    Ok(())
}

async fn archive_agent(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    set_archived(daemon, id, req, true).await
}
async fn restore_agent(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    set_archived(daemon, id, req, false).await
}

async fn set_archived(
    daemon: Inject<Daemon>,
    id: String,
    req: Request,
    archived: bool,
) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    // Existing dispatch and assignment paths only resolve active entities of kind agent.
    let (from, to) = if archived {
        ("agent", "archived_agent")
    } else {
        ("archived_agent", "agent")
    };
    let (mut agent, _) = store::get(&mut tx, from, &id).await?;
    if archived {
        check_removal(&mut tx, &daemon, &agent).await?;
        let mut children = store::list(&mut tx, "agent", None).await?;
        children.extend(store::list(&mut tx, "archived_agent", None).await?);
        for mut child in children {
            if child["reports_to"] == id {
                // Nested archives append fallbacks after the agent's original manager.
                let mut managers = child["archived_managers"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                managers.push(json!(id));
                child["archived_managers"] = json!(managers);
                child["reports_to"] = agent["reports_to"].clone();
                store::save(&mut tx, &child).await?;
                hub::emit(&mut tx, "node", "agent.updated", &child).await?;
            }
        }
        let mut removed = agent.clone();
        removed["space_ids"] = json!([]);
        link_agent(&mut tx, &removed, Some(&agent)).await?;
    } else {
        validate_agent(&mut tx, &daemon, &mut agent).await?;
    }
    agent["archived"] = json!(archived);
    sqlx::query("UPDATE entities SET kind=?, data=?, version=version+1 WHERE id=?")
        .bind(to)
        .bind(agent.to_string())
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    if !archived {
        update_archived_manager_links(&mut tx, &id, true).await?;
        link_agent(&mut tx, &agent, None).await?;
    }
    hub::emit(&mut tx, "node", "agent.updated", &agent).await?;
    let view = agent_view(&mut tx, &daemon, agent).await?;
    tx.commit().await?;
    daemon.invalidate_peers();
    hub::notify(&daemon);
    Ok(json_response(StatusCode::OK, view))
}

async fn update_archived_manager_links(
    db: &mut SqliteConnection,
    id: &str,
    restore: bool,
) -> Result<()> {
    let mut children = store::list(db, "agent", None).await?;
    children.extend(store::list(db, "archived_agent", None).await?);
    for mut child in children {
        let Some(mut managers) = child["archived_managers"].as_array().cloned() else {
            continue;
        };
        let Some(index) = managers.iter().position(|manager| manager == id) else {
            continue;
        };
        if restore {
            let fallback = std::mem::replace(&mut child["reports_to"], json!(id));
            match validate_reporting(db, &mut child).await {
                Ok(()) => managers.truncate(index),
                Err(error) if error.1 == "validation_failed" => {
                    child["reports_to"] = fallback;
                    managers.remove(index);
                }
                Err(error) => return Err(error),
            }
        } else {
            managers.remove(index);
        }
        if managers.is_empty() {
            child.as_object_mut().unwrap().remove("archived_managers");
        } else {
            child["archived_managers"] = json!(managers);
        }
        store::save(db, &child).await?;
        hub::emit(db, "node", "agent.updated", &child).await?;
    }
    Ok(())
}

async fn delete_agent(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    if super::query(&req, "confirm").as_deref() != Some("true") {
        return Err(Error::conflict(
            "Archive the agent and confirm permanent deletion",
        ));
    }
    match store::get(&mut tx, identity::PURGE_KIND, &id).await {
        Ok(_) => {
            identity::finish_purge(&mut tx, &daemon.config.data, &id).await?;
            tx.commit().await?;
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
        Err(error) if error.1 == "not_found" => {}
        Err(error) => return Err(error),
    }
    let (agent, _) = store::get(&mut tx, "archived_agent", &id).await?;
    check_removal(&mut tx, &daemon, &agent).await?;
    let owns_routines: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM entities WHERE kind='routine' AND json_extract(data,'$.agent_id')=?)",
    )
    .bind(&id)
    .fetch_one(&mut *tx)
    .await?;
    if owns_routines {
        return Err(Error::conflict(
            "Reassign this agent's routines before deleting it",
        ));
    }
    identity::folder(&daemon.config.data, &id)?;
    update_archived_manager_links(&mut tx, &id, false).await?;
    let notes: Vec<(i64, String)> =
        sqlx::query_as("SELECT rowid,data FROM entities WHERE kind='memory' AND (parent=?1 OR (json_extract(data,'$.saved_by')=?1 AND json_extract(data,'$.review') IN ('pending','rejected','invalidated')))")
            .bind(format!("agent:{id}"))
            .fetch_all(&mut *tx)
            .await?;
    for (row, note) in notes {
        crate::memory::remove(&mut tx, row, &store::parse(&note)?).await?;
    }
    sqlx::query(
        "DELETE FROM entities WHERE id = ?1 OR (kind='instruction_proposal' AND parent=?1)",
    )
    .bind(&id)
    .execute(&mut *tx)
    .await?;
    hub::emit(&mut tx, "node", "agent.deleted", &json!({"id":id})).await?;
    budget::reconcile(&mut tx, None, Some(&id)).await?;
    store::add(&mut tx, identity::PURGE_KIND, "", &json!({"id":id})).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    budget::wake_waiting(daemon.clone().into());
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    identity::finish_purge(&mut tx, &daemon.config.data, &id).await?;
    tx.commit().await?;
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

/// Picking a lead from outside the space adds it to the space.
pub(crate) async fn join_space(
    db: &mut SqliteConnection,
    space: &mut Value,
    agent: &str,
) -> Result<()> {
    let previous = space.clone();
    let ids = space["agent_ids"]
        .as_array_mut()
        .ok_or_else(Error::internal)?;
    if ids.iter().any(|id| id == agent) {
        return Ok(());
    }
    ensure_can_lead(db, agent).await?;
    ids.push(json!(agent));
    space["lead_agent_id"] = find_lead(db, space, space["lead_agent_id"].as_str()).await?;
    store::save(db, space).await?;
    link_space(db, space, &previous).await?;
    hub::emit(db, "node", "space.updated", space).await?;
    Ok(())
}

pub(crate) async fn ensure_can_lead(db: &mut SqliteConnection, agent: &str) -> Result<()> {
    match store::get(db, "agent", agent).await {
        Ok((agent, _)) if agent["can_lead"] == true => Ok(()),
        _ => Err(Error::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "outside_space",
            "Pick an agent that can lead",
        )),
    }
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

const CLONE_TIMEOUT_SECS: u64 = 120;
const CLONE_MAX_BYTES: u64 = 1024 * 1024 * 1024; // 1 GiB

pub(crate) fn validate_clone_url(raw: &str) -> Result<()> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || trimmed.chars().any(char::is_whitespace)
        || trimmed.contains('\0')
    {
        return Err(Error::invalid("Enter a valid Git SSH or HTTPS URL"));
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("ext::") || lower.contains("fd::") || lower.starts_with("file:") {
        return Err(Error::invalid(
            "Only HTTPS, HTTP, SSH, and git:// repository URLs are allowed",
        ));
    }
    if let Ok(parsed) = url::Url::parse(trimmed) {
        if matches!(parsed.scheme(), "https" | "http" | "ssh" | "git") && parsed.has_host() {
            return Ok(());
        }
        return Err(Error::invalid(
            "Only HTTPS, HTTP, SSH, and git:// repository URLs are allowed",
        ));
    }
    // SCP-style SSH syntax: [user@]host:owner/repo(.git)
    if let Some((host_part, path_part)) = trimmed.split_once(':') {
        let valid_host = !host_part.is_empty()
            && !host_part.contains('/')
            && !host_part.starts_with('-')
            && !path_part.is_empty()
            && !path_part.starts_with(':');
        if valid_host {
            return Ok(());
        }
    }
    Err(Error::invalid("Enter a valid Git SSH or HTTPS URL"))
}

pub(crate) fn redact_url(raw: &str) -> String {
    if let Ok(mut parsed) = url::Url::parse(raw.trim())
        && (!parsed.username().is_empty() || parsed.password().is_some())
    {
        let _ = parsed.set_username("");
        let _ = parsed.set_password(None);
        return parsed.to_string();
    }
    raw.trim().to_owned()
}

pub(crate) fn redact_credentials(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find("://") {
        let scheme_end = pos + 3;
        out.push_str(&rest[..scheme_end]);
        rest = &rest[scheme_end..];
        let token_end = rest
            .find(|c: char| c.is_whitespace() || matches!(c, '\'' | '"' | ')' | ']' | '>'))
            .unwrap_or(rest.len());
        let segment = &rest[..token_end];
        let slash = segment.find('/').unwrap_or(segment.len());
        if let Some(at) = segment[..slash].rfind('@') {
            out.push_str("[REDACTED]@");
            out.push_str(&segment[at + 1..]);
        } else {
            out.push_str(segment);
        }
        rest = &rest[token_end..];
    }
    out.push_str(rest);
    out
}

fn dir_size_bytes(path: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                stack.push(entry.path());
            } else {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

fn expand_home_path(raw: &str) -> Result<PathBuf> {
    let path = match raw.strip_prefix("~/") {
        Some(rest) => PathBuf::from(
            std::env::var_os("HOME").ok_or_else(|| Error::invalid("HOME is not set"))?,
        )
        .join(rest),
        None => PathBuf::from(raw),
    };
    if !path.is_absolute() {
        return Err(Error::invalid("The source path must be absolute"));
    }
    Ok(path)
}

fn sanitize_repo_slug(name: &str) -> String {
    let slug: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let slug = slug.trim_matches(|c| c == '-' || c == '.');
    if slug.is_empty() {
        "repo".to_owned()
    } else {
        slug.to_owned()
    }
}

async fn resolve_new_repo_dest(daemon: &Daemon, input: &Value, name: &str) -> Result<PathBuf> {
    if let Some(raw) = input["path"]
        .as_str()
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        if raw.chars().count() > 4096 {
            return Err(Error::invalid("path is too long"));
        }
        let dest = expand_home_path(raw)?;
        if dest.exists() {
            return Err(Error::conflict("Destination path already exists"));
        }
        if let Some(parent) = dest.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|_| Error::invalid("Cannot create destination parent directory"))?;
        }
        return Ok(dest);
    }
    let root = daemon.config.data.join("repos");
    tokio::fs::create_dir_all(&root).await?;
    let slug = sanitize_repo_slug(name);
    let candidate = root.join(&slug);
    if !candidate.exists() {
        return Ok(candidate);
    }
    Ok(root.join(format!("{slug}-{}", store::id("r"))))
}

struct DirCleanup(Option<PathBuf>);

impl DirCleanup {
    fn new(path: PathBuf) -> Self {
        Self(Some(path))
    }
    fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for DirCleanup {
    fn drop(&mut self) {
        if let Some(dir) = self.0.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

pub(crate) async fn guarded_git_clone(
    url: &str,
    dest: &Path,
    timeout_secs: u64,
    max_bytes: u64,
) -> Result<()> {
    validate_clone_url(url)?;
    if dest.exists() {
        return Err(Error::conflict("Destination path already exists"));
    }
    let mut cleanup = DirCleanup::new(dest.to_path_buf());
    let mut cmd = tokio::process::Command::new("git");
    cmd.args([
        "-c",
        "protocol.ext.allow=never",
        "-c",
        "protocol.file.allow=never",
        "-c",
        "protocol.https.allow=always",
        "-c",
        "protocol.http.allow=always",
        "-c",
        "protocol.ssh.allow=always",
        "-c",
        "protocol.git.allow=always",
        "clone",
        "--no-recurse-submodules",
        "--",
        url,
    ])
    .arg(dest)
    .env("GIT_TERMINAL_PROMPT", "0")
    .env("GIT_ASKPASS", "")
    .stdin(std::process::Stdio::null())
    .stdout(std::process::Stdio::null())
    .stderr(std::process::Stdio::piped())
    .kill_on_drop(true);
    if std::env::var_os("GIT_SSH_COMMAND").is_none() {
        cmd.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
    }
    let mut child = cmd
        .spawn()
        .map_err(|err| Error::invalid(format!("Failed to start git clone: {err}")))?;
    let mut stderr_pipe = child.stderr.take();
    let stderr_task = laravel::task::spawn(async move {
        let mut buf = Vec::new();
        if let Some(ref mut pipe) = stderr_pipe {
            use tokio::io::AsyncReadExt;
            let mut chunk = [0u8; 4096];
            while let Ok(n) = pipe.read(&mut chunk).await {
                if n == 0 {
                    break;
                }
                if buf.len() < 64 * 1024 {
                    let take = n.min(64 * 1024 - buf.len());
                    buf.extend_from_slice(&chunk[..take]);
                }
            }
        }
        String::from_utf8_lossy(&buf).into_owned()
    });
    let deadline = Instant::now() + std::time::Duration::from_secs(timeout_secs);
    let mut next_size_check = Instant::now() + std::time::Duration::from_secs(1);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => {
                let now = Instant::now();
                if now >= deadline {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    break Err(Error::invalid("Git clone timed out"));
                }
                if now >= next_size_check {
                    next_size_check = now + std::time::Duration::from_secs(1);
                    let probe = dest.to_path_buf();
                    let size = tokio::task::spawn_blocking(move || {
                        if probe.exists() {
                            dir_size_bytes(&probe)
                        } else {
                            0
                        }
                    })
                    .await
                    .unwrap_or(0);
                    if size > max_bytes {
                        let _ = child.kill().await;
                        let _ = child.wait().await;
                        break Err(Error::invalid("Repository exceeds the clone size limit"));
                    }
                }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            Err(err) => {
                let _ = child.kill().await;
                break Err(Error::invalid(format!("Git clone failed: {err}")));
            }
        }
    };
    let raw_stderr = stderr_task.await.unwrap_or_default();
    let status = status?;
    if !status.success() {
        let clean = redact_credentials(raw_stderr.trim());
        return Err(Error::invalid(if clean.is_empty() {
            "Git clone failed".to_owned()
        } else {
            clean
        }));
    }
    let probe = dest.to_path_buf();
    let final_size = tokio::task::spawn_blocking(move || dir_size_bytes(&probe))
        .await
        .unwrap_or(0);
    if final_size > max_bytes {
        return Err(Error::invalid("Repository exceeds the clone size limit"));
    }
    let clean_url = redact_url(url);
    if clean_url != url.trim() {
        let _ = git(dest, &["remote", "set-url", "origin", &clean_url]).await;
    }
    cleanup.disarm();
    Ok(())
}

async fn create_new_repo(dest: &Path, name: &str, branch: &str) -> Result<()> {
    if dest.exists() {
        return Err(Error::conflict("Destination path already exists"));
    }
    let mut cleanup = DirCleanup::new(dest.to_path_buf());
    tokio::fs::create_dir_all(dest)
        .await
        .map_err(|_| Error::invalid("Cannot create repository directory"))?;
    git(dest, &["init", "-b", branch]).await?;
    tokio::fs::write(dest.join("README.md"), format!("# {name}\n")).await?;
    git(dest, &["add", "README.md"]).await?;
    git(
        dest,
        &[
            "-c",
            "user.name=Legos Studio",
            "-c",
            "user.email=studio@legos.local",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--no-verify",
            "-m",
            "Initial commit",
        ],
    )
    .await?;
    cleanup.disarm();
    Ok(())
}

async fn detect_base_branch(repo: &Path) -> String {
    if let Ok(branch) = git(repo, &["branch", "--show-current"]).await
        && !branch.is_empty()
    {
        return branch;
    }
    if let Ok(branch) = git(repo, &["symbolic-ref", "--short", "HEAD"]).await
        && !branch.is_empty()
    {
        return branch;
    }
    "main".to_owned()
}

/// Path, base branch and redacted origin of the git repo that contains `path`.
pub async fn local_repo(raw: &str) -> Result<Value> {
    let path = expand_home_path(raw)?
        .canonicalize()
        .map_err(|_| Error::invalid("Source path does not exist"))?;
    let top = PathBuf::from(git(&path, &["rev-parse", "--show-toplevel"]).await?);
    let remote = git(&top, &["remote", "get-url", "origin"]).await.ok();
    Ok(
        json!({"path":top,"base_branch":detect_base_branch(&top).await,
        "remote_url":remote.map(|url| redact_url(&url))}),
    )
}

pub async fn save_source(tx: &mut SqliteConnection, space: &str, data: &Value) -> Result<()> {
    store::add(tx, "source", space, data).await?;
    hub::emit(tx, &format!("space:{space}"), "source.attached", data).await?;
    Ok(())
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
    let mode = input["mode"].as_str().unwrap_or("local");
    if kind == "repo" && !matches!(mode, "local" | "clone" | "create") {
        return Err(Error::invalid("mode must be local, clone, or create"));
    }
    {
        let mut db = store::connection().await?;
        get_space(&mut db, &id).await?;
    }
    let mut data = json!({"id":store::id("src"),"kind":kind,"name":name,"space_id":id});
    let mut created_cleanup: Option<DirCleanup> = None;
    match kind {
        "repo" if mode == "clone" => {
            let url = required(&input, "url", 4096)?;
            validate_clone_url(url)?;
            let dest = resolve_new_repo_dest(&daemon, &input, name).await?;
            guarded_git_clone(url, &dest, CLONE_TIMEOUT_SECS, CLONE_MAX_BYTES).await?;
            created_cleanup = Some(DirCleanup::new(dest.clone()));
            let path = dest
                .canonicalize()
                .map_err(|_| Error::invalid("Cloned repository path does not exist"))?;
            data["base_branch"] = json!(detect_base_branch(&path).await);
            data["remote_url"] = json!(redact_url(url));
            data["path"] = json!(path);
        }
        "repo" if mode == "create" => {
            let branch = input["base_branch"]
                .as_str()
                .map(str::trim)
                .filter(|b| !b.is_empty())
                .unwrap_or("main");
            if branch.starts_with('-') || branch.len() > 255 {
                return Err(Error::invalid("Invalid branch name"));
            }
            let dest = resolve_new_repo_dest(&daemon, &input, name).await?;
            create_new_repo(&dest, name, branch).await?;
            created_cleanup = Some(DirCleanup::new(dest.clone()));
            let path = dest
                .canonicalize()
                .map_err(|_| Error::invalid("Created repository path does not exist"))?;
            data["base_branch"] = json!(detect_base_branch(&path).await);
            data["remote_url"] = Value::Null;
            data["path"] = json!(path);
        }
        "repo" | "folder" | "doc" => {
            let raw = required(&input, "path", 4096)?;
            if kind == "repo" {
                let found = local_repo(raw).await?;
                data["path"] = found["path"].clone();
                data["base_branch"] = found["base_branch"].clone();
                data["remote_url"] = found["remote_url"].clone();
            } else {
                let path = expand_home_path(raw)?
                    .canonicalize()
                    .map_err(|_| Error::invalid("Source path does not exist"))?;
                if (kind == "folder" && !path.is_dir()) || (kind == "doc" && !path.is_file()) {
                    return Err(Error::invalid("The source path has the wrong file type"));
                }
                data["path"] = json!(path);
            }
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
    save_source(&mut tx, &id, &data).await?;
    tx.commit().await?;
    if let Some(ref mut guard) = created_cleanup {
        guard.disarm();
    }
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
    let worktrees = store::list(&mut tx, "worktree", Some(&id)).await?;
    if worktrees.iter().any(worktree_live) {
        return Err(Error::conflict("Source has an active worktree"));
    }
    if !worktrees.is_empty() {
        sqlx::query("DELETE FROM entities WHERE kind = 'worktree' AND parent = ?")
            .bind(&id)
            .execute(&mut *tx)
            .await?;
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

pub(crate) async fn common_dir(repo: &Path) -> Option<PathBuf> {
    let args = ["rev-parse", "--git-common-dir"];
    let out = crate::exec::run("git", &args, repo, 20, false).await;
    out.ok
        .then(|| repo.join(String::from_utf8_lossy(&out.stdout).trim()))
}

/// Git reads every `.git/worktrees` entry without a lock and fails on one another process is still writing.
pub(crate) async fn lock_worktrees(common_dir: PathBuf) -> tokio::sync::OwnedMutexGuard<()> {
    static REPOS: Mutex<Option<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>> = Mutex::new(None);
    let repo = REPOS
        .lock()
        .unwrap()
        .get_or_insert_default()
        .entry(common_dir)
        .or_default()
        .clone();
    repo.lock_owned().await
}

pub async fn git_for(path: &Path, args: &[&str], seconds: u64) -> Result<String> {
    let run = || crate::exec::run("git", args, path, seconds, true);
    // Reading the list joins the queue only after it met a half-written entry, so it never waits for a checkout.
    let listed = match args {
        ["worktree", "list", ..] => Some(run().await).filter(|out| out.ok),
        _ => None,
    };
    let out = if let Some(out) = listed {
        out
    } else {
        let _worktrees = match args.first() {
            Some(&"worktree") => match common_dir(path).await {
                Some(common) => Some(lock_worktrees(common).await),
                None => None,
            },
            _ => None,
        };
        run().await
    };
    if !out.ok {
        return Err(Error::invalid(out.stderr.trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

pub(crate) fn worktree_live(worktree: &Value) -> bool {
    worktree["external"] == true || Path::new(field(worktree, "path")).is_dir()
}

pub(crate) async fn checked_out_branches(path: &Path) -> Result<std::collections::HashSet<String>> {
    let trees = git(path, &["worktree", "list", "--porcelain"]).await?;
    Ok(parse_live_worktree_branches(&trees))
}

/// Parses `git worktree list --porcelain` and returns branches checked out in non-prunable worktrees.
pub(crate) fn parse_live_worktree_branches(porcelain: &str) -> std::collections::HashSet<String> {
    let mut branches = std::collections::HashSet::new();
    for stanza in porcelain.split("\n\n") {
        let mut branch = None;
        let mut prunable = false;
        let mut dir_missing = false;
        for line in stanza.lines() {
            if let Some(wt_path) = line.strip_prefix("worktree ") {
                if !Path::new(wt_path).is_dir() {
                    dir_missing = true;
                }
            } else if let Some(name) = line.strip_prefix("branch refs/heads/") {
                branch = Some(name);
            } else if line == "prunable" || line.starts_with("prunable ") {
                prunable = true;
            }
        }
        if !prunable
            && !dir_missing
            && let Some(name) = branch
        {
            branches.insert(name.to_owned());
        }
    }
    branches
}

/// Returns paths of prunable/missing worktree registrations for `branch` from porcelain output.
pub(crate) fn prunable_worktree_paths(porcelain: &str, branch: &str) -> Vec<PathBuf> {
    let reference = format!("branch refs/heads/{branch}");
    let mut paths = Vec::new();
    for stanza in porcelain.split("\n\n") {
        let mut wt_path = None;
        let mut matches_branch = false;
        let mut prunable = false;
        for line in stanza.lines() {
            if let Some(p) = line.strip_prefix("worktree ") {
                wt_path = Some(PathBuf::from(p));
            } else if line == reference {
                matches_branch = true;
            } else if line == "prunable" || line.starts_with("prunable ") {
                prunable = true;
            }
        }
        if matches_branch
            && let Some(p) = wt_path
            && (prunable || !p.is_dir())
        {
            paths.push(p);
        }
    }
    paths
}

/// Removes only the single git worktree admin entry matching `wt_path` (never runs repo-wide prune).
pub(crate) async fn remove_stale_studio_worktree_entry(repo: &Path, wt_path: &Path) {
    let Some(common) = common_dir(repo).await else {
        return;
    };
    let admin_root = common.join("worktrees");
    let _worktrees = lock_worktrees(common).await;
    let Ok(mut entries) = tokio::fs::read_dir(&admin_root).await else {
        return;
    };
    let expected = wt_path.join(".git");
    while let Ok(Some(entry)) = entries.next_entry().await {
        let gitdir_file = entry.path().join("gitdir");
        if let Ok(raw) = tokio::fs::read_to_string(&gitdir_file).await {
            let recorded = PathBuf::from(raw.trim());
            if recorded == expected || recorded.parent() == Some(wt_path) {
                let _ = tokio::fs::remove_dir_all(entry.path()).await;
                break;
            }
        }
    }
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
    let checked_out = match checked_out_branches(path).await {
        Ok(set) => set,
        Err(err) => {
            eprintln!("branches: failed to list git worktrees: {}", err.2);
            std::collections::HashSet::new()
        }
    };
    let branches = refs
        .lines()
        .map(|name| {
            let worktree = worktrees.iter().find(|item| {
                item["branch"] == name
                    && item["external"] != true
                    && item["state"] == "active"
                    && Path::new(field(item, "path")).is_dir()
            });
            let elsewhere = name != current && worktree.is_none() && checked_out.contains(name);
            json!({
                "name": name,
                "current": name == current,
                "branch": name,
                "worktree_id": worktree.map(|value| value["id"].clone()),
                "checked_out_elsewhere": elsewhere,
            })
        })
        .collect::<Vec<_>>();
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
    let mut attached_worktrees = std::collections::HashSet::new();
    for source in store::list(&mut tx, "source", Some(&id)).await? {
        if source["kind"] != "repo" {
            other.push(source);
            continue;
        }
        let mut worktrees = store::list(&mut tx, "worktree", Some(field(&source, "id"))).await?;
        // A folder removed outside Studio (an agent's `git worktree remove`) leaves its record behind.
        worktrees.retain(worktree_live);
        for worktree in &mut worktrees {
            let id = worktree["id"].clone();
            if let Some(id_str) = id.as_str() {
                attached_worktrees.insert(id_str.to_owned());
            }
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
        .filter(|session| {
            session["worktree_id"]
                .as_str()
                .is_none_or(|id| !attached_worktrees.contains(id))
        })
        .collect::<Vec<_>>();
    Ok(snapshot(
        json!({"space":space,"repos":repos,"other_sources":other,"loose_sessions":loose}),
        seq,
        None,
    ))
}
