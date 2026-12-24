//! The agent interfaces on one SQLite connection.

use std::future::Future;
use std::ops::DerefMut;

use application::agents::ports::{Identities, Neighbours};
use domain::Result;
use domain::agents::{Decision, Event, Identity, Proposal};
use laravel::db::sqlx::SqliteConnection;
use serde_json::{Value, json};

use super::record::{self, ProposalRecord};
use crate::db::{Session, all, internal, new_id, one, put, remove};
use crate::events::Stored;

const PROPOSAL: &str = "instruction_proposal";
const PURGE: &str = "agent_purge";

/// What the old code still answers for agents, inside the same transaction.
pub trait Host: Send + Sync {
    fn files_changed(
        &self,
        db: &mut SqliteConnection,
        agent: &str,
        files: &[&'static str],
    ) -> impl Future<Output = Result<()>> + Send;
}

impl<C, A> Neighbours for Session<C, A>
where
    C: DerefMut<Target = SqliteConnection> + Send,
    A: Host,
{
    async fn files_changed(&mut self, agent: &str, files: &[&'static str]) -> Result<()> {
        self.activity
            .files_changed(&mut self.conn, agent, files)
            .await
    }
}

fn parse(data: &str) -> Result<Value> {
    serde_json::from_str(data).map_err(internal)
}

impl<C, A> Identities for Session<C, A>
where
    C: DerefMut<Target = SqliteConnection> + Send,
    A: Send,
{
    async fn identity(&mut self, agent: &str) -> Result<Identity> {
        let (data, _) = one(self.conn(), "agent", agent).await?;
        Ok(record::read(&parse(&data)?))
    }

    async fn save_identity(&mut self, identity: &Identity) -> Result<()> {
        let mut fields = json!({});
        record::write(identity, &mut fields);
        put(self.conn(), "agent", "", &identity.agent_id, &fields).await
    }

    async fn require_any_agent(&mut self, id: &str) -> Result<()> {
        if one(self.conn(), "agent", id).await.is_err() {
            one(self.conn(), "archived_agent", id).await?;
        }
        Ok(())
    }

    async fn without_files(&mut self) -> Result<Vec<Identity>> {
        let mut found = vec![];
        for data in all(self.conn(), "agent", None).await? {
            let identity = record::read(&parse(&data)?);
            if identity.soul.hash.is_none() || identity.instructions.hash.is_none() {
                found.push(identity);
            }
        }
        Ok(found)
    }

    async fn save_proposal(&mut self, proposal: &Proposal) -> Result<()> {
        let record = ProposalRecord::from(proposal);
        let Proposal { id, agent_id, .. } = proposal;
        put(self.conn(), PROPOSAL, agent_id, id, &record).await
    }

    async fn proposal(&mut self, id: &str) -> Result<Proposal> {
        record::proposal(&one(self.conn(), PROPOSAL, id).await?.0)
    }

    async fn proposals(&mut self, agent: &str) -> Result<Vec<Proposal>> {
        let rows = all(self.conn(), PROPOSAL, Some(agent)).await?;
        rows.iter().map(|data| record::proposal(data)).collect()
    }

    fn new_proposal_id(&self) -> String {
        new_id("ins")
    }

    async fn add_purge(&mut self, agent: &str) -> Result<()> {
        put(self.conn(), PURGE, "", agent, &json!({"id":agent})).await
    }

    async fn purges(&mut self) -> Result<Vec<String>> {
        let rows = all(self.conn(), PURGE, None).await?;
        rows.iter()
            .map(|data| Ok(parse(data)?["id"].as_str().unwrap_or_default().into()))
            .collect()
    }

    async fn drop_purge(&mut self, agent: &str) -> Result<()> {
        remove(self.conn(), PURGE, agent).await
    }
}

impl Stored for Event {
    fn topic(&self) -> String {
        self.topic.into()
    }

    fn kind(&self) -> &'static str {
        if self.proposal.state == Decision::Pending {
            "instruction_proposal.requested"
        } else {
            "instruction_proposal.resolved"
        }
    }

    fn payload(&self) -> Value {
        json!(ProposalRecord::from(&self.proposal))
    }
}
