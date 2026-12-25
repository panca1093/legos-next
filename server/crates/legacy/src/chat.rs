use axum::http::StatusCode;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::{Error, Result, body, json_response, workspace};
use crate::{
    Daemon, chat_area, hub, ops,
    store::{self, field},
    turn,
};
use domain::chat::{Member, addressed};

pub fn routes(route: &mut Router) {
    route.post("/agents/{id}/chat/side-question", direct_side_question);
    route.post("/sessions/{id}/side-question", side_question);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Session,
    Agent,
    Issue,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Session => "session",
            Self::Agent => "agent_chat",
            Self::Issue => "issue",
        }
    }
    pub fn topic(self, chat: &Value) -> String {
        match self {
            Self::Session => format!("session:{}", field(chat, "id")),
            Self::Agent => format!("agent:{}", field(chat, "agent_id")),
            Self::Issue => format!("issue:{}", field(chat, "id")),
        }
    }
    pub fn read_only(self) -> bool {
        matches!(self, Self::Agent)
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
    if kind == Kind::Agent {
        store::get(db, "agent", external).await?;
    }
    let data = if let Some(data) = lookup(db, kind, external).await? {
        data
    } else {
        let data = json!({"id":store::id("ach"),"created_at":store::now(),"agent_id":external});
        store::add(db, kind.name(), external, &data).await?;
        data
    };
    if kind != Kind::Agent {
        workspace::get_space(db, field(&data, "space_id")).await?;
    }
    Ok(Chat { kind, data })
}

pub async fn messages(
    db: &mut SqliteConnection,
    chat: &str,
    after: i64,
    limit: i64,
    latest: bool,
) -> Result<Vec<Value>> {
    let rows = infrastructure::chat::messages(db, chat, after, limit, latest).await?;
    rows.iter().map(|row| store::parse(row)).collect()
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
            ops::blocked(&mut db, &space_id, field(&agent, "id"), &engine.id()).await?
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
    let roster = match chat.kind {
        Kind::Session => store::list(db, "agent", None).await?,
        _ => vec![],
    };
    let named: Vec<Member> = roster
        .iter()
        .map(|agent| Member {
            id: field(agent, "id").into(),
            name: field(agent, "name").into(),
        })
        .collect();
    let members: Vec<String> = space["agent_ids"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|id| id.as_str().map(Into::into))
        .collect();
    let mut targets = vec![];
    for id in addressed(chat_area::info(chat).kind, text, &named, &members, lead)? {
        targets.push(match roster.iter().find(|agent| field(agent, "id") == id) {
            Some(agent) => agent.clone(),
            None => store::get(db, "agent", &id).await?.0,
        });
    }
    Ok(targets)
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
            ops::reconcile(&mut tx, Some(chat.space()), Some(field(&agent, "id"))).await?;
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
