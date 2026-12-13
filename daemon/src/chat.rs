use std::time::Duration;

use crate::{attachments, http::device::hash};
use axum::http::StatusCode;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::http::middleware::LimitBody;
use laravel::http::{IntoResponse, Response};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::{Error, Result, body, device::auth, json_response, page, snapshot, workspace};
use crate::{
    Daemon, budget, hub, permission,
    store::{self, field},
    turn,
};

pub fn routes(route: &mut Router) {
    route.get("/agents/{id}/chat", direct);
    route.get("/agents/{id}/chat/messages", direct_history);
    route
        .post("/agents/{id}/chat/messages", direct_send)
        .middleware(LimitBody::megabytes(12));
    route.delete("/agents/{id}/chat/queue/{message_id}", direct_cancel_queued);
    route.post("/agents/{id}/chat/side-question", direct_side_question);
    route.get("/spaces/{id}/goals-chat", goals);
    route.get("/spaces/{id}/goals-chat/messages", goals_history);
    route.post("/spaces/{id}/goals-chat/messages", goals_send);
    route.get("/sessions/{id}/messages", history);
    route
        .post("/sessions/{id}/messages", send)
        .middleware(LimitBody::megabytes(12));
    route.delete("/sessions/{id}/queue/{message_id}", cancel_queued);
    route.post("/sessions/{id}/side-question", side_question);
    route.post("/sessions/{id}/stop", stop);
    route.get("/history", search);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Session,
    Agent,
    Goals,
    Issue,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Session => "session",
            Self::Agent => "agent_chat",
            Self::Goals => "goals_chat",
            Self::Issue => "issue",
        }
    }
    pub fn topic(self, chat: &Value) -> String {
        match self {
            Self::Session => format!("session:{}", field(chat, "id")),
            Self::Agent => format!("agent:{}", field(chat, "agent_id")),
            Self::Goals => format!("goals:{}", field(chat, "space_id")),
            Self::Issue => format!("issue:{}", field(chat, "id")),
        }
    }
    pub fn read_only(self) -> bool {
        matches!(self, Self::Agent | Self::Goals)
    }
}

#[derive(Clone)]
pub struct Chat {
    pub data: Value,
    pub kind: Kind,
}
impl Chat {
    pub fn id(&self) -> &str {
        field(&self.data, "id")
    }
    pub fn topic(&self) -> String {
        self.kind.topic(&self.data)
    }
    pub fn space(&self) -> &str {
        field(&self.data, "space_id")
    }
    pub fn read_only(&self) -> bool {
        if self.kind == Kind::Issue {
            self.data["kind"] != "edit"
        } else {
            self.kind.read_only()
        }
    }
}

pub(crate) async fn lookup(
    db: &mut SqliteConnection,
    kind: Kind,
    external: &str,
) -> Result<Option<Value>> {
    if kind == Kind::Session {
        return Ok(Some(store::get(db, "session", external).await?.0));
    }
    let data: Option<String> =
        sqlx::query_scalar("SELECT data FROM entities WHERE kind = ? AND parent = ? LIMIT 1")
            .bind(kind.name())
            .bind(external)
            .fetch_optional(db)
            .await?;
    data.as_deref().map(store::parse).transpose()
}

pub async fn ensure(db: &mut SqliteConnection, kind: Kind, external: &str) -> Result<Chat> {
    match kind {
        Kind::Agent => {
            store::get(db, "agent", external).await?;
        }
        Kind::Goals => {
            workspace::get_space(db, external).await?;
        }
        Kind::Session | Kind::Issue => {}
    }
    let data = if let Some(data) = lookup(db, kind, external).await? {
        data
    } else {
        let (prefix, key) = if kind == Kind::Agent {
            ("ach", "agent_id")
        } else {
            ("gch", "space_id")
        };
        let mut data = json!({"id":store::id(prefix),"created_at":store::now()});
        data[key] = json!(external);
        store::add(db, kind.name(), external, &data).await?;
        data
    };
    let mut data = data;
    if kind != Kind::Agent {
        let (space, _) = workspace::get_space(db, field(&data, "space_id")).await?;
        if kind == Kind::Goals {
            data["lead_agent_id"] = space["lead_agent_id"].clone();
        }
    }
    Ok(Chat { kind, data })
}

