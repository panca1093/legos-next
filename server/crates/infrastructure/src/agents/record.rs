//! The identity inside the stored agent, and proposals as they are stored and announced.

use domain::agents::{Decision, Identity, Proposal, Remembered};
use domain::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::db::internal;

fn text(agent: &Value, key: &str) -> Option<String> {
    agent[key].as_str().map(Into::into)
}

/// The identity of a stored agent.
pub fn read(agent: &Value) -> Identity {
    let remembered = |key: &str| Remembered {
        text: text(agent, key),
        hash: text(agent, &format!("{key}_hash")),
        truncated: agent[format!("{key}_truncated")] == true,
    };
    Identity {
        agent_id: text(agent, "id").unwrap_or_default(),
        role: text(agent, "role").unwrap_or_default(),
        created_at: text(agent, "created_at"),
        soul: remembered("soul"),
        instructions: remembered("instructions"),
    }
}

/// Writes what is remembered of the files into an agent, and touches nothing else.
pub fn write(identity: &Identity, agent: &mut Value) {
    for (key, remembered) in [
        ("soul", &identity.soul),
        ("instructions", &identity.instructions),
    ] {
        if remembered.hash.is_some() {
            agent[key] = json!(remembered.text);
            agent[format!("{key}_hash")] = json!(remembered.hash);
            agent[format!("{key}_truncated")] = json!(remembered.truncated);
        }
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct ProposalRecord {
    id: String,
    agent_id: String,
    base_hash: String,
    before: String,
    text: String,
    reason: String,
    state: String,
    created_at: String,
}

impl TryFrom<ProposalRecord> for Proposal {
    type Error = Error;

    fn try_from(r: ProposalRecord) -> Result<Self> {
        Ok(Self {
            state: Decision::ALL
                .into_iter()
                .find(|state| state.name() == r.state)
                .ok_or_else(Error::internal)?,
            id: r.id,
            agent_id: r.agent_id,
            base_hash: r.base_hash,
            before: r.before,
            text: r.text,
            reason: r.reason,
            created_at: r.created_at,
        })
    }
}

impl From<&Proposal> for ProposalRecord {
    fn from(proposal: &Proposal) -> Self {
        let p = proposal.clone();
        Self {
            id: p.id,
            agent_id: p.agent_id,
            base_hash: p.base_hash,
            before: p.before,
            text: p.text,
            reason: p.reason,
            state: p.state.name().into(),
            created_at: p.created_at,
        }
    }
}

pub(super) fn proposal(data: &str) -> Result<Proposal> {
    serde_json::from_str::<ProposalRecord>(data)
        .map_err(internal)?
        .try_into()
}
