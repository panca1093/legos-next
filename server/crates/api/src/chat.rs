//! The routes of chats and sessions.

use application::chat::Chats;
use application::chat::ports::Adapters;
use axum::http::StatusCode;
use domain::chat::{Access, ChatKind, ExternalFilter, Permission, RunFilter, parse_level};
use domain::{Error, Kind};
use laravel::http::{IntoResponse, Response};
use laravel::prelude::{Inject, Params, Request, Router};
use serde::Serialize;
use serde_json::{Value, json};

use crate::error::ApiError;
use crate::http::{body, json_response, page, query, required, snapshot, timestamp};
use crate::security::device;

type Answer = std::result::Result<Response, ApiError>;

pub fn routes<A: Adapters>(route: &mut Router) {
    route.get("/history/external", external::<A>);
    route.get("/agents/{id}/chat/access", agent_access::<A>);
    route.post("/agents/{id}/chat/access", set_agent_access::<A>);
    route.get("/sessions/{id}/access", session_access::<A>);
    route.post("/sessions/{id}/access", set_session_access::<A>);
    route.get("/runs", runs::<A>);
    route.get("/runs/{id}", run::<A>);
    route.get("/permissions", permissions::<A>);
    route.post("/permissions/{id}/answer", answer::<A>);
    route.get("/permission-rules", rules::<A>);
    route.delete("/permission-rules/{id}", revoke::<A>);
}

/// `ChatAccess` of the contract.
#[derive(Serialize)]
pub struct AccessResponse {
    pub level: &'static str,
    pub source: &'static str,
    pub default: &'static str,
}

impl From<Access> for AccessResponse {
    fn from(access: Access) -> Self {
        Self {
            level: access.level().name(),
            source: access.source(),
            default: access.default.name(),
        }
    }
}

/// `PermissionRequest` of the contract. The rule a yes for good would store is left out.
#[derive(Serialize)]
pub struct PermissionResponse {
    pub id: String,
    pub session_id: String,
    pub agent_id: String,
    pub tool_call: Value,
    pub options: Value,
    pub can_remember: bool,
    pub state: &'static str,
    pub outcome: Option<String>,
    pub answered_by: Option<String>,
    pub selected_option_id: Option<String>,
    pub requested_at: String,
    pub expires_at: String,
}

impl From<Permission> for PermissionResponse {
    fn from(p: Permission) -> Self {
        let json = |text: &str| serde_json::from_str(text).unwrap_or(Value::Null);
        Self {
            tool_call: json(&p.tool_call),
            options: json(&p.options),
            state: if p.pending { "pending" } else { "resolved" },
            id: p.id,
            session_id: p.session_id,
            agent_id: p.agent_id,
            can_remember: p.can_remember,
            outcome: p.outcome,
            answered_by: p.answered_by,
            selected_option_id: p.selected_option_id,
            requested_at: p.requested_at,
            expires_at: p.expires_at,
        }
    }
}

fn list(items: impl Serialize) -> Value {
    json!({"items":items,"next_cursor":null})
}

async fn read_access<A: Adapters>(chats: &Chats<A>, kind: ChatKind, id: &str) -> Answer {
    let (access, head) = chats.access(kind, id).await?;
    Ok(snapshot(json!(AccessResponse::from(access)), head, None))
}

async fn write_access<A: Adapters>(
    chats: &Chats<A>,
    kind: ChatKind,
    id: &str,
    req: &Request,
) -> Answer {
    let input = body(req)?;
    let wanted = match input.get("level") {
        None => return Err(Error::new(Kind::Validation, "level is required").into()),
        Some(Value::Null) => None,
        Some(value) => Some(parse_level(value.as_str())?),
    };
    let (access, head) = chats.set_access(kind, id, wanted).await?;
    Ok(snapshot(json!(AccessResponse::from(access)), head, None))
}

async fn agent_access<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    read_access(&chats, ChatKind::Agent, &id).await
}

async fn set_agent_access<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    write_access(&chats, ChatKind::Agent, &id, &req).await
}

async fn session_access<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    read_access(&chats, ChatKind::Session, &id).await
}

async fn set_session_access<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    write_access(&chats, ChatKind::Session, &id, &req).await
}

fn stored(row: &str) -> domain::Result<Value> {
    serde_json::from_str(row).map_err(|_| Error::internal())
}

async fn runs<A: Adapters>(chats: Inject<Chats<A>>, req: Request) -> Answer {
    let (_, limit, _) = page(&req)?;
    let filter = RunFilter {
        space_id: query(&req, "space_id"),
        agent_id: query(&req, "agent_id"),
        issue_id: query(&req, "issue_id"),
        session_id: query(&req, "session_id"),
        from: timestamp(&req, "from")?,
        until: timestamp(&req, "until")?,
        limit,
    };
    let (rows, head) = chats.runs(&filter).await?;
    let rows = rows
        .iter()
        .map(|row| stored(row))
        .collect::<domain::Result<Vec<_>>>()?;
    Ok(snapshot(list(rows), head, None))
}

async fn run<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    let (row, head) = chats.run(&id).await?;
    Ok(snapshot(stored(&row)?, head, None))
}

async fn permissions<A: Adapters>(chats: Inject<Chats<A>>, req: Request) -> Answer {
    let state = query(&req, "state").unwrap_or_else(|| "pending".into());
    let (rows, head) = chats.permissions(&state).await?;
    let rows: Vec<PermissionResponse> = rows.into_iter().map(Into::into).collect();
    Ok(snapshot(list(rows), head, None))
}

async fn answer<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let device = device(&req)?.id;
    let input = body(&req)?;
    let option = required(&input, "option_id", 256)?;
    let permission = chats
        .answer(&id, &device, option, input["remember"] == true)
        .await?;
    Ok(json_response(
        StatusCode::OK,
        json!(PermissionResponse::from(permission)),
    ))
}

async fn rules<A: Adapters>(chats: Inject<Chats<A>>, _req: Request) -> Answer {
    let (rows, head) = chats.rules().await?;
    Ok(snapshot(list(rows), head, None))
}

async fn revoke<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    chats.revoke_rule(&id).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn external<A: Adapters>(chats: Inject<Chats<A>>, req: Request) -> Answer {
    if !device(&req)?.terminal {
        return Err(Error::new(Kind::Forbidden, "terminal_forbidden").into());
    }
    let (_, limit, _) = page(&req)?;
    let offset = query(&req, "cursor")
        .map_or(Ok(0), |cursor| cursor.parse::<usize>())
        .map_err(|_| Error::new(Kind::Validation, "Invalid cursor"))?;
    let filter = ExternalFilter {
        space_id: query(&req, "space_id"),
        worktree_id: query(&req, "worktree_id"),
        text: query(&req, "q").unwrap_or_default(),
    };
    let (found, indexing) = chats
        .external_sessions(&filter, offset, limit as usize)
        .await?;
    Ok(json_response(
        StatusCode::OK,
        json!({"items":found.items,"next_cursor":found.next.map(|n| n.to_string()),"indexing":indexing}),
    ))
}
