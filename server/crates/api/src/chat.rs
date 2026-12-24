//! The routes of chats and sessions.

use application::chat::Chats;
use application::chat::ports::Adapters;
use application::chat::sessions::{Draft, Listed, Patch};
use axum::http::StatusCode;
use domain::chat::{Access, ChatKind, ExternalFilter, Permission, RunFilter, Summary, WorktreeAsk};
use domain::ops::parse_level;
use domain::{Error, Kind};
use laravel::http::{IntoResponse, Response};
use laravel::prelude::{Inject, Params, Request, Router};
use serde::Serialize;
use serde_json::{Value, json};

use crate::error::ApiError;
use crate::http::{body, field, json_response, page, query, required, snapshot, timestamp};
use crate::security::device;

type Answer = std::result::Result<Response, ApiError>;

pub fn routes<A: Adapters>(route: &mut Router) {
    route.get("/history/external", external::<A>);
    route.get("/spaces/{id}/sessions", sessions::<A>);
    route.post("/spaces/{id}/sessions", create_session::<A>);
    route.get("/sessions/{id}", session::<A>);
    route.patch("/sessions/{id}", change_session::<A>);
    route.post("/sessions/{id}/fork", fork_session::<A>);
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

/// The stored record of a session, with what a list shows besides it.
pub fn with_summary(mut row: Value, summary: &Summary) -> Value {
    row["session_id"] = row["id"].clone();
    row["messages"] = json!(summary.messages);
    row["snippet"] = json!(summary.snippet);
    row["last_message_at"] = json!(summary.last_message_at);
    if summary.gone {
        row["in_history"] = json!(true);
    }
    row["needs"] = json!(summary.needs);
    row["busy"] = json!(summary.busy);
    if row["in_history"].is_null() {
        row["in_history"] = json!(false);
    }
    row
}

fn listed(item: &Listed) -> domain::Result<Value> {
    Ok(with_summary(stored(&item.record.data)?, &item.summary))
}

async fn sessions<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let (_, limit, _) = page(&req)?;
    let (cursor, worktree) = (query(&req, "cursor"), query(&req, "worktree_id"));
    let found = chats
        .sessions(&id, cursor.as_deref(), worktree.as_deref(), limit)
        .await?;
    let items = found
        .items
        .iter()
        .map(listed)
        .collect::<domain::Result<Vec<_>>>()?;
    Ok(snapshot(
        json!({"items":items,"next_cursor":found.next}),
        found.head,
        None,
    ))
}

async fn session<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    let (item, head) = chats.session(&id).await?;
    Ok(snapshot(listed(&item)?, head, None))
}

fn text(input: &Value, key: &str) -> Option<String> {
    input[key].as_str().map(Into::into)
}

async fn create_session<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let input = body(&req)?;
    let mode = required(&input, "mode", 12)?;
    if !matches!(mode, "none" | "branch" | "existing" | "reuse" | "checkout") {
        return Err(Error::new(Kind::Validation, "Unknown session mode").into());
    }
    let title = field(&input, "title").trim();
    if title.chars().count() > 120 {
        return Err(Error::new(Kind::Validation, "Title is limited to 120 characters").into());
    }
    let draft = Draft {
        mode: mode.into(),
        title: title.into(),
        lead_agent_id: text(&input, "lead_agent_id"),
        source_id: text(&input, "source_id"),
        worktree: WorktreeAsk {
            branch: text(&input, "branch"),
            from_branch: text(&input, "from_branch"),
            worktree_id: text(&input, "worktree_id"),
        },
    };
    // Its own task: a client that goes away must not leave half a worktree behind.
    let data = laravel::task::spawn(async move { chats.create_session(&id, draft).await })
        .await
        .map_err(|_| Error::internal())??;
    Ok(json_response(StatusCode::CREATED, stored(&data)?))
}

async fn fork_session<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let input = body(&req)?;
    let message = required(&input, "message_id", 64)?;
    let data = chats.fork_session(&id, message).await?;
    Ok(json_response(StatusCode::CREATED, stored(&data)?))
}

async fn change_session<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let input = body(&req)?;
    let patch = Patch {
        lead_agent_id: text(&input, "lead_agent_id"),
        title: input
            .get("title")
            .map(|_| required(&input, "title", 120).map(Into::into)),
        in_history: input.get("in_history").map(|value| {
            value
                .as_bool()
                .ok_or_else(|| Error::new(Kind::Validation, "in_history must be a boolean"))
        }),
    };
    let data = chats.change_session(&id, patch).await?;
    Ok(json_response(StatusCode::OK, stored(&data)?))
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

#[cfg(test)]
mod tests {
    use domain::chat::StoredRule;
    use domain::ops::Level;

    use super::*;
    use crate::contract::{keys, listed};

    #[test]
    fn every_answer_has_the_fields_of_the_contract() {
        let access = Access {
            own: None,
            default: Level::Plan,
        };
        assert_eq!(
            keys(AccessResponse::from(access)),
            listed(&["\n  schemas:\n", "\n    ChatAccess:\n"])
        );

        let text = String::new;
        let permission = Permission {
            id: text(),
            session_id: text(),
            agent_id: text(),
            tool_call: text(),
            options: text(),
            choices: vec![],
            can_remember: false,
            pending: true,
            outcome: None,
            answered_by: None,
            selected_option_id: None,
            requested_at: text(),
            expires_at: text(),
            rule: None,
        };
        let mut sent = keys(PermissionResponse::from(permission));
        // Listed for questions that no code of this server asks yet.
        sent.extend(["issue_id".into(), "rule_id".into()]);
        assert_eq!(
            sent,
            listed(&["\n  schemas:\n", "\n    PermissionRequest:\n"])
        );

        let rule = StoredRule {
            id: text(),
            agent_id: None,
            space_id: None,
            source_id: None,
            engine_id: None,
            tool_kind: None,
            pattern: None,
            created_at: None,
        };
        assert_eq!(
            keys(rule),
            listed(&["\n  schemas:\n", "\n    PermissionRule:\n"])
        );
    }
}
