//! Spaces and who is in them.

use domain::ops::{Spend, Whose};
use domain::spaces::{Agent, Ids, Space, both, names, pick_lead};
use domain::{Error, Kind, Result};

use super::ports::{Adapters, Event, Kept, Neighbours, Node, Records, SpaceStore};
use super::{Snapshot, Spaces, invalid};
use crate::ops;
use crate::ports::{Changes, Database, Events, Moment, Transaction};
use crate::require_version;

/// A space that is not archived, with its version.
pub async fn get<S: SpaceStore>(tx: &mut S, id: &str) -> Result<(Space<S::Raw>, i64)> {
    let found = tx.space(id).await?;
    if found.0.archived {
        return Err(Error::not_found());
    }
    Ok(found)
}

/// Fails unless this agent may lead a space.
pub async fn ensure_can_lead(tx: &mut impl SpaceStore, agent: &str) -> Result<()> {
    match tx.agent_record(Kept::Active, agent).await {
        Ok((agent, _)) if agent.leads() => Ok(()),
        _ => Err(Error::new(
            Kind::OutsideSpace,
            "Pick an agent that can lead",
        )),
    }
}

/// The lead of a space: the one asked for, else the first member that may.
pub(super) async fn find_lead<S: SpaceStore>(
    tx: &mut S,
    agent_ids: &Ids,
    wanted: Option<&str>,
) -> Result<Option<String>> {
    let ids = agent_ids
        .as_ref()
        .ok_or_else(|| invalid("agent_ids must be an array"))?;
    let mut members = Vec::new();
    for id in ids {
        let id = id.as_deref().ok_or_else(|| invalid("Invalid agent ID"))?;
        let (agent, _) = tx.agent_record(Kept::Active, id).await?;
        members.push((id.to_owned(), agent.leads()));
    }
    pick_lead(&members, wanted)
}

/// Writes the other side of the link into every agent of the space, also the ones that left.
async fn link<S: SpaceStore>(tx: &mut S, space: &Space<S::Raw>, before: &Ids) -> Result<()> {
    if space.agent_ids.is_none() {
        return Err(invalid("agent_ids must be an array"));
    }
    for id in both(&space.agent_ids, before) {
        let (mut agent, _) = tx.agent_record(Kept::Active, id).await?;
        let ids = agent.space_ids.as_mut().ok_or_else(Error::internal)?;
        ids.retain(|other| other.as_deref() != Some(&space.id));
        if names(&space.agent_ids, id) {
            ids.push(Some(space.id.clone()));
        }
        tx.save_agent(&agent).await?;
    }
    Ok(())
}

/// Makes a space in the caller's transaction.
pub async fn create_in<S: SpaceStore>(tx: &mut S, input: &S::Raw) -> Result<S::Raw> {
    let mut space = tx.new_space(input);
    let budget = tx.check_budget(&S::space_record(&space));
    space.check(budget)?;
    space.lead_agent_id = find_lead(tx, &space.agent_ids, space.lead_agent_id.as_deref()).await?;
    tx.insert_space(&space).await?;
    link(tx, &space, &Some(vec![])).await?;
    let record = S::space_record(&space);
    tx.publish(&Event::SpaceCreated(record.clone())).await?;
    Ok(record)
}

/// Picking a lead from outside the space adds it to the space.
pub async fn join<S: SpaceStore>(tx: &mut S, space: &mut Space<S::Raw>, agent: &str) -> Result<()> {
    let before = space.agent_ids.clone();
    let ids = space.agent_ids.as_mut().ok_or_else(Error::internal)?;
    if ids.iter().any(|id| id.as_deref() == Some(agent)) {
        return Ok(());
    }
    ensure_can_lead(tx, agent).await?;
    ids.push(Some(agent.to_owned()));
    space.lead_agent_id = find_lead(tx, &space.agent_ids, space.lead_agent_id.as_deref()).await?;
    tx.save_space(space).await?;
    link(tx, space, &before).await?;
    let record = S::space_record(space);
    tx.publish(&Event::SpaceUpdated(record)).await
}

/// A space and what was spent in it.
pub struct Shown<R> {
    pub record: R,
    pub spend: Spend,
}

async fn shown<S: SpaceStore>(tx: &mut S, space: &Space<S::Raw>) -> Result<Shown<S::Raw>> {
    let whose = Whose {
        space: Some(&space.id),
        agent: None,
    };
    let spend = ops::spend(tx, whose).await?;
    Ok(Shown {
        record: S::space_record(space),
        spend,
    })
}

type Raw<A> = <<<A as Adapters>::Db as Database>::Tx as Records>::Raw;

impl<A: Adapters> Spaces<A> {
    pub async fn spaces(&self) -> Result<Snapshot<Vec<Shown<Raw<A>>>>> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        let mut data = Vec::new();
        for space in tx.spaces().await? {
            if !space.archived {
                data.push(shown(&mut tx, &space).await?);
            }
        }
        Ok(Snapshot { data, head })
    }

    pub async fn space(&self, id: &str) -> Result<(Snapshot<Shown<Raw<A>>>, i64)> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        let (space, version) = get(&mut tx, id).await?;
        let data = shown(&mut tx, &space).await?;
        Ok((Snapshot { data, head }, version))
    }

    pub async fn create_space(&self, input: &Raw<A>) -> Result<Raw<A>> {
        let mut tx = self.db.begin().await?;
        let space = create_in(&mut tx, input).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(space)
    }

    /// `lead` is the lead that the request asks for.
    pub async fn update_space(
        &self,
        id: &str,
        expected: Option<i64>,
        input: &Raw<A>,
        lead: Option<&str>,
    ) -> Result<Raw<A>> {
        let mut tx = self.db.begin().await?;
        let (before, version) = get(&mut tx, id).await?;
        require_version(expected, version)?;
        let mut after = tx.changed_space(&before, input);
        let budget = tx.check_budget(&<A::Db as Database>::Tx::space_record(&after));
        after.check(budget)?;
        // It keeps its lead while that agent is in it.
        let kept = before
            .lead_agent_id
            .as_deref()
            .filter(|lead| names(&after.agent_ids, lead));
        after.lead_agent_id = find_lead(&mut tx, &after.agent_ids, lead.or(kept)).await?;
        tx.save_space(&after).await?;
        link(&mut tx, &after, &before.agent_ids).await?;
        let record = <A::Db as Database>::Tx::space_record(&after);
        tx.publish(&Event::SpaceUpdated(record.clone())).await?;
        let whose = Whose {
            space: Some(id),
            agent: None,
        };
        ops::reconcile(&mut tx, whose).await?;
        tx.commit().await?;
        self.node.resume_waiting();
        self.node.notify();
        Ok(record)
    }

    pub async fn archive_space(&self, id: &str) -> Result<()> {
        let mut tx = self.db.begin().await?;
        let (mut space, _) = get(&mut tx, id).await?;
        space.archived = true;
        tx.save_space(&space).await?;
        tx.publish(&Event::SpaceArchived(id.to_owned())).await?;
        let whose = Whose {
            space: Some(id),
            agent: None,
        };
        ops::reconcile(&mut tx, whose).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(())
    }
}

/// Used by the agent rules: every space of these two lists, once.
pub(super) fn linked<'a, R>(agent: &'a Agent<R>, before: Option<&'a Agent<R>>) -> Vec<&'a str> {
    static NONE: Ids = None;
    let old = before.map_or(&NONE, |agent| &agent.space_ids);
    both(&agent.space_ids, old).into_iter().collect()
}