async fn direct(Params(id): Params<String>, req: Request) -> Result<Response> {
    get_chat(req, Kind::Agent, &id).await
}
async fn goals(Params(id): Params<String>, req: Request) -> Result<Response> {
    get_chat(req, Kind::Goals, &id).await
}
async fn get_chat(req: Request, kind: Kind, id: &str) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let seq = store::head(&mut tx).await?;
    let chat = ensure(&mut tx, kind, id).await?;
    tx.commit().await?;
    Ok(snapshot(chat.data, seq, None))
}

async fn direct_history(Params(id): Params<String>, req: Request) -> Result<Response> {
    get_history(req, Kind::Agent, &id).await
}
async fn goals_history(Params(id): Params<String>, req: Request) -> Result<Response> {
    get_history(req, Kind::Goals, &id).await
}
async fn history(Params(id): Params<String>, req: Request) -> Result<Response> {
    get_history(req, Kind::Session, &id).await
}
async fn get_history(req: Request, kind: Kind, id: &str) -> Result<Response> {
    auth(req.headers()).await?;
    let (after, limit, latest) = page(&req)?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let seq = store::head(&mut tx).await?;
    let chat = ensure(&mut tx, kind, id).await?;
    let rows = messages(&mut tx, chat.id(), after, limit, latest).await?;
    tx.commit().await?;
    Ok(snapshot(store::items(rows), seq, None))
}

pub async fn messages(
    db: &mut SqliteConnection,
    chat: &str,
    after: i64,
    limit: i64,
    latest: bool,
) -> Result<Vec<Value>> {
    let query = if latest {
        "SELECT seq,data FROM (SELECT seq,data FROM messages WHERE chat_id = ? AND seq > ? ORDER BY seq DESC LIMIT ?) ORDER BY seq"
    } else {
        "SELECT seq,data FROM messages WHERE chat_id = ? AND seq > ? ORDER BY seq LIMIT ?"
    };
    let rows: Vec<(i64, String)> = sqlx::query_as(query)
        .bind(chat)
        .bind(after)
        .bind(limit)
        .fetch_all(db)
        .await?;
    rows.into_iter()
        .map(|(seq, data)| {
            let mut value = store::parse(&data)?;
            value["seq"] = json!(seq);
            Ok(value)
        })
        .collect()
}

pub async fn write_message(
    db: &mut SqliteConnection,
    chat: &Chat,
    author: Value,
    parts: Value,
    state: &str,
) -> Result<Value> {
    let mut msg = json!({"id":store::id("msg"),"created_at":store::now(),"author":author,"parts":parts,"state":state});
    if chat.kind == Kind::Session {
        msg["session_id"] = json!(chat.id());
    } else {
        msg["chat_id"] = json!(chat.id());
    }
    if chat.kind == Kind::Agent {
        msg["agent_id"] = chat.data["agent_id"].clone();
    }
    let seq: i64 =
        sqlx::query_scalar("INSERT INTO messages(id,chat_id,data) VALUES (?,?,?) RETURNING seq")
            .bind(field(&msg, "id"))
            .bind(chat.id())
            .bind(msg.to_string())
            .fetch_one(&mut *db)
            .await?;
    msg["seq"] = json!(seq);
    hub::emit(db, &chat.topic(), "message.created", &msg).await?;
    Ok(msg)
}

pub async fn save_message(db: &mut SqliteConnection, msg: &Value) -> Result<()> {
    sqlx::query("UPDATE messages SET data = ? WHERE id = ?")
        .bind(msg.to_string())
        .bind(field(msg, "id"))
        .execute(db)
        .await?;
    Ok(())
}

