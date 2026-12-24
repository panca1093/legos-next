//! Creating, changing, archiving and deleting agents, and the spaces they are in.

use domain::agents::Name;
use domain::engines::Engine;
use domain::ops::{Spend, Whose};
use domain::spaces::{Agent, Given, both, check_character, circle, names};
use domain::{Error, Kind, Result};

use super::ports::{Adapters, Event, Kept, Neighbours, Node, Records, SpaceStore};
use super::space::{find_lead, get};
use super::{Snapshot, Spaces, conflict, invalid, no_record};
use crate::agents::{
    self as identity, Refusal,
    ports::{Files, Identities, Neighbours as _},
};
use crate::engines::ports::Probes;
use crate::ports::{Changes, Database, Events, Moment, Transaction};
use crate::{memory, ops, require_version};

/// An agent with what is worked out for an answer.
pub struct Shown<R> {
    pub record: R,
    pub ready: bool,
    pub identity_folder: String,
    pub status: &'static str,
    pub spend: Spend,
}

/// A new agent as the request describes it.
pub struct NewAgent<'a, R> {
    pub input: &'a R,
    pub soul: Given<String>,
    pub engine_id: Given<String>,
    /// The standing access of its own chat.
    pub level: Option<&'static str>,
}

/// A change of an agent as the request describes it, without its soul.
pub struct AgentChange<'a, R> {
    pub input: &'a R,
    pub expected: Option<i64>,
    /// The hash of SOUL.md the text was written against, and the text.
    pub soul: Option<Result<(&'a str, &'a str)>>,
    pub names_manager: bool,
}

/// The agent of an engine as the request asks for it.
pub struct EngineAgent {
    pub name: Given<String>,
    pub character: Given<String>,
    pub space: Option<String>,
    pub model: Option<Given<String>>,
}

async fn show<A: Adapters>(
    spaces: &Spaces<A>,
    tx: &mut <A::Db as Database>::Tx,
    agent: &Agent<<<A::Db as Database>::Tx as Records>::Raw>,
) -> Result<Shown<<<A::Db as Database>::Tx as Records>::Raw>> {
    let engine_id = agent.engine_id.text().unwrap_or_default();
    let ready = match spaces.node.engines().iter().find(|e| e.id() == engine_id) {
        Some(engine) => {
            tx.probe(engine).await?.0.ok == Some(true) && spaces.node.is_installed(engine)
        }
        None => false,
    };
    let identity_folder = spaces.node.identity_folder(&agent.id)?;
    let status = spaces.node.status(&agent.id);
    let whose = Whose {
        space: None,
        agent: Some(&agent.id),
    };
    Ok(Shown {
        record: <A::Db as Database>::Tx::record(agent),
        ready,
        identity_folder,
        status,
        spend: ops::spend(tx, whose).await?,
    })
}

async fn check_reporting<S: SpaceStore>(tx: &mut S, agent: &mut Agent<S::Raw>) -> Result<()> {
    let mut manager = agent.check_manager()?;
    let mut seen = std::collections::HashSet::from([agent.id.clone()]);
    while manager != "human" {
        circle(&mut seen, &manager)?;
        let parent =
            no_record(tx.agent_record(Kept::Active, &manager).await)?.ok_or_else(|| {
                Error::new(
                    Kind::Unprocessable,
                    "reports_to must reference an existing agent or human",
                )
            })?;
        manager = parent.manager().to_owned();
    }
    Ok(())
}

/// Checks an agent as it is about to be stored.
async fn validate<S: SpaceStore>(
    tx: &mut S,
    engines: &[Engine],
    agent: &mut Agent<S::Raw>,
) -> Result<()> {
    let budget = tx.check_budget(&S::record(agent));
    let engine = agent.check(budget)?;
    if !engines.iter().any(|e| e.id() == engine) {
        return Err(Error::not_found());
    }
    check_reporting(tx, agent).await?;
    let ids = agent
        .space_ids
        .as_ref()
        .ok_or_else(|| invalid("space_ids must be an array"))?;
    for id in ids {
        tx.space(id.as_deref().ok_or_else(|| invalid("Invalid space ID"))?)
            .await?;
    }
    Ok(())
}

