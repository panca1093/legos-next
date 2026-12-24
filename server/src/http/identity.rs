use axum::http::{HeaderMap, StatusCode};
use laravel::db::sqlx::{Connection, SqliteConnection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::{
    Daemon,
    http::{self, Error, Result, device::auth},
    hub,
    identity::{self, Name},
    mcp::Scope,
    store::{self, field},
};

pub fn routes(route: &mut Router) {
    route.get("/agents/{id}/files/{name}", get_file);
    route.get("/agents/{id}/soul-template", soul_template);
    route.put("/agents/{id}/files/{name}", save_file);
    route.get("/agents/{id}/instruction-proposals", proposals);
    route.post(
        "/agents/{id}/instruction-proposals/{proposal}/approve",
        approve,
    );
    route.post(
        "/agents/{id}/instruction-proposals/{proposal}/reject",
        reject,
    );
}

fn sha256(text: &str) -> Result<&str> {
    if text.len() == 64
        && text
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    {
        Ok(text)
    } else {
        Err(Error::invalid("Expected a lower-case SHA-256 hash"))
    }
}

pub fn precondition(headers: &HeaderMap) -> Result<&str> {
    let hash = headers
        .get("if-match")
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| {
            Error::new(
                StatusCode::PRECONDITION_REQUIRED,
                "precondition_required",
                "If-Match must contain the file hash",
            )
        })?;
    sha256(
        hash.strip_prefix('"')
            .and_then(|value| value.strip_suffix('"'))
            .unwrap_or(hash),
    )
}

fn file_response(file: &identity::IdentityFile, folder: &std::path::Path) -> Response {
    let mut res = http::json_response(StatusCode::OK, file.value(folder));
    http::put_header(&mut res, "etag", format!("\"{}\"", file.hash));
    res
}

async fn readable_agent(db: &mut SqliteConnection, id: &str) -> Result<()> {
    match store::get(db, "agent", id).await {
        Ok(_) => Ok(()),
        Err(error) if error.0 == StatusCode::NOT_FOUND => {
            store::get(db, "archived_agent", id).await?;
            Ok(())
        }
        Err(error) => Err(error),
    }
}

async fn soul_template(Params(id): Params<String>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let (agent, _) = store::get(&mut db, "agent", &id).await?;
    let role = field(&agent, "role");
    Ok(http::json_response(
        StatusCode::OK,
        json!({"role": role, "text": identity::default_soul(role)}),
    ))
}

async fn get_file(
    daemon: Inject<Daemon>,
    Params((id, name)): Params<(String, String)>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let name = Name::parse(&name)?;
    let mut db = store::connection().await?;
    readable_agent(&mut db, &id).await?;
    let folder = identity::folder(&daemon.config.data, &id)?;
    let file = identity::current(&folder, name).await?;
    Ok(file_response(&file, &folder))
}

async fn save_file(
    daemon: Inject<Daemon>,
    Params((id, name)): Params<(String, String)>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let name = Name::parse(&name)?;
    let body = http::body(&req)?;
    let text = name.validate(&body["text"])?;
    let expected = precondition(req.headers())?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut agent, _) = store::get(&mut tx, "agent", &id).await?;
    let folder = identity::folder(&daemon.config.data, &id)?;
    let (file, changed) = identity::save(&folder, name, expected, text, &mut agent).await?;
    if !changed.is_empty() {
        store::save(&mut tx, &agent).await?;
        identity::announce(&mut tx, &agent, &changed, None).await?;
    }
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(file_response(&file, &folder))
}

pub fn tool() -> Value {
    json!({"name":"instructions_propose","description":"Propose a change to your AGENTS.md working rules. The owner reviews the changes and the reason. Use the full new text and base_hash from the AGENTS.md prompt block. Proposals cannot change SOUL.md.",
        "inputSchema":{"type":"object","properties":{"text":{"type":"string","maxLength":8000},"base_hash":{"type":"string"},"reason":{"type":"string","maxLength":1000}},"required":["text","base_hash","reason"],"additionalProperties":false}})
}

