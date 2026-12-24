use laravel::db::sqlx::{Connection, SqliteConnection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::{
    Daemon,
    chat::{self, Kind},
    http::{self, Error, Result},
    hub,
    store::{self, field},
    turn,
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

pub(crate) async fn save_selection(
    db: &mut SqliteConnection,
    chat: &chat::Chat,
    agent: &Value,
    wanted: &str,
    reply: &Value,
) -> Result<()> {
    let (mut data, _) = store::get(db, chat.kind.name(), chat.id()).await?;
    data["model"] = json!({"id":wanted,"engine_id":agent["engine_id"],"agent_id":agent["id"]});
    if let Some(data) = data.as_object_mut() {
        data.remove("effort");
    }
    if let Some(effort) = reply["current_effort_id"]
        .as_str()
        .filter(|v| !v.is_empty())
    {
        data["model"]["effort_id"] = json!(effort);
    }
    store::save(db, &data).await?;
    hub::emit(db, &chat.topic(), "chat.model_changed", reply).await?;
    Ok(())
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
    let (chat, agent, reservation) = {
        let mut db = store::connection().await?;
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        let chat = chat::ensure(&mut tx, kind, &external).await?;
        let agent = chat::pick_targets(&mut tx, &chat, "")
            .await?
            .into_iter()
            .next()
            .ok_or_else(Error::not_found)?;
        let engine = daemon.engine(field(&agent, "engine_id"))?;
        let read_only = turn::strict_read_only(
            &chat,
            engine,
            crate::access::level(&mut tx, &chat).await? == "plan",
        );
        turn::can_start(engine, read_only)?;
        let reservation = daemon.turns.reserve(&chat, &agent, engine)?;
        tx.commit().await?;
        (chat, agent, reservation)
    };
    let effort = body
        .get("effort_id")
        .map(|_| http::required(&body, "effort_id", 256))
        .transpose()?;
    let reply = turn::configure_model(&daemon, &chat, &reservation, wanted, effort).await?;
    let mut db = store::connection().await?;
    if let Some(wanted) = wanted {
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        save_selection(&mut tx, &chat, &agent, wanted, &reply).await?;
        tx.commit().await?;
        hub::notify(&daemon);
    } else if let Some(effort) = effort {
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        let (mut data, _) = store::get(&mut tx, chat.kind.name(), chat.id()).await?;
        data["effort"] = json!({"id":effort,"engine_id":agent["engine_id"],"agent_id":agent["id"]});
        store::save(&mut tx, &data).await?;
        hub::emit(&mut tx, &chat.topic(), "chat.model_changed", &reply).await?;
        tx.commit().await?;
        hub::notify(&daemon);
    }
    drop(reservation);
    Ok(http::snapshot(reply, store::head(&mut db).await?, None))
}