async fn direct_send(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    send_to(req, daemon, Kind::Agent, &id).await
}
async fn goals_send(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    send_to(req, daemon, Kind::Goals, &id).await
}
async fn send(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    send_to(req, daemon, Kind::Session, &id).await
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Delivery {
    Default,
    Queue,
    Interrupt,
}

fn parse_delivery(data: &Value) -> Result<Delivery> {
    match data.get("delivery") {
        None | Some(Value::Null) => Ok(Delivery::Default),
        Some(value) => match value.as_str() {
            Some("queue") => Ok(Delivery::Queue),
            Some("interrupt") => Ok(Delivery::Interrupt),
            _ => Err(Error::invalid("delivery must be 'queue' or 'interrupt'")),
        },
    }
}

fn parse_quotes(data: &Value) -> Result<Vec<String>> {
    let Some(raw) = data.get("quotes").filter(|v| !v.is_null()) else {
        return Ok(vec![]);
    };
    let rows = raw
        .as_array()
        .ok_or_else(|| Error::invalid("quotes must be an array"))?;
    if rows.len() > 4 {
        return Err(Error::invalid("A message can include up to 4 quotes"));
    }
    let mut quotes = Vec::with_capacity(rows.len());
    for row in rows {
        if !row.is_object() {
            return Err(Error::invalid("Each quote must be an object"));
        }
        if let Some(mid) = row.get("message_id").filter(|v| !v.is_null()) {
            let mid = mid
                .as_str()
                .ok_or_else(|| Error::invalid("quote message_id must be a string"))?;
            if mid.chars().count() > 128 {
                return Err(Error::invalid("quote message_id exceeds 128 characters"));
            }
        }
        let text = row
            .get("text")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| Error::invalid("Each quote must include non-empty text"))?;
        if text.chars().count() > 4000 {
            return Err(Error::invalid("Quote text exceeds 4,000 characters"));
        }
        quotes.push(text.to_owned());
    }
    Ok(quotes)
}

fn format_prompt_text(text: &str, quotes: &[String]) -> String {
    if quotes.is_empty() {
        return text.to_owned();
    }
    let mut out = String::from("Quoted context:\n");
    for quote in quotes {
        for line in quote.lines() {
            out.push_str("> ");
            out.push_str(line);
            out.push('\n');
        }
        out.push('\n');
    }
    out.push_str(text);
    out
}

async fn check_idempotency(
    tx: &mut SqliteConnection,
    device: &str,
    key: &str,
    path: &str,
    fingerprint: &str,
) -> Result<Option<Response>> {
    let replay: Option<(String, String, String)> = sqlx::query_as(
        "SELECT path,request,response FROM idempotency WHERE device_id = ? AND key = ? AND expires_at > unixepoch()",
    )
    .bind(device)
    .bind(key)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((target, original, response)) = replay {
        if path != target || fingerprint != original {
            return Err(Error::new(
                StatusCode::CONFLICT,
                "idempotency_conflict",
                "This key was used for a different message",
            ));
        }
        return Ok(Some(json_response(
            StatusCode::ACCEPTED,
            store::parse(&response)?,
        )));
    }
    Ok(None)
}