const PROPOSAL: &str = "instruction_proposal";

pub async fn propose(daemon: &Daemon, scope: &Scope, input: &Value) -> Result<Value> {
    if input.as_object().is_none_or(|args| {
        args.keys()
            .any(|key| !matches!(key.as_str(), "text" | "base_hash" | "reason"))
    }) {
        return Err(Error::invalid("Only AGENTS.md changes can be proposed"));
    }
    let reason = http::required(input, "reason", 1000)?;
    let text = Name::Instructions.validate(&input["text"])?;
    let base = sha256(field(input, "base_hash"))?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    store::get(&mut tx, "agent", &scope.agent).await?;
    let folder = identity::folder(&daemon.config.data, &scope.agent)?;
    let file = identity::current(&folder, Name::Instructions).await?;
    if file.hash != base {
        return Err(Error::changed_on_disk(&file.value(&folder)));
    }
    if file.text == text {
        return Err(Error::invalid("The proposal must change AGENTS.md"));
    }
    let proposal = json!({"id":store::id("ins"),"agent_id":scope.agent,
        "base_hash":base,"before":file.text,"text":text,"reason":reason,
        "state":"pending","created_at":store::now()});
    store::add(&mut tx, PROPOSAL, &scope.agent, &proposal).await?;
    proposal_event(&mut tx, &proposal).await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(proposal)
}

async fn proposal_event(
    db: &mut laravel::db::sqlx::SqliteConnection,
    proposal: &Value,
) -> Result<()> {
    let event = if proposal["state"] == "pending" {
        "instruction_proposal.requested"
    } else {
        "instruction_proposal.resolved"
    };
    hub::emit(db, "needs", event, proposal).await?;
    hub::emit(db, "node", event, proposal).await?;
    Ok(())
}

async fn proposals(Params(id): Params<String>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    readable_agent(&mut db, &id).await?;
    Ok(http::json_response(
        StatusCode::OK,
        json!(store::list(&mut db, PROPOSAL, Some(&id)).await?),
    ))
}

async fn approve(
    daemon: Inject<Daemon>,
    Params(ids): Params<(String, String)>,
    req: Request,
) -> Result<Response> {
    resolve(daemon, ids, req, true).await
}

async fn reject(
    daemon: Inject<Daemon>,
    Params(ids): Params<(String, String)>,
    req: Request,
) -> Result<Response> {
    resolve(daemon, ids, req, false).await
}

async fn resolve(
    daemon: Inject<Daemon>,
    (id, proposal_id): (String, String),
    req: Request,
    approve: bool,
) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut agent, _) = store::get(&mut tx, "agent", &id).await?;
    let (mut proposal, _) = store::get(&mut tx, PROPOSAL, &proposal_id).await?;
    if proposal["agent_id"] != id {
        return Err(Error::not_found());
    }
    let resolution = if approve { "approved" } else { "rejected" };
    if proposal["state"] == resolution {
        return Ok(http::json_response(StatusCode::OK, proposal));
    }
    if proposal["state"] != "pending" {
        return Err(Error::conflict("Instruction proposal was already resolved"));
    }
    if approve {
        let folder = identity::folder(&daemon.config.data, &id)?;
        let (_, changed) = identity::save(
            &folder,
            Name::Instructions,
            field(&proposal, "base_hash"),
            field(&proposal, "text"),
            &mut agent,
        )
        .await?;
        if !changed.is_empty() {
            store::save(&mut tx, &agent).await?;
            identity::announce(&mut tx, &agent, &changed, None).await?;
        }
    }
    proposal["state"] = json!(resolution);
    store::save(&mut tx, &proposal).await?;
    proposal_event(&mut tx, &proposal).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(http::json_response(StatusCode::OK, proposal))
}
