//! The models and efforts that an engine offers in a session.

use std::time::Duration;

use domain::{Error, Kind, Result};
use serde_json::{Value, json};

use super::acp;

fn field<'a>(data: &'a Value, key: &str) -> &'a str {
    data[key].as_str().unwrap_or("")
}

fn invalid(detail: &str) -> Error {
    Error::new(Kind::Validation, detail)
}

fn failed(detail: impl Into<String>) -> Error {
    Error::new(Kind::Engine, detail)
}

#[derive(Default)]
pub struct Models {
    config: String,
    current: String,
    pub items: Vec<Value>,
    effort_config: String,
    effort: String,
    pub efforts: Vec<Value>,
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
        return Err(invalid("Choose a model advertised by the engine"));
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
    .map_err(|_| failed("The engine did not answer the model change"))?
    .map_err(|error| failed(error.to_string()))?;
    if peer.models.current != model {
        return Err(Error::new(
            Kind::InvalidTransition,
            "The engine did not select the model",
        ));
    }
    Ok(())
}

pub async fn select_effort(peer: &mut acp::Peer, effort: &str) -> Result<()> {
    if peer.models.effort == effort {
        return Ok(());
    }
    if !peer.models.efforts.iter().any(|v| v["id"] == effort) {
        return Err(invalid("Choose an effort advertised by the engine"));
    }
    let input =
        json!({"sessionId":peer.native_id,"configId":peer.models.effort_config,"value":effort});
    tokio::time::timeout(
        Duration::from_secs(12),
        peer.call("session/set_config_option", input, acp::setup),
    )
    .await
    .map_err(|_| failed("The engine did not answer the effort change"))?
    .map_err(|e| failed(e.to_string()))?;
    if peer.models.effort != effort {
        return Err(Error::new(
            Kind::InvalidTransition,
            "The engine did not select the effort",
        ));
    }
    Ok(())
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
