//! Which model and effort a chat runs on, and choosing them.

use domain::chat::turn::can_start;
use domain::chat::{ChatInfo, ChatKind, Event, strict_read_only};
use domain::{Error, Kind, Result};
use serde_json::{Value, json};

use super::Chats;
use super::ports::{Adapters, ChatStore};
use super::run::{Failed, Stage, Tx};
use super::send::{Desk, Gate};
use crate::ports::{Changes, Database, Moment, Transaction};

/// A choice names the engine and agent it is for, and counts for them only.
fn fits(choice: &Value, agent: &str, engine: &str) -> bool {
    choice["engine_id"] == engine && choice["agent_id"] == agent
}

/// The chat's own choice (a handoff sets one), else the model in the agent's settings.
pub async fn wanted(
    tx: &mut impl ChatStore,
    model: &Value,
    effort: &Value,
    agent: &str,
    engine: &str,
) -> Result<Value> {
    let mut wanted = if fits(model, agent, engine) {
        model.clone()
    } else {
        match tx.chat_record(ChatKind::Agent, agent).await {
            Ok(record) => serde_json::from_str::<Value>(&record)
                .ok()
                .map(|record| record["model"].clone())
                .filter(|model| fits(model, agent, engine))
                .unwrap_or(Value::Null),
            Err(error) if error.kind == Kind::NotFound => Value::Null,
            Err(error) => return Err(error),
        }
    };
    if fits(effort, agent, engine) {
        wanted["effort_id"] = effort["id"].clone();
    }
    Ok(wanted)
}

/// What was picked for a chat.
pub struct Choice<'a> {
    pub agent: &'a str,
    pub engine: &'a str,
    pub model: Option<&'a str>,
    /// Picked on its own, so that it does not pin the chat to a model.
    pub effort: Option<&'a str>,
}

/// Saves the choice on the chat and tells it, with what the engine offers now. A new model drops an
/// effort picked before, and keeps the one the engine has now.
pub async fn choose(
    tx: &mut impl ChatStore,
    chat: &ChatInfo,
    choice: Choice<'_>,
    offered: &Value,
) -> Result<()> {
    let external = match chat.kind {
        ChatKind::Session => &chat.id,
        _ => &chat.agent_id,
    };
    let record = tx.chat_record(chat.kind, external).await?;
    let mut record: Value = serde_json::from_str(&record).map_err(|_| Error::internal())?;
    let Choice { agent, engine, .. } = choice;
    if let Some(model) = choice.model {
        record["model"] = json!({"id":model,"engine_id":engine,"agent_id":agent});
        if let Some(record) = record.as_object_mut() {
            record.remove("effort");
        }
        if let Some(effort) = offered["current_effort_id"]
            .as_str()
            .filter(|effort| !effort.is_empty())
        {
            record["model"]["effort_id"] = json!(effort);
        }
    } else if let Some(effort) = choice.effort {
        record["effort"] = json!({"id":effort,"engine_id":engine,"agent_id":agent});
    }
    tx.save_chat(&record).await?;
    tx.publish(&Event::ModelChanged {
        topic: chat.topic(),
        data: offered.to_string(),
    })
    .await
}

impl<A: Adapters> Chats<A>
where
    A::Node: Stage<Tx<A>>,
{
    /// What the engine of a chat offers, after picking a model or an effort if one is named.
    /// Returns it with the number of the newest event.
    pub async fn model(
        &self,
        kind: ChatKind,
        external: &str,
        model: Option<&str>,
        effort: Option<Result<&str>>,
    ) -> std::result::Result<(Value, i64), Failed<A>> {
        let (chat, agent, engine, mut slot) = {
            let mut tx = self.db.begin().await?;
            let chat = self.node.open(&mut tx, kind, external).await?;
            let agent = self
                .node
                .targets(&mut tx, &chat, "")
                .await?
                .into_iter()
                .next()
                .ok_or_else(Error::not_found)?;
            let engine = self.node.engine(&self.node.agent(&agent).engine_id)?;
            let (about, facts) = (self.node.about(&chat), self.node.facts(&engine));
            let plan = self.node.plan_only(&mut tx, &chat).await?;
            let read_only = strict_read_only(about.kind, about.read_only, facts.read_only, plan);
            can_start(read_only, facts.read_only, facts.startable)?;
            let slot = self.node.reserve(&chat, &agent, &engine)?;
            tx.commit().await?;
            (chat, agent, engine, slot)
        };
        // Refused only now: a missing or busy chat is said first.
        let effort = effort.transpose()?;
        let offered = self.node.offer(&chat, &mut slot, model, effort).await?;
        if model.is_some() || effort.is_some() {
            let info = self.node.turn_chat(&chat).info();
            let (agent, engine) = (self.node.agent(&agent).id, self.node.facts(&engine).id);
            let choice = Choice {
                agent: &agent,
                engine: &engine,
                model,
                effort,
            };
            let mut tx = self.db.begin().await?;
            choose(&mut tx, &info, choice, &offered).await?;
            tx.commit().await?;
            self.node.notify();
        }
        drop(slot);
        let head = self.db.read().await?.head().await?;
        Ok((offered, head))
    }
}

/// The model picker must still open when a required model is missing, or no other can be picked.
pub fn optional_unless_strict(model: &mut serde_json::Value, strict: bool) {
    if !strict && model.is_object() {
        model["required"] = serde_json::Value::Bool(false);
    }
}

#[cfg(test)]
mod optional_tests {
    use super::*;

    #[test]
    fn a_missing_model_stays_required_only_in_a_strict_turn() {
        let after = |strict| {
            let mut model = serde_json::json!({"required":true});
            optional_unless_strict(&mut model, strict);
            model["required"] == true
        };
        assert!(after(true) && !after(false));
    }
}
