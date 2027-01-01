//! The routes of chats and sessions.

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use application::chat::Chats;
use application::chat::ports::Adapters;
use application::chat::run::Stage;
use application::chat::send::{self, Gate, Incoming, Sent};
use application::chat::sessions::{Draft, Listed, Patch};
use application::ports::Database;
use application::spaces::ports::SpaceStore;
use axum::http::StatusCode;
use base64::{Engine, engine::general_purpose::STANDARD};
use domain::chat::{
    Access, Attachment, ChatKind, Delivery, ExternalFilter, Permission, Quote, RunFilter, Search,
    Summary, WorktreeAsk,
};
use domain::ops::parse_level;
use domain::{Error, Kind};
use laravel::http::middleware::LimitBody;
use laravel::http::{IntoResponse, Response};
use laravel::prelude::{Inject, Params, Request, Router};
use serde::Serialize;
use serde_json::{Value, json};

use crate::error::ApiError;
use crate::http::{body, field, json_response, page, query, required, snapshot, timestamp};
use crate::security::device;
use crate::spaces::space_view;

type Answer = std::result::Result<Response, ApiError>;

pub fn routes<A: Adapters>(route: &mut Router)
where
    A::Node: Stage<<A::Db as Database>::Tx>,
    <A::Db as Database>::Tx: SpaceStore<Raw = Value>,
    Failed<A>: IntoResponse,
{
    route.post("/agents/{id}/chat/side-question", agent_aside::<A>);
    route.post("/sessions/{id}/side-question", session_aside::<A>);
    route.get("/agents/{id}/chat/model", agent_model::<A>);
    route.post("/agents/{id}/chat/model", set_agent_model::<A>);
    route.get("/sessions/{id}/model", session_model::<A>);
    route.post("/sessions/{id}/model", set_session_model::<A>);
    route.get("/history/external", external::<A>);
    route.post("/engines/{id}/test", test_engine::<A>);
    route.get("/spaces/{id}/tree", tree::<A>);
    route.get("/agents/{id}/chat", agent_chat::<A>);
    route.get("/agents/{id}/chat/messages", agent_history::<A>);
    route
        .post("/agents/{id}/chat/messages", agent_send::<A>)
        .middleware(LimitBody::megabytes(12));
    route.delete("/agents/{id}/chat/queue/{message_id}", agent_cancel::<A>);
    route.post("/agents/{id}/chat/stop", agent_stop::<A>);
    route.get("/sessions/{id}/messages", session_history::<A>);
    route
        .post("/sessions/{id}/messages", session_send::<A>)
        .middleware(LimitBody::megabytes(12));
    route.delete("/sessions/{id}/queue/{message_id}", session_cancel::<A>);
    route.post("/sessions/{id}/stop", session_stop::<A>);
    route.get("/history", search::<A>);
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

/// The error of old code that the desk answers with.
type Failed<A> = <<A as Adapters>::Node as Gate<<<A as Adapters>::Db as Database>::Tx>>::Error;
type Sending<A> = std::result::Result<Response, Failed<A>>;

/// What a side question carries, checked.
#[derive(Debug, PartialEq, Eq)]
struct Question {
    question: String,
    quote: Option<String>,
    /// Each a role and a text.
    history: Vec<(String, String)>,
}

const MAX_ASIDE: usize = 4000;

fn parse_question(data: &Value) -> domain::Result<Question> {
    let long = |text: &str| text.chars().count() > MAX_ASIDE;
    let said = |value: &Value| {
        value
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let question =
        said(&data["question"]).ok_or_else(|| invalid("question must be a non-empty string"))?;
    if long(&question) {
        return Err(invalid("question exceeds 4,000 characters"));
    }
    let quote = match data.get("quote") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let text = value
                .as_str()
                .ok_or_else(|| invalid("quote must be a string"))?;
            if long(text) {
                return Err(invalid("quote exceeds 4,000 characters"));
            }
            Some(text.to_owned())
        }
    };
    if let Some(id) = data.get("message_id").filter(|id| !id.is_null()) {
        let id = id
            .as_str()
            .ok_or_else(|| invalid("message_id must be a string"))?;
        if id.chars().count() > 128 {
            return Err(invalid("message_id exceeds 128 characters"));
        }
    }
    let mut history = vec![];
    if let Some(raw) = data.get("history").filter(|raw| !raw.is_null()) {
        let rows = raw
            .as_array()
            .ok_or_else(|| invalid("history must be an array"))?;
        if rows.len() > 8 {
            return Err(invalid("history can include at most 8 turns"));
        }
        for row in rows {
            if !row.is_object() {
                return Err(invalid("Each history item must be an object"));
            }
            let role = match row["role"].as_str() {
                Some(role @ ("user" | "assistant")) => role,
                _ => return Err(invalid("history role must be 'user' or 'assistant'")),
            };
            let text = said(&row["text"])
                .ok_or_else(|| invalid("history text must be a non-empty string"))?;
            if long(&text) {
                return Err(invalid("history text exceeds 4,000 characters"));
            }
            history.push((role.to_owned(), text));
        }
    }
    Ok(Question {
        question,
        quote,
        history,
    })
}