/// Writes the other side of the link into every space of the agent, also the ones it left.
pub async fn link<S: SpaceStore>(
    tx: &mut S,
    agent: &Agent<S::Raw>,
    before: Option<&Agent<S::Raw>>,
) -> Result<()> {
    if agent.space_ids.is_none() {
        return Err(invalid("space_ids must be an array"));
    }
    let old = before.and_then(|agent| agent.space_ids.clone());
    for id in both(&agent.space_ids, &old) {
        let (mut space, _) = tx.space(id).await?;
        let listed = names(&agent.space_ids, id);
        if let Some(ids) = space.agent_ids.as_mut() {
            if listed && !ids.iter().any(|i| i.as_deref() == Some(&agent.id)) {
                ids.push(Some(agent.id.clone()));
            }
            if !listed {
                ids.retain(|i| i.as_deref() != Some(&agent.id));
            }
        }
        if space.lead_agent_id.is_none() && listed && agent.leads() {
            space.lead_agent_id = Some(agent.id.clone());
        } else if space.lead_agent_id.as_deref() == Some(&agent.id) && (!listed || !agent.leads()) {
            space.lead_agent_id = find_lead(tx, &space.agent_ids, None).await?;
        }
        tx.save_space(&space).await?;
    }
    Ok(())
}

/// Makes the identity files of a new agent and remembers them in it.
async fn provision<S: SpaceStore>(files: &impl Files, agent: &mut Agent<S::Raw>) -> Result<()> {
    let mut known = S::identity_of(agent);
    identity::provision(files, &mut known).await?;
    S::remember(agent, &known);
    Ok(())
}

/// Makes an agent in the caller's transaction. `soul` is the text the request names.
pub async fn create_in<S: SpaceStore>(
    tx: &mut S,
    engines: &[Engine],
    files: &impl Files,
    input: &S::Raw,
    soul: &Given<String>,
) -> Result<Agent<S::Raw>> {
    let mut agent = tx.new_agent(input);
    if *soul != Given::Absent {
        Name::Soul.check(soul.text())?;
    }
    validate(tx, engines, &mut agent).await?;
    provision::<S>(files, &mut agent).await?;
    tx.insert_agent(&agent).await?;
    link(tx, &agent, None).await?;
    tx.publish(&Event::AgentCreated(S::record(&agent))).await?;
    Ok(agent)
}

/// The agent that backs the direct chats on an engine, made on first need.
pub async fn of_engine<S: SpaceStore>(
    tx: &mut S,
    files: &impl Files,
    engine: &Engine,
) -> Result<Agent<S::Raw>> {
    if let Some(agent) = tx.implicit_agent(&engine.id()).await? {
        return Ok(agent);
    }
    let mut agent = tx.new_engine_agent(engine);
    provision::<S>(files, &mut agent).await?;
    tx.insert_agent(&agent).await?;
    tx.publish(&Event::AgentCreated(S::record(&agent))).await?;
    Ok(agent)
}

/// An agent that something still needs stays.
async fn check_removal<A: Adapters>(
    spaces: &Spaces<A>,
    tx: &mut <A::Db as Database>::Tx,
    agent: &Agent<<<A::Db as Database>::Tx as Records>::Raw>,
) -> Result<()> {
    if spaces.node.status(&agent.id) != "idle" {
        return Err(conflict("Agent is busy"));
    }
    if !matches!(agent.implicit_engine, Given::Absent | Given::Null) {
        return Err(conflict(
            "An engine's built-in agent cannot be archived or deleted",
        ));
    }
    if tx.is_home_agent(&agent.id).await? {
        return Err(conflict("The home agent cannot be archived or deleted"));
    }
    if tx.leads_session(&agent.id).await? {
        return Err(conflict("Change the lead of this agent's sessions first"));
    }
    Ok(())
}

async fn everyone<S: SpaceStore>(tx: &mut S) -> Result<Vec<Agent<S::Raw>>> {
    let mut all = tx.agent_records(Kept::Active).await?;
    all.extend(tx.agent_records(Kept::Archived).await?);
    Ok(all)
}

/// Takes an archived or restored manager out of the lines that waited for it.
async fn update_manager_links<S: SpaceStore>(tx: &mut S, id: &str, restore: bool) -> Result<()> {
    for mut child in everyone(tx).await? {
        let Some(index) = child.archived_managers.iter().position(|m| m == id) else {
            continue;
        };
        if restore {
            let fallback = std::mem::replace(&mut child.reports_to, Given::Is(id.to_owned()));
            match check_reporting(tx, &mut child).await {
                Ok(()) => child.archived_managers.truncate(index),
                Err(error) if error.kind == Kind::Unprocessable => {
                    child.reports_to = fallback;
                    child.archived_managers.remove(index);
                }
                Err(error) => return Err(error),
            }
        } else {
            child.archived_managers.remove(index);
        }
        tx.save_agent(&child).await?;
        tx.publish(&Event::AgentUpdated(S::record(&child))).await?;
    }
    Ok(())
}