async fn send_to(
    req: Request,
    daemon: Inject<Daemon>,
    kind: Kind,
    external: &str,
) -> Result<Response> {
    let (device, _) = auth(req.headers()).await?;
    let key = req
        .headers()
        .get("idempotency-key")
        .and_then(|h| h.to_str().ok())
        .filter(|k| !k.trim().is_empty() && k.len() <= 128)
        .ok_or_else(|| Error::invalid("Idempotency-Key must contain 1–128 characters"))?;
    let data = body(&req)?;
    let text = match data.get("text") {
        None => "",
        Some(text) => text
            .as_str()
            .ok_or_else(|| Error::invalid("text must be a string"))?
            .trim(),
    };
    if text.chars().count() > 20_000 {
        return Err(Error::invalid("Message text exceeds 20,000 characters"));
    }
    let delivery = parse_delivery(&data)?;
    let quotes = parse_quotes(&data)?;
    let files = attachments::decode(&data, kind != Kind::Goals)?;
    if text.is_empty() && files.is_empty() {
        return Err(Error::invalid("Enter a message or attach a file"));
    }
    let prompt_text = format_prompt_text(text, &quotes);
    let fingerprint = hash(
        &json!([
            text,
            data.get("attachments"),
            data.get("quotes"),
            data.get("delivery")
        ])
        .to_string(),
    );
    let path = format!("{}:{external}", kind.name());
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    if let Some(replayed) = check_idempotency(&mut tx, &device, key, &path, &fingerprint).await? {
        return Ok(replayed);
    }
    let chat = ensure(&mut tx, kind, external).await?;
    let mut targets = pick_targets(&mut tx, &chat, text).await?;
    let mut carried: Vec<turn::QueuedTurn> = vec![];
    let mut held: Vec<turn::QueuedTurn> = vec![];
    if delivery == Delivery::Interrupt
        && targets
            .iter()
            .any(|agent| daemon.turns.is_busy_for(&chat, field(agent, "id")))
    {
        drop(tx);
        // Taken before stop so the stop-triggered drain cannot take the slot from the steer turn.
        carried = targets
            .iter()
            .flat_map(|agent| daemon.turns.take_queued(chat.id(), field(agent, "id")))
            .collect();
        if let Some(first_file) = carried.iter().position(|item| item.has_files) {
            held = carried.split_off(first_file);
        }
        daemon.turns.stop(chat.id());
        for _ in 0..80 {
            if !targets
                .iter()
                .any(|agent| daemon.turns.is_busy_for(&chat, field(agent, "id")))
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        tx = db.begin_with("BEGIN IMMEDIATE").await?;
        if let Some(replayed) =
            check_idempotency(&mut tx, &device, key, &path, &fingerprint).await?
        {
            return Ok(replayed);
        }
        turn::mark_queued(&mut tx, &chat, &carried, "completed", None).await;
    }
    let command = if files.is_empty() && text.starts_with('/') {
        Some(slash(&mut tx, &daemon, &chat, targets.first(), text).await?)
    } else {
        None
    };
    let answered = if files.is_empty() && command.is_none() {
        permission::answer_text(&mut tx, &device, &chat, text).await?
    } else {
        None
    };
    let question = if files.is_empty() && answered.is_none() && command.is_none() {
        crate::mcp::pending_question(&mut tx, &chat).await?
    } else {
        None
    };
    let (started, goal_reply) =
        if files.is_empty() && answered.is_none() && command.is_none() && question.is_none() {
            match crate::goal::answer_text(&mut tx, &chat, text).await? {
                Some(crate::goal::AnswerText::Started(id)) => (Some(id), None),
                Some(crate::goal::AnswerText::Ambiguous(reply)) => (None, Some(reply)),
                None => (None, None),
            }
        } else {
            (None, None)
        };
    let answered = answered.or(started.clone());
    let handled = answered.is_some() || command.is_some() || goal_reply.is_some();
    if let Some(question) = &question {
        let (agent, _) = store::get(&mut tx, "agent", field(question, "agent_id")).await?;
        targets = vec![agent];
    }
    let mut reservations = vec![];
    let mut queued_targets = vec![];
    if !handled {
        for agent in &targets {
            let engine = daemon.engine(field(agent, "engine_id"))?;
            match daemon.turns.admit(&mut tx, &chat, agent, engine).await {
                Ok(reservation) => reservations.push(reservation),
                Err(error) if error.1 == "budget_exhausted" => {
                    budget::reconcile(&mut tx, Some(chat.space()), Some(field(agent, "id")))
                        .await?;
                    tx.commit().await?;
                    hub::notify(&daemon);
                    return Err(error);
                }
                Err(error) if delivery == Delivery::Queue && error.0 == StatusCode::CONFLICT => {
                    queued_targets.push((agent.clone(), engine.clone()));
                }
                Err(error) => return Err(error),
            }
        }
    }
    let resume = if let Some(question) = question {
        Some(crate::mcp::answer_question(&mut tx, question, text).await?)
    } else {
        None
    };
    let is_queued = !queued_targets.is_empty();
    let message = write_message(
        &mut tx,
        &chat,
        json!({"kind":"user","device_id":device}),
        attachments::parts(text, &files),
        if is_queued { "queued" } else { "completed" },
    )
    .await?;
    crate::home::typed(&mut tx, &chat).await?;
    let has_files = !files.is_empty();
    attachments::save(&mut tx, field(&message, "id"), files).await?;
    if let Some(reply) = command.or(goal_reply) {
        write_message(
            &mut tx,
            &chat,
            json!({"kind":"system"}),
            json!([{"type":"text","text":reply}]),
            "completed",
        )
        .await?;
    }
    if kind == Kind::Session && chat.data["derived_title"] == true && !text.is_empty() {
        let mut data = chat.data.clone();
        data["title"] = json!(text.chars().take(72).collect::<String>());
        data["derived_title"] = json!(false);
        data["updated_at"] = json!(store::now());
        store::save(&mut tx, &data).await?;
        hub::emit(
            &mut tx,
            &format!("space:{}", chat.space()),
            "session.updated",
            &data,
        )
        .await?;
    }
    let mut routed_to = reservations
        .iter()
        .map(|reservation| reservation.agent.clone())
        .collect::<Vec<_>>();
    for (agent, _) in &queued_targets {
        routed_to.push(field(agent, "id").to_owned());
    }
    let response = json!({
        "message": message,
        "routed_to": routed_to,
        "answered_card": answered.or(resume),
        "queued": is_queued,
    });
    sqlx::query("DELETE FROM idempotency WHERE expires_at <= unixepoch()")
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO idempotency VALUES (?,?,?,?,?,unixepoch()+86400)")
        .bind(device)
        .bind(key)
        .bind(path)
        .bind(fingerprint)
        .bind(response.to_string())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    hub::notify(&daemon);
    if let Some(goal) = started {
        crate::goal::spawn(std::sync::Arc::from(daemon.clone()), goal);
    }
    let trigger = field(&message, "id").to_owned();
    for item in held {
        daemon.turns.enqueue(item)?;
    }
    for reservation in reservations {
        let queued_text = carried
            .iter()
            .filter(|item| field(&item.agent, "id") == reservation.agent)
            .map(|item| format!("{}\n\n", item.text))
            .collect::<String>();
        turn::launch(
            &daemon,
            chat.clone(),
            reservation,
            format!("{queued_text}{prompt_text}"),
            trigger.clone(),
        );
    }
    for (agent, engine) in queued_targets {
        let agent_id = field(&agent, "id").to_owned();
        daemon.turns.enqueue(turn::QueuedTurn {
            chat: chat.clone(),
            agent,
            engine,
            message_id: trigger.clone(),
            text: prompt_text.clone(),
            has_files,
        })?;
        if !daemon.turns.is_busy_for(&chat, &agent_id) {
            turn::spawn_drain(&daemon, chat.clone(), agent_id);
        }
    }
    Ok(json_response(StatusCode::ACCEPTED, response))
}

async fn cancel_queued(
    daemon: Inject<Daemon>,
    Params((id, message_id)): Params<(String, String)>,
    req: Request,
) -> Result<Response> {
    cancel_queued_in(req, daemon, Kind::Session, &id, &message_id).await
}

async fn direct_cancel_queued(
    daemon: Inject<Daemon>,
    Params((id, message_id)): Params<(String, String)>,
    req: Request,
) -> Result<Response> {
    cancel_queued_in(req, daemon, Kind::Agent, &id, &message_id).await
}

async fn cancel_queued_in(
    req: Request,
    daemon: Inject<Daemon>,
    kind: Kind,
    external: &str,
    message_id: &str,
) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let chat = ensure(&mut tx, kind, external).await?;
    if !daemon.turns.cancel_queued(chat.id(), message_id) {
        return Err(Error::not_found());
    }
    let Some((seq, raw)): Option<(i64, String)> =
        sqlx::query_as("SELECT seq, data FROM messages WHERE id = ? AND chat_id = ?")
            .bind(message_id)
            .bind(chat.id())
            .fetch_optional(&mut *tx)
            .await?
    else {
        return Err(Error::not_found());
    };
    let mut msg = store::parse(&raw)?;
    msg["seq"] = json!(seq);
    msg["state"] = json!("cancelled");
    save_message(&mut tx, &msg).await?;
    hub::emit(&mut tx, &chat.topic(), "message.completed", &msg).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(json_response(StatusCode::OK, msg))
}