async fn aside<A: Adapters>(chats: &Chats<A>, kind: ChatKind, id: &str, req: &Request) -> Sending<A>
where
    A::Node: Stage<<A::Db as Database>::Tx>,
{
    let asked = parse_question(&body(req)?)?;
    let aside = chats
        .side_question(
            kind,
            id,
            &asked.question,
            asked.quote.as_deref(),
            &asked.history,
        )
        .await?;
    Ok(json_response(
        StatusCode::OK,
        json!({
            "answer": aside.answer,
            "agent_id": aside.agent_id,
            "engine_id": aside.engine_id,
        }),
    ))
}

async fn agent_aside<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Sending<A>
where
    A::Node: Stage<<A::Db as Database>::Tx>,
    Failed<A>: IntoResponse,
{
    aside(&chats, ChatKind::Agent, &id, &req).await
}

async fn session_aside<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Sending<A>
where
    A::Node: Stage<<A::Db as Database>::Tx>,
    Failed<A>: IntoResponse,
{
    aside(&chats, ChatKind::Session, &id, &req).await
}

/// `picked`: the body of a change, `None` to only read.
async fn model<A: Adapters>(
    chats: &Chats<A>,
    kind: ChatKind,
    id: &str,
    picked: Option<Value>,
) -> Sending<A>
where
    A::Node: Stage<<A::Db as Database>::Tx>,
{
    let select = picked.is_some();
    let picked = picked.unwrap_or(Value::Null);
    // An effort may be picked on its own, so that it does not pin the chat to a model.
    let model = if select && (picked.get("model_id").is_some() || picked.get("effort_id").is_none())
    {
        Some(required(&picked, "model_id", 256)?)
    } else {
        None
    };
    let effort = picked
        .get("effort_id")
        .map(|_| required(&picked, "effort_id", 256));
    let (offered, head) = chats.model(kind, id, model, effort).await?;
    Ok(snapshot(offered, head, None))
}

async fn agent_model<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Sending<A>
where
    A::Node: Stage<<A::Db as Database>::Tx>,
    Failed<A>: IntoResponse,
{
    model(&chats, ChatKind::Agent, &id, None).await
}

async fn set_agent_model<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Sending<A>
where
    A::Node: Stage<<A::Db as Database>::Tx>,
    Failed<A>: IntoResponse,
{
    model(&chats, ChatKind::Agent, &id, Some(body(&req)?)).await
}

async fn session_model<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Sending<A>
where
    A::Node: Stage<<A::Db as Database>::Tx>,
    Failed<A>: IntoResponse,
{
    model(&chats, ChatKind::Session, &id, None).await
}

async fn set_session_model<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Sending<A>
where
    A::Node: Stage<<A::Db as Database>::Tx>,
    Failed<A>: IntoResponse,
{
    model(&chats, ChatKind::Session, &id, Some(body(&req)?)).await
}

const MAX_FILES: usize = 128;
const MAX_BYTES: usize = 8 * 1024 * 1024;

