use std::sync::Arc;

use axum::http::StatusCode;
use laravel::db::sqlx::SqliteConnection;
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::{Error, Result, body, json_response};
use crate::{
    Daemon, chat_area,
    hub::ActivityLog,
    store::{self, field},
};
use infrastructure::chat as stored;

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

pub async fn ensure(db: &mut SqliteConnection, kind: Kind, external: &str) -> Result<Chat> {
    let data = stored::ensure(db, &ActivityLog, chat_area::kind(kind), external).await?;
    Ok(Chat { kind, data })
}

pub async fn write_message(
    db: &mut SqliteConnection,
    chat: &Chat,
    author: Value,
    parts: Value,
    state: &str,
) -> Result<Value> {
    let info = chat_area::info(chat);
    Ok(stored::write_message(db, &ActivityLog, &info, author, parts, state).await?)
}

pub async fn save_message(db: &mut SqliteConnection, msg: &Value) -> Result<()> {
    Ok(stored::save_message(db, msg).await?)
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

    let aside = chat_area::cases(Arc::from(daemon.clone()))
        .side_question(chat_area::kind(kind), external, question, quote, &history)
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

pub async fn pick_targets(
    db: &mut SqliteConnection,
    chat: &Chat,
    text: &str,
) -> Result<Vec<Value>> {
    let (info, lead) = (chat_area::info(chat), field(&chat.data, "lead_agent_id"));
    let found = application::chat::answering(&mut chat_area::within(db), &info, lead, text).await?;
    let mut agents = vec![];
    for agent in found {
        agents.push(store::get(db, "agent", &agent.id).await?.0);
    }
    Ok(agents)
}

pub async fn welcome(daemon: &Inject<Daemon>, agent: Value, space: Option<Value>) -> Result<bool> {
    let space = space.as_ref().map(|space| field(space, "id"));
    chat_area::cases(Arc::from(daemon.clone()))
        .welcome(field(&agent, "id"), space)
        .await
}