async fn side_question(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    ask_side_question(req, daemon, Kind::Session, &id).await
}

async fn direct_side_question(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    ask_side_question(req, daemon, Kind::Agent, &id).await
}

async fn ask_side_question(
    req: Request,
    daemon: Inject<Daemon>,
    kind: Kind,
    external: &str,
) -> Result<Response> {
    auth(req.headers()).await?;
    let data = body(&req)?;
    let question = data
        .get("question")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::invalid("question must be a non-empty string"))?;
    if question.chars().count() > 4000 {
        return Err(Error::invalid("question exceeds 4,000 characters"));
    }
    let quote = match data.get("quote") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let text = value
                .as_str()
                .ok_or_else(|| Error::invalid("quote must be a string"))?;
            if text.chars().count() > 4000 {
                return Err(Error::invalid("quote exceeds 4,000 characters"));
            }
            Some(text)
        }
    };
    if let Some(mid) = data.get("message_id").filter(|v| !v.is_null()) {
        let mid = mid
            .as_str()
            .ok_or_else(|| Error::invalid("message_id must be a string"))?;
        if mid.chars().count() > 128 {
            return Err(Error::invalid("message_id exceeds 128 characters"));
        }
    }
    let mut history = Vec::new();
    if let Some(raw) = data.get("history").filter(|v| !v.is_null()) {
        let rows = raw
            .as_array()
            .ok_or_else(|| Error::invalid("history must be an array"))?;
        if rows.len() > 8 {
            return Err(Error::invalid("history can include at most 8 turns"));
        }
        for row in rows {
            if !row.is_object() {
                return Err(Error::invalid("Each history item must be an object"));
            }
            let role = match row.get("role").and_then(Value::as_str) {
                Some("user") => "user",
                Some("assistant") => "assistant",
                _ => {
                    return Err(Error::invalid("history role must be 'user' or 'assistant'"));
                }
            };
            let text = row
                .get("text")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| Error::invalid("history text must be a non-empty string"))?;
            if text.chars().count() > 4000 {
                return Err(Error::invalid("history text exceeds 4,000 characters"));
            }
            history.push((role.to_owned(), text.to_owned()));
        }
    }

    let (agent, engine) = {
        let mut db = store::connection().await?;
        let (space_id, agent) = match kind {
            Kind::Session => {
                let (session, _) = store::get(&mut db, "session", external).await?;
                let space_id = field(&session, "space_id").to_owned();
                let lead_id = field(&session, "lead_agent_id").to_owned();
                if lead_id.is_empty() {
                    return Err(Error::conflict("Add a lead agent to this space"));
                }
                let (agent, _) = store::get(&mut db, "agent", &lead_id).await?;
                (space_id, agent)
            }
            Kind::Agent => {
                let (agent, _) = store::get(&mut db, "agent", external).await?;
                (String::new(), agent)
            }
            _ => return Err(Error::not_found()),
        };
        let engine = daemon.engine(field(&agent, "engine_id"))?.clone();
        if let Some(card) =
            budget::blocked(&mut db, &space_id, field(&agent, "id"), &engine.id()).await?
        {
            return Err(Error::budget(&card));
        }
        (agent, engine)
    };

    let answer = turn::side_question(&daemon, &agent, &engine, question, quote, &history).await?;
    Ok(json_response(
        StatusCode::OK,
        json!({
            "answer": answer,
            "agent_id": field(&agent, "id"),
            "engine_id": engine.id(),
        }),
    ))
}