type Raw<A> = <<<A as Adapters>::Db as Database>::Tx as Records>::Raw;

impl<A: Adapters> Spaces<A> {
    pub async fn agents(&self, kept: Kept) -> Result<Snapshot<Vec<Shown<Raw<A>>>>> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        let mut data = Vec::new();
        for agent in tx.agent_records(kept).await? {
            data.push(show(self, &mut tx, &agent).await?);
        }
        Ok(Snapshot { data, head })
    }

    pub async fn agent(&self, id: &str) -> Result<(Snapshot<Shown<Raw<A>>>, i64)> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        let (agent, version) = tx.agent_record(Kept::Active, id).await?;
        let data = show(self, &mut tx, &agent).await?;
        Ok((Snapshot { data, head }, version))
    }

    async fn view(&self, agent: &Agent<Raw<A>>) -> Result<Shown<Raw<A>>> {
        let mut tx = self.db.read().await?;
        show(self, &mut tx, agent).await
    }

    pub async fn create_agent(&self, new: NewAgent<'_, Raw<A>>) -> Result<Shown<Raw<A>>> {
        let mut tx = self.db.begin().await?;
        if new.level == Some("plan") {
            let id = new.engine_id.required("engine_id", 60)?;
            let engine = self.node.engines().iter().find(|e| e.id() == id);
            if !engine.ok_or_else(Error::not_found)?.read_only() {
                return Err(Error::new(
                    Kind::EngineUnsupported,
                    "The engine cannot enforce read-only mode",
                ));
            }
        }
        let engines = self.node.engines();
        let agent = create_in(&mut tx, engines, &self.files, new.input, &new.soul).await?;
        if let Some(level) = new.level {
            tx.start_with(&agent.id, level).await?;
        }
        tx.commit().await?;
        self.node.notify();
        self.view(&agent).await
    }

    pub async fn update_agent(
        &self,
        id: &str,
        change: AgentChange<'_, Raw<A>>,
    ) -> std::result::Result<Shown<Raw<A>>, Refusal> {
        let mut tx = self.db.begin().await?;
        let (before, version) = tx.agent_record(Kept::Active, id).await?;
        let soul = change.soul.transpose()?;
        if soul.is_none() {
            require_version(change.expected, version)?;
        }
        let mut after = tx.changed_agent(&before, change.input);
        if change.names_manager {
            after.archived_managers.clear();
        }
        if after.engine_id != before.engine_id {
            if self.node.status(id) != "idle" {
                return Err(conflict("Agent is busy").into());
            }
            // It no longer backs its old engine; that engine gets a fresh built-in agent when next needed.
            after.implicit_engine = Given::Null;
        }
        validate(&mut tx, self.node.engines(), &mut after).await?;
        let mut changed = vec![];
        if let Some((expected, text)) = soul {
            let mut known = <A::Db as Database>::Tx::identity_of(&after);
            (_, changed) =
                identity::write_file(&self.files, &mut known, Name::Soul, expected, text).await?;
            <A::Db as Database>::Tx::remember(&mut after, &known);
        }
        tx.save_agent(&after).await?;
        link(&mut tx, &after, Some(&before)).await?;
        if changed.is_empty() {
            let record = <A::Db as Database>::Tx::record(&after);
            tx.publish(&Event::AgentUpdated(record)).await?;
        } else {
            tx.files_changed(id, &changed).await?;
        }
        let whose = Whose {
            space: None,
            agent: Some(id),
        };
        ops::reconcile(&mut tx, whose).await?;
        tx.commit().await?;
        if after.skills != before.skills {
            self.node.restart_engines();
        }
        self.node.resume_waiting();
        self.node.notify();
        Ok(self.view(&after).await?)
    }

    pub async fn set_archived(&self, id: &str, archived: bool) -> Result<Shown<Raw<A>>> {
        let mut tx = self.db.begin().await?;
        // Existing dispatch and assignment paths only resolve active agents.
        let (from, to) = if archived {
            (Kept::Active, Kept::Archived)
        } else {
            (Kept::Archived, Kept::Active)
        };
        let (mut agent, _) = tx.agent_record(from, id).await?;
        if archived {
            check_removal(self, &mut tx, &agent).await?;
            for mut child in everyone(&mut tx).await? {
                if child.reports_to.text() == Some(id) {
                    // Nested archives append fallbacks after the agent's original manager.
                    child.archived_managers.push(id.to_owned());
                    child.reports_to = agent.reports_to.clone();
                    tx.save_agent(&child).await?;
                    let record = <A::Db as Database>::Tx::record(&child);
                    tx.publish(&Event::AgentUpdated(record)).await?;
                }
            }
            let mut removed = agent.clone();
            removed.space_ids = Some(vec![]);
            link(&mut tx, &removed, Some(&agent)).await?;
        } else {
            validate(&mut tx, self.node.engines(), &mut agent).await?;
        }
        agent.archived = archived;
        tx.move_agent(&agent, to).await?;
        if !archived {
            update_manager_links(&mut tx, id, true).await?;
            link(&mut tx, &agent, None).await?;
        }
        let record = <A::Db as Database>::Tx::record(&agent);
        tx.publish(&Event::AgentUpdated(record)).await?;
        let shown = show(self, &mut tx, &agent).await?;
        tx.commit().await?;
        self.node.restart_engines();
        self.node.notify();
        Ok(shown)
    }

    pub async fn delete_agent(&self, id: &str, confirmed: bool) -> Result<()> {
        let mut tx = self.db.begin().await?;
        if !confirmed {
            return Err(conflict("Archive the agent and confirm permanent deletion"));
        }
        if tx.purges().await?.iter().any(|purge| purge == id) {
            identity::finish_purge(&mut tx, &self.files, id).await?;
            return tx.commit().await;
        }
        let (agent, _) = tx.agent_record(Kept::Archived, id).await?;
        check_removal(self, &mut tx, &agent).await?;
        if tx.owns_routines(id).await? {
            return Err(conflict(
                "Reassign this agent's routines before deleting it",
            ));
        }
        self.files.folder(id)?;
        update_manager_links(&mut tx, id, false).await?;
        for note in tx.unread_notes(id).await? {
            memory::remove(&mut tx, &note).await?;
        }
        tx.delete_agent(id).await?;
        tx.publish(&Event::<Raw<A>>::AgentDeleted(id.to_owned()))
            .await?;
        let whose = Whose {
            space: None,
            agent: Some(id),
        };
        ops::reconcile(&mut tx, whose).await?;
        tx.add_purge(id).await?;
        tx.commit().await?;
        self.node.notify();
        self.node.resume_waiting();
        let mut tx = self.db.begin().await?;
        identity::finish_purge(&mut tx, &self.files, id).await?;
        tx.commit().await
    }

    /// The engine by this id, when it is there to run.
    pub fn installed_engine(&self, id: &str) -> Result<&Engine> {
        let engine = self
            .node
            .engines()
            .iter()
            .find(|e| e.id() == id)
            .ok_or_else(Error::not_found)?;
        if !self.node.is_installed(engine) {
            return Err(conflict("Engine is not installed"));
        }
        Ok(engine)
    }

    pub async fn engine_agent(&self, engine_id: &str, asked: EngineAgent) -> Result<Shown<Raw<A>>> {
        let engine = self.installed_engine(engine_id)?;
        // Verify the model before taking the writer lock or changing an existing teammate.
        let selected = match &asked.model {
            Some(model) => {
                let wanted = model.required("model_id", 256)?;
                Some(self.node.check_model(engine, wanted).await?)
            }
            None => None,
        };
        let mut tx = self.db.begin().await?;
        let mut agent = of_engine(&mut tx, &self.files, engine).await?;
        let before = agent.clone();
        if asked.name != Given::Absent {
            agent.name = Given::Is(asked.name.required("name", 40)?.to_owned());
        }
        if asked.character != Given::Absent {
            agent.character = asked.character;
            check_character(&agent.character)?;
        }
        if agent != before {
            tx.save_agent(&agent).await?;
            let record = <A::Db as Database>::Tx::record(&agent);
            tx.publish(&Event::AgentUpdated(record)).await?;
        }
        if let Some(space) = asked.space {
            get(&mut tx, &space).await?;
            let before = agent.clone();
            let ids = agent.space_ids.as_mut().ok_or_else(Error::internal)?;
            if !ids.iter().any(|id| id.as_deref() == Some(&space)) {
                ids.push(Some(space));
                link(&mut tx, &agent, Some(&before)).await?;
                tx.save_agent(&agent).await?;
            }
        }
        let reservation = match selected {
            Some(choice) => Some(tx.use_model(&agent.id, choice).await?),
            None => None,
        };
        tx.commit().await?;
        if let Some(reservation) = reservation {
            self.node.evict(reservation);
        }
        self.node.notify();
        self.view(&agent).await
    }
}