/// The files of a message. `allow`: the conversation takes them.
pub fn decode_attachments(input: &Value, allow: bool) -> domain::Result<Vec<Attachment>> {
    let Some(input) = input.get("attachments") else {
        return Ok(vec![]);
    };
    let rows = input
        .as_array()
        .ok_or_else(|| invalid("attachments must be an array"))?;
    if (!allow && !rows.is_empty()) || rows.len() > 6 {
        return Err(invalid(
            "This conversation does not accept these attachments",
        ));
    }
    let mut attachments = vec![];
    let mut count = 0;
    let mut bytes = 0;
    for row in rows {
        let name = required(row, "name", 255)?;
        let kind = field(row, "kind");
        let files = row["files"]
            .as_array()
            .filter(|files| {
                (kind == "file" && files.len() == 1) || (kind == "folder" && !files.is_empty())
            })
            .ok_or_else(|| invalid("Expected a file or a folder with files"))?;
        count += files.len();
        if count > MAX_FILES {
            return Err(invalid("A message can attach up to 128 files"));
        }
        let mut found = HashSet::new();
        let mut decoded = vec![];
        for file in files {
            let path = required(file, "path", 4096)?;
            if !path.split('/').all(|part| {
                !matches!(part, "" | "." | ".." | ".git") && !part.contains(['\\', '\0'])
            }) || (kind == "file" && path.contains('/'))
                || !found.insert(path)
            {
                return Err(invalid("Attachment paths must be unique relative paths"));
            }
            // The framework turns "" into null: a file without content arrives so.
            let data = file
                .get("data")
                .and_then(|data| {
                    if data.is_null() {
                        Some("")
                    } else {
                        data.as_str()
                    }
                })
                .ok_or_else(|| invalid("Attachment is missing base64 data"))?;
            let data = STANDARD
                .decode(data)
                .map_err(|_| invalid("Attachment contains invalid base64"))?;
            bytes += data.len();
            if bytes > MAX_BYTES {
                return Err(invalid("Message attachments exceed 8 MiB"));
            }
            decoded.push((path.to_owned(), data));
        }
        let paths = found.iter().copied().collect::<BTreeSet<_>>();
        for path in &paths {
            if Path::new(path)
                .ancestors()
                .skip(1)
                .any(|parent| parent.to_str().is_some_and(|name| paths.contains(name)))
            {
                return Err(invalid("An attachment file conflicts with a folder path"));
            }
        }
        attachments.push(Attachment {
            name: name.into(),
            kind: kind.into(),
            files: decoded,
        });
    }
    Ok(attachments)
}

fn invalid(detail: &str) -> Error {
    Error::new(Kind::Validation, detail)
}

fn parse_quotes(data: &Value) -> domain::Result<Vec<Quote>> {
    let Some(raw) = data.get("quotes").filter(|v| !v.is_null()) else {
        return Ok(vec![]);
    };
    let rows = raw
        .as_array()
        .ok_or_else(|| invalid("quotes must be an array"))?;
    if rows.len() > 4 {
        return Err(invalid("A message can include up to 4 quotes"));
    }
    let mut quotes = Vec::with_capacity(rows.len());
    for row in rows {
        if !row.is_object() {
            return Err(invalid("Each quote must be an object"));
        }
        let message_id = match row.get("message_id").filter(|v| !v.is_null()) {
            None => None,
            Some(id) => {
                let id = id
                    .as_str()
                    .ok_or_else(|| invalid("quote message_id must be a string"))?;
                if id.chars().count() > 128 {
                    return Err(invalid("quote message_id exceeds 128 characters"));
                }
                Some(id.to_owned())
            }
        };
        let text = row
            .get("text")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| invalid("Each quote must include non-empty text"))?;
        if text.chars().count() > 4000 {
            return Err(invalid("Quote text exceeds 4,000 characters"));
        }
        quotes.push(Quote {
            text: text.to_owned(),
            message_id,
        });
    }
    Ok(quotes)
}

fn incoming(req: &Request, kind: ChatKind, external: &str) -> domain::Result<Incoming> {
    let device = device(req)?.id;
    let key = req
        .headers()
        .get("idempotency-key")
        .and_then(|h| h.to_str().ok())
        .filter(|k| !k.trim().is_empty() && k.len() <= 128)
        .ok_or_else(|| invalid("Idempotency-Key must contain 1–128 characters"))?;
    let data = body(req)?;
    let text = match data.get("text") {
        None => "",
        Some(text) => text
            .as_str()
            .ok_or_else(|| invalid("text must be a string"))?
            .trim(),
    };
    if text.chars().count() > 20_000 {
        return Err(invalid("Message text exceeds 20,000 characters"));
    }
    let delivery = Delivery::named(
        data.get("delivery")
            .filter(|value| !value.is_null())
            .map(Value::as_str),
    )?;
    let quotes = parse_quotes(&data)?;
    let files = decode_attachments(&data, true)?;
    if text.is_empty() && files.is_empty() {
        return Err(invalid("Enter a message or attach a file"));
    }
    Ok(Incoming {
        kind,
        external: external.into(),
        device,
        key: key.into(),
        request: json!([
            text,
            data.get("attachments"),
            data.get("quotes"),
            data.get("delivery")
        ])
        .to_string(),
        text: text.into(),
        delivery,
        quotes,
        files,
    })
}

/// The answer to a sent message, which is also what its key replays.
fn sent(sent: &Sent) -> String {
    let message: Value = serde_json::from_str(&sent.message).unwrap_or(Value::Null);
    json!({
        "message": message,
        "routed_to": sent.routed_to,
        "answered_card": sent.answered_card,
        "queued": sent.queued,
    })
    .to_string()
}

async fn send<A: Adapters>(
    chats: &Chats<A>,
    kind: ChatKind,
    external: &str,
    req: &Request,
) -> Sending<A>
where
    Failed<A>: IntoResponse,
{
    let incoming = incoming(req, kind, external)?;
    let answer = send::send(&chats.db, &chats.node, incoming, sent).await?;
    Ok(json_response(StatusCode::ACCEPTED, stored(&answer)?))
}

