use laravel::db::sqlx::{Connection, SqliteConnection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::{
    Daemon,
    chat::{self, Chat, Kind},
    http::{self, Error, Result, device},
    hub,
    store::{self, field},
};

const LEVELS: [&str; 3] = ["plan", "accept-edits", "full-access"];

pub fn routes(route: &mut Router) {
    route.get("/agents/{id}/chat/access", agent_get);
    route.post("/agents/{id}/chat/access", agent_post);
    route.get("/spaces/{id}/goals-chat/access", goals_get);
    route.post("/spaces/{id}/goals-chat/access", goals_post);
    route.get("/sessions/{id}/access", session_get);
    route.post("/sessions/{id}/access", session_post);
}

async fn agent_get(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    access(daemon, req, Kind::Agent, id, false).await
}
async fn agent_post(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    access(daemon, req, Kind::Agent, id, true).await
}
async fn goals_get(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    access(daemon, req, Kind::Goals, id, false).await
}
async fn goals_post(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    access(daemon, req, Kind::Goals, id, true).await
}
async fn session_get(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    access(daemon, req, Kind::Session, id, false).await
}
async fn session_post(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    access(daemon, req, Kind::Session, id, true).await
}

fn own(data: &Value) -> Option<&'static str> {
    LEVELS.into_iter().find(|level| data["access"] == *level)
}

async fn reply(db: &mut SqliteConnection, data: &Value) -> Result<Value> {
    let default = crate::budget::level(db).await?;
    Ok(match own(data) {
        Some(level) => json!({"level":level,"source":"chat","default":default}),
        None => json!({"level":default,"source":"default","default":default}),
    })
}

async fn access(
    daemon: Inject<Daemon>,
    req: Request,
    kind: Kind,
    external: String,
    set: bool,
) -> Result<Response> {
    device::auth(req.headers()).await?;
    let wanted = if set {
        let body = http::body(&req)?;
        match body.get("level") {
            None => return Err(Error::invalid("level is required")),
            Some(Value::Null) => Some(None),
            Some(value) => Some(Some(
                LEVELS
                    .into_iter()
                    .find(|level| value == level)
                    .ok_or_else(|| {
                        Error::invalid("level must be plan, accept-edits or full-access")
                    })?,
            )),
        }
    } else {
        None
    };
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let chat = chat::ensure(&mut tx, kind, &external).await?;
    let (mut data, _) = store::get(&mut tx, kind.name(), chat.id()).await?;
    let Some(wanted) = wanted else {
        let body = reply(&mut tx, &data).await?;
        return Ok(http::snapshot(body, store::head(&mut tx).await?, None));
    };
    if wanted == Some("plan") {
        let agent = chat::pick_targets(&mut tx, &chat, "")
            .await?
            .into_iter()
            .next()
            .ok_or_else(Error::not_found)?;
        if !daemon.engine(field(&agent, "engine_id"))?.read_only() {
            return Err(crate::turn::read_only_unsupported());
        }
    }
    match wanted {
        Some(level) => data["access"] = json!(level),
        None => {
            data.as_object_mut().map(|data| data.remove("access"));
        }
    }
    store::save(&mut tx, &data).await?;
    let body = reply(&mut tx, &data).await?;
    hub::emit(&mut tx, &chat.topic(), "chat.access_changed", &body).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(http::snapshot(body, store::head(&mut db).await?, None))
}

pub async fn level(db: &mut SqliteConnection, chat: &Chat) -> Result<&'static str> {
    let mut data = chat.data.clone();
    if chat.kind == Kind::Issue
        && let Ok((goal, _)) = store::get(db, "goal", field(&chat.data, "goal_id")).await
    {
        let (kind, external) = if !field(&goal, "agent_chat_agent_id").is_empty() {
            (Kind::Agent, field(&goal, "agent_chat_agent_id"))
        } else if field(&goal, "session_id").is_empty() {
            (Kind::Goals, field(&goal, "space_id"))
        } else {
            (Kind::Session, field(&goal, "session_id"))
        };
        data = chat::lookup(db, kind, external)
            .await
            .ok()
            .flatten()
            .unwrap_or_default();
    } else if let Ok((live, _)) = store::get(db, chat.kind.name(), chat.id()).await {
        data = live;
    }
    match own(&data) {
        Some(level) => Ok(level),
        None => crate::budget::level(db).await,
    }
}
