use std::sync::Arc;

use application::chat::model::Choice;

use laravel::db::sqlx::SqliteConnection;
use serde_json::Value;

use crate::http::Result;
use laravel::prelude::Inject;

use crate::{
    Daemon, chat_area,
    hub::ActivityLog,
    store::{self, field},
};
use infrastructure::chat as stored;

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

/// For a space, which picks a model for its home chat inside its own transaction.
pub(crate) async fn save_selection(
    db: &mut SqliteConnection,
    chat: &Chat,
    agent: &Value,
    wanted: &str,
    reply: &Value,
) -> Result<()> {
    let choice = Choice {
        agent: field(agent, "id"),
        engine: field(agent, "engine_id"),
        model: Some(wanted),
        effort: None,
    };
    let info = chat_area::info(chat);
    Ok(application::chat::model::choose(&mut chat_area::within(db), &info, choice, reply).await?)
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
    let space = space
        .as_ref()
        .map(|space| (field(space, "id"), field(space, "name")));
    chat_area::cases(Arc::from(daemon.clone()))
        .welcome(field(&agent, "id"), space)
        .await
}
