use std::sync::Arc;

use application::chat::model::Choice;
use laravel::db::sqlx::SqliteConnection;
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::Value;

use crate::{
    Daemon,
    chat::{self, Kind},
    chat_area,
    http::{self, Result},
    store::field,
};

pub fn routes(route: &mut Router) {
    route.get("/agents/{id}/chat/model", agent_get);
    route.post("/agents/{id}/chat/model", agent_post);
    route.get("/sessions/{id}/model", session_get);
    route.post("/sessions/{id}/model", session_post);
}

async fn agent_get(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    model(daemon, req, Kind::Agent, id, false).await
}
async fn agent_post(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    model(daemon, req, Kind::Agent, id, true).await
}
async fn session_get(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    model(daemon, req, Kind::Session, id, false).await
}
async fn session_post(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    model(daemon, req, Kind::Session, id, true).await
}

/// For a space, which picks a model for its home chat inside its own transaction.
pub(crate) async fn save_selection(
    db: &mut SqliteConnection,
    chat: &chat::Chat,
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

async fn model(
    daemon: Inject<Daemon>,
    req: Request,
    kind: Kind,
    external: String,
    select: bool,
) -> Result<Response> {
    let body = if select {
        http::body(&req)?
    } else {
        Value::Null
    };
    // An effort may be picked on its own, so that it does not pin the chat to a model.
    let wanted = if select && (body.get("model_id").is_some() || body.get("effort_id").is_none()) {
        Some(http::required(&body, "model_id", 256)?)
    } else {
        None
    };
    let effort = body
        .get("effort_id")
        .map(|_| http::required(&body, "effort_id", 256))
        .transpose()?;
    let (offered, head) = chat_area::cases(Arc::from(daemon.clone()))
        .model(chat_area::kind(kind), &external, wanted, effort)
        .await?;
    Ok(http::snapshot(offered, head, None))
}