async fn cancel<A: Adapters>(
    chats: &Chats<A>,
    kind: ChatKind,
    external: &str,
    message: &str,
) -> Sending<A>
where
    Failed<A>: IntoResponse,
{
    let withdrawn = send::cancel(&chats.db, &chats.node, kind, external, message).await?;
    Ok(json_response(StatusCode::OK, stored(&withdrawn)?))
}

async fn agent_send<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Sending<A>
where
    Failed<A>: IntoResponse,
{
    send(&chats, ChatKind::Agent, &id, &req).await
}

async fn session_send<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Sending<A>
where
    Failed<A>: IntoResponse,
{
    send(&chats, ChatKind::Session, &id, &req).await
}

async fn agent_cancel<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params((id, message)): Params<(String, String)>,
    _req: Request,
) -> Sending<A>
where
    Failed<A>: IntoResponse,
{
    cancel(&chats, ChatKind::Agent, &id, &message).await
}

async fn session_cancel<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params((id, message)): Params<(String, String)>,
    _req: Request,
) -> Sending<A>
where
    Failed<A>: IntoResponse,
{
    cancel(&chats, ChatKind::Session, &id, &message).await
}

fn stored_list(rows: &[String]) -> domain::Result<Value> {
    Ok(list(
        rows.iter()
            .map(|row| stored(row))
            .collect::<domain::Result<Vec<_>>>()?,
    ))
}

async fn agent_chat<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    let (record, head) = chats.chat(ChatKind::Agent, &id).await?;
    Ok(snapshot(stored(&record)?, head, None))
}

async fn read_history<A: Adapters>(
    chats: &Chats<A>,
    kind: ChatKind,
    id: &str,
    req: &Request,
) -> Answer {
    let (after, limit, latest) = page(req)?;
    let (rows, head) = chats.history(kind, id, after, limit, latest).await?;
    Ok(snapshot(stored_list(&rows)?, head, None))
}

async fn agent_history<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    read_history(&chats, ChatKind::Agent, &id, &req).await
}

async fn session_history<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    read_history(&chats, ChatKind::Session, &id, &req).await
}

async fn agent_stop<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    chats.stop_agent_chat(&id).await?;
    Ok(StatusCode::ACCEPTED.into_response())
}

async fn session_stop<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    chats.stop_session(&id).await?;
    Ok(StatusCode::ACCEPTED.into_response())
}

async fn search<A: Adapters>(chats: Inject<Chats<A>>, req: Request) -> Answer {
    let (_, limit, _) = page(&req)?;
    let filter = Search {
        text: query(&req, "q").unwrap_or_default(),
        space_id: query(&req, "space_id"),
        worktree_id: query(&req, "worktree_id"),
        limit,
    };
    let (rows, head) = chats.search(&filter).await?;
    Ok(snapshot(stored_list(&rows)?, head, None))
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

async fn test_engine<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Sending<A>
where
    A::Node: Stage<<A::Db as Database>::Tx>,
{
    let input = req.json::<Value>().unwrap_or_else(|_| json!({}));
    if !input.is_object() {
        return Err(Error::new(Kind::Validation, "Expected a JSON object").into());
    }
    let (agent, space) = (input["agent_id"].as_str(), input["space_id"].as_str());
    let answer = chats.test_engine(&id, agent, space).await?;
    Ok(json_response(StatusCode::OK, answer))
}

async fn tree<A: Adapters>(
    chats: Inject<Chats<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer
where
    <A::Db as Database>::Tx: SpaceStore<Raw = Value>,
{
    let found = chats.tree(&id).await?;
    let listed = |sessions: &[Listed]| {
        sessions
            .iter()
            .map(listed)
            .collect::<domain::Result<Vec<_>>>()
    };
    let mut repos = vec![];
    for repo in found.repos {
        let mut worktrees = vec![];
        for (mut worktree, branch, sessions) in repo.worktrees {
            if let Some(branch) = branch {
                worktree["branch"] = json!(branch);
            }
            worktree["sessions"] = json!(listed(&sessions)?);
            worktrees.push(worktree);
        }
        repos.push(json!({"source":repo.source,"worktrees":worktrees}));
    }
    Ok(snapshot(
        json!({"space":space_view(found.space),"repos":repos,"other_sources":found.other,
            "loose_sessions":listed(&found.loose)?}),
        found.head,
        None,
    ))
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
        chat_id: query(&req, "chat_id"),
        chat_kind: query(&req, "chat_kind"),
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
    let (row, head) = chats.stored_run(&id).await?;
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