pub async fn pick_targets(
    db: &mut SqliteConnection,
    chat: &Chat,
    text: &str,
) -> Result<Vec<Value>> {
    if chat.kind == Kind::Agent {
        return Ok(vec![
            store::get(db, "agent", field(&chat.data, "agent_id"))
                .await?
                .0,
        ]);
    }
    let (space, _) = workspace::get_space(db, chat.space()).await?;
    let lead = if chat.kind == Kind::Session {
        field(&chat.data, "lead_agent_id")
    } else {
        field(&space, "lead_agent_id")
    };
    let mut targets = vec![];
    if chat.kind == Kind::Session {
        let mentions = text
            .split_whitespace()
            .filter_map(|word| word.strip_prefix('@'))
            .map(|word| {
                word.trim_end_matches(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
            });
        let roster = store::list(db, "agent", None).await?;
        for mention in mentions.filter(|mention| !mention.is_empty()) {
            let agent = roster.iter().find(|agent| {
                field(agent, "name").eq_ignore_ascii_case(mention) || field(agent, "id") == mention
            });
            if let Some(agent) = agent {
                if !space["agent_ids"]
                    .as_array()
                    .is_some_and(|ids| ids.contains(&agent["id"]))
                {
                    return Err(Error::new(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "outside_space",
                        "Mentioned agent is outside this space",
                    ));
                }
                if !targets.contains(agent) {
                    targets.push(agent.clone());
                }
            }
        }
    }
    if targets.is_empty() {
        if lead.is_empty() {
            return Err(Error::conflict("Add a lead agent to this space"));
        }
        if !space["agent_ids"]
            .as_array()
            .is_some_and(|ids| ids.iter().any(|id| id == lead))
        {
            return Err(Error::conflict("Assign a lead who belongs to this space"));
        }
        targets.push(store::get(db, "agent", lead).await?.0);
    }
    Ok(targets)
}

async fn slash(
    db: &mut SqliteConnection,
    daemon: &Daemon,
    chat: &Chat,
    agent: Option<&Value>,
    text: &str,
) -> Result<String> {
    let (verb, args) = text.split_once(' ').unwrap_or((text, ""));
    let agent = agent.ok_or_else(Error::not_found)?;
    match (chat.kind, verb) {
        (Kind::Agent, "/soul") => Ok(field(agent, "soul").into()),
        (Kind::Agent, "/skills") => Ok(agent["skills"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ")
            .if_empty("No skills assigned")),
        (_, "/memory") => Ok("No saved notes".into()),
        (Kind::Agent, "/engine") if args.trim().is_empty() => {
            Ok(daemon.engine(field(agent, "engine_id"))?.name.clone())
        }
        (Kind::Agent, "/engine") => {
            let id = field(agent, "id");
            if daemon.turns.status(id) != "idle" {
                return Err(Error::conflict("Agent is busy"));
            }
            let engine = daemon.engine(args.trim())?;
            let mut updated = agent.clone();
            updated["engine_id"] = json!(engine.id());
            store::save(db, &updated).await?;
            hub::emit(db, "node", "agent.updated", &updated).await?;
            Ok(format!("Engine set to {}", engine.name))
        }
        (_, "/agent") if chat.kind != Kind::Agent => Ok(field(agent, "name").into()),
        (_, "/goal") if chat.kind != Kind::Agent => Ok("No active goal".into()),
        (_, "/cost") if chat.kind != Kind::Agent => Ok("No cost reported".into()),
        (Kind::Agent, _) => {
            Ok("Available commands: /soul, /skills, /memory, /engine [engine_id]".into())
        }
        _ => Ok("Available commands: /agent, /goal, /memory, /cost".into()),
    }
}

trait EmptyString {
    fn if_empty(self, fallback: &str) -> Self;
}
impl EmptyString for String {
    fn if_empty(self, fallback: &str) -> Self {
        if self.is_empty() {
            fallback.into()
        } else {
            self
        }
    }
}

pub async fn welcome(daemon: &Inject<Daemon>, agent: Value, space: Option<Value>) -> Result<bool> {
    let engine = daemon.engine(field(&agent, "engine_id"))?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let mut chat = ensure(&mut tx, Kind::Agent, field(&agent, "id")).await?;
    if let Some(space) = &space {
        chat.data["space_id"] = space["id"].clone();
    }
    let started: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM messages WHERE chat_id = ?)")
            .bind(chat.id())
            .fetch_one(&mut *tx)
            .await?;
    if started || daemon.turns.busy(chat.id()) {
        return Ok(false);
    }
    let reservation = match daemon.turns.admit(&mut tx, &chat, &agent, engine).await {
        Ok(reservation) => reservation,
        Err(error) if error.1 == "budget_exhausted" => {
            budget::reconcile(&mut tx, Some(chat.space()), Some(field(&agent, "id"))).await?;
            tx.commit().await?;
            hub::notify(daemon);
            return Err(error);
        }
        Err(error) => return Err(error),
    };
    let mut task =
        "Introduce yourself briefly and ask what the user would like to work on.".to_owned();
    if let Some(space) = space {
        let sources = store::list(&mut tx, "source", Some(field(&space, "id"))).await?;
        task.push_str(&format!(
            " Mention the space {} and its sources: {}.",
            field(&space, "name"),
            sources
                .iter()
                .map(|source| field(source, "name"))
                .collect::<Vec<_>>()
                .join(", ")
                .if_empty("none")
        ));
    }
    tx.commit().await?;
    turn::launch(daemon, chat, reservation, task, String::new());
    Ok(true)
}

async fn stop(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    store::get(&mut db, "session", &id).await?;
    daemon.turns.stop(&id);
    Ok(StatusCode::ACCEPTED.into_response())
}

async fn search(req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let (_, limit, _) = page(&req)?;
    let q = crate::http::query(&req, "q").unwrap_or_default();
    let space = crate::http::query(&req, "space_id");
    let worktree = crate::http::query(&req, "worktree_id");
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let rows: Vec<String> = sqlx::query_scalar("SELECT s.data FROM entities s JOIN entities p ON s.parent=p.id
        WHERE s.kind='session' AND json_extract(p.data,'$.archived') IS NOT 1
        AND (? IS NULL OR s.parent=?) AND (? IS NULL OR json_extract(s.data,'$.worktree_id')=?)
        AND (instr(lower(json_extract(s.data,'$.title')),lower(?))>0 OR EXISTS
        (SELECT 1 FROM messages m,json_each(m.data,'$.parts') part WHERE m.chat_id=s.id AND instr(lower(json_extract(part.value,'$.text')),lower(?))>0))
        ORDER BY json_extract(s.data,'$.updated_at') DESC LIMIT ?")
        .bind(&space).bind(&space).bind(&worktree).bind(&worktree).bind(&q).bind(&q).bind(limit).fetch_all(&mut *tx).await?;
    let items: Result<Vec<Value>> = rows.iter().map(|row| store::parse(row)).collect();
    Ok(snapshot(store::items(items?), seq, None))
}
