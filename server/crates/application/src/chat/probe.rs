//! Testing an engine, after which its agent may say hello.

use serde_json::{Value, json};

use super::Chats;
use super::ports::Adapters;
use super::run::{Failed, Stage, Tx};
use super::send::Desk;
use crate::ports::Database;

impl<A: Adapters> Chats<A>
where
    A::Node: Stage<Tx<A>>,
{
    /// What the engine offers. An agent that runs on it greets its user, once.
    pub async fn test_engine(
        &self,
        engine_id: &str,
        agent: Option<&str>,
        space: Option<&str>,
    ) -> std::result::Result<Value, Failed<A>> {
        let engine = self.node.engine(engine_id)?;
        let (agent, space) = {
            let mut tx = self.db.read().await?;
            let agent = match agent {
                Some(id) => Some(self.node.find_agent(&mut tx, id).await?),
                None => None,
            };
            let space = match space {
                Some(id) => Some((id, self.node.space_name(&mut tx, id).await?)),
                None => None,
            };
            (agent, space)
        };
        let agent = agent.map(|agent| self.node.agent(&agent));
        let id = agent.as_ref().map(|agent| agent.id.as_str());
        let mut answer = self.node.try_engine(&engine, id).await?;
        if let Some(agent) = agent.as_ref().filter(|agent| agent.engine_id == engine_id) {
            let space = space.as_ref().map(|(id, name)| (*id, name.as_str()));
            answer["welcome_started"] = json!(self.welcome(&agent.id, space).await?);
        }
        Ok(answer)
    }
}
