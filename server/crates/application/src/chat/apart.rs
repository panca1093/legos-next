//! A side question: asked apart from the chat, and nothing of it is kept.

use domain::chat::ChatKind;
use domain::chat::prompt::side_question;
use domain::chat::turn::can_start;
use domain::ops::Whose;
use domain::{Error, Kind};
use serde_json::Value;

use super::Chats;
use super::ports::{Adapters, Records};
use super::run::{Failed, Stage, Tx};
use super::send::{Desk, Gate};
use crate::ports::Database;

pub struct Aside {
    pub answer: String,
    pub agent_id: String,
    pub engine_id: String,
}

impl<A: Adapters> Chats<A>
where
    A::Node: Stage<Tx<A>>,
{
    /// Asks the lead of a session, or the agent of an agent chat. `history`: earlier side questions
    /// and answers, each a role and a text.
    pub async fn side_question(
        &self,
        kind: ChatKind,
        external: &str,
        question: &str,
        quote: Option<&str>,
        history: &[(String, String)],
    ) -> std::result::Result<Aside, Failed<A>> {
        // TODO: side questions are not counted against the engine's two-turn limit or budget accounting
        let (agent, engine) = {
            let mut tx = self.db.read().await?;
            let (space, lead) = match kind {
                ChatKind::Session => {
                    let session = tx.chat_record(kind, external).await?;
                    let session: Value =
                        serde_json::from_str(&session).map_err(|_| Error::internal())?;
                    let of = |key: &str| session[key].as_str().unwrap_or("").to_owned();
                    let lead = of("lead_agent_id");
                    if lead.is_empty() {
                        let none = "Add a lead agent to this space";
                        return Err(Error::new(Kind::InvalidTransition, none).into());
                    }
                    (of("space_id"), lead)
                }
                _ => (String::new(), external.to_owned()),
            };
            let agent = self.node.find_agent(&mut tx, &lead).await?;
            let facts = self.node.agent(&agent);
            let engine = self.node.engine(&facts.engine_id)?;
            let whose = Whose {
                space: Some(&space),
                agent: Some(&facts.id),
            };
            let engine_id = self.node.facts(&engine).id;
            if let Some(card) = crate::ops::blocked(&mut tx, whose, &engine_id).await? {
                return Err(self.node.budget_error(&card));
            }
            (agent, engine)
        };
        let facts = self.node.facts(&engine);
        can_start(true, facts.read_only, facts.startable)?;
        let identity = self.node.identity_apart(&agent).await?;
        let prompt = side_question(
            &identity.name,
            &identity.role,
            &identity.text,
            question,
            quote,
            history,
        );
        Ok(Aside {
            answer: self.node.ask_apart(&engine, prompt).await?,
            agent_id: self.node.agent(&agent).id,
            engine_id: facts.id,
        })
    }
}
