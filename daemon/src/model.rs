use laravel::db::sqlx::{Connection, SqliteConnection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};
use std::time::Duration;

use crate::{
    Daemon, acp,
    chat::{self, Kind},
    http::{self, Error, Result, device},
    hub,
    store::{self, field},
    turn,
};

#[derive(Default)]
pub struct Models {
    config: String,
    current: String,
    pub(crate) items: Vec<Value>,
    effort_config: String,
    effort: String,
    pub(crate) efforts: Vec<Value>,
}

fn collect(options: &Value, key: &str, items: &mut Vec<Value>) {
    for option in options.as_array().into_iter().flatten() {
        if let Some(id) = option[key].as_str().filter(|id| !id.is_empty()) {
            items.push(json!({"id":id,"name":option["name"].as_str().unwrap_or(id)}));
        } else if option["options"].is_array() {
            collect(&option["options"], key, items);
        }
    }
}

impl Models {
    pub fn observe(&mut self, value: &Value) {
        if let Some(options) = value["configOptions"].as_array() {
            self.efforts.clear();
            self.effort.clear();
            self.effort_config.clear();
            if let Some(option) = options.iter().find(|v| {
                v["type"] == "select"
                    && (v["category"] == "thought_level"
                        || matches!(
                            field(v, "id"),
                            "reasoning_effort" | "reasoningEffort" | "effort"
                        ))
            }) {
                self.effort_config = field(option, "id").into();
                self.effort = field(option, "currentValue").into();
                collect(&option["options"], "value", &mut self.efforts);
            }
        }
        if let Some(config) = value["configOptions"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|option| option["category"] == "model" && option["type"] == "select")
        {
            self.config = field(config, "id").into();
            self.current = field(config, "currentValue").into();
            self.items.clear();
            collect(&config["options"], "value", &mut self.items);
        } else if self.config.is_empty()
            && let Some(models) = value.get("models")
        {
            self.current = field(models, "currentModelId").into();
            self.items.clear();
            collect(&models["availableModels"], "modelId", &mut self.items);
        }
    }

    pub fn response(&self) -> Value {
        let mut response = json!({"current_model_id":self.current,"items":self.items});
        if !self.efforts.is_empty() {
            response["efforts"] = json!(self.efforts);
            response["current_effort_id"] = json!(self.effort);
        }
        response
    }
}

pub async fn select(peer: &mut acp::Peer, model: &str) -> Result<()> {
    if peer.models.current == model {
        return Ok(());
    }
    if !peer.models.items.iter().any(|option| option["id"] == model) {
        return Err(Error::invalid("Choose a model advertised by the engine"));
    }
    let (method, input) = if peer.models.config.is_empty() {
        (
            "session/set_model",
            json!({"sessionId":peer.native_id,"modelId":model}),
        )
    } else {
        (
            "session/set_config_option",
            json!({"sessionId":peer.native_id,"configId":peer.models.config,"value":model}),
        )
    };
    peer.models.current = model.into();
    tokio::time::timeout(
        Duration::from_secs(12),
        peer.call(method, input, acp::setup),
    )
    .await
    .map_err(|_| Error::engine("The engine did not answer the model change"))?
    .map_err(|error| Error::engine(error.to_string()))?;
    if peer.models.current != model {
        return Err(Error::conflict("The engine did not select the model"));
    }
    Ok(())
}

pub async fn select_effort(peer: &mut acp::Peer, effort: &str) -> Result<()> {
    if peer.models.effort == effort {
        return Ok(());
    }
    if !peer.models.efforts.iter().any(|v| v["id"] == effort) {
        return Err(Error::invalid("Choose an effort advertised by the engine"));
    }
    let input =
        json!({"sessionId":peer.native_id,"configId":peer.models.effort_config,"value":effort});
    tokio::time::timeout(
        Duration::from_secs(12),
        peer.call("session/set_config_option", input, acp::setup),
    )
    .await
    .map_err(|_| Error::engine("The engine did not answer the effort change"))?
    .map_err(|e| Error::engine(e.to_string()))?;
    if peer.models.effort != effort {
        return Err(Error::conflict("The engine did not select the effort"));
    }
    Ok(())
}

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
    device::auth(req.headers()).await?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effort_options_follow_the_current_engine_configuration() {
        let mut models = Models::default();
        models.observe(&json!({"configOptions":[{"id":"thinking","category":"thought_level","type":"select","currentValue":"low","options":[{"value":"low"},{"value":"high","name":"High"}]}]}));
        assert_eq!(models.response()["current_effort_id"], "low");
        assert_eq!(models.response()["efforts"][1]["name"], "High");
        models.observe(&json!({"configOptions":[]}));
        assert!(models.response().get("efforts").is_none());
    }

    #[test]
    fn config_options_take_precedence_over_legacy_models() {
        let mut models = Models::default();
        models.observe(&json!({"models":{"currentModelId":"legacy","availableModels":[{"modelId":"legacy","name":"Legacy"}]}}));
        assert_eq!(models.response()["current_model_id"], "legacy");
        let legacy = models.response();
        assert_eq!(legacy["items"][0]["id"], "legacy");
        models.observe(&json!({"configOptions":[{"category":"model","type":"select","id":"model","currentValue":"small",
            "options":[{"options":[{"value":"small","name":"Small"},{"value":"large","name":"Large"}]}]}]}));
        assert_eq!(
            models.response()["items"],
            json!([{"id":"small","name":"Small"},{"id":"large","name":"Large"}])
        );
        assert_eq!(models.response()["current_model_id"], "small");
        models.observe(&json!({"models":{"currentModelId":"legacy"}}));
        assert_eq!(models.response()["current_model_id"], "small");
    }
}
