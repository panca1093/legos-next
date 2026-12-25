//! Reading and changing who an agent is. The files on disk count; the database remembers them.

use domain::agents::{Decision, Event, File, Identity, Name, Proposal, check_hash, default_soul};
use domain::{Error, Kind, Result};

pub mod ports;

use ports::{Adapters, AgentStore, Files, Identities};

use crate::ports::{Changes, Database, Events, Moment, Transaction};

pub struct Agents<A: Adapters> {
    pub db: A::Db,
    pub files: A::Files,
    pub changes: A::Changes,
}

/// A file with the folder it is in, so that the owner can open it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub file: File,
    pub folder: String,
}

/// Why a file was not changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    Error(Error),
    /// Somebody else changed it first. It holds the file as it is now.
    ChangedOnDisk(Box<Found>),
}

impl From<Error> for Refusal {
    fn from(error: Error) -> Self {
        Self::Error(error)
    }
}

type Change<T> = std::result::Result<T, Refusal>;

fn changed_on_disk(files: &impl Files, agent: &str, file: File) -> Refusal {
    match files.folder(agent) {
        Ok(folder) => Refusal::ChangedOnDisk(Box::new(Found { file, folder })),
        Err(error) => error.into(),
    }
}

/// Makes the files of a new agent and remembers them. The caller saves the identity.
pub async fn provision(files: &impl Files, identity: &mut Identity) -> Result<()> {
    let found = files.provision(identity).await?;
    identity.remember(&found);
    files.write_manifest(identity)
}

/// Writes one file and remembers it. The caller saves the identity when a file changed.
pub async fn write_file(
    files: &impl Files,
    identity: &mut Identity,
    name: Name,
    expected: &str,
    text: &str,
) -> Change<(File, Vec<&'static str>)> {
    let id = identity.agent_id.clone();
    let mut file = files.read(&id, name).await?;
    if file.hash != expected {
        return Err(changed_on_disk(files, &id, file));
    }
    if file.text != text {
        file = match files.replace(&id, name, expected, text).await? {
            Ok(file) => file,
            Err(latest) => return Err(changed_on_disk(files, &id, latest)),
        };
    }
    let before = identity.clone();
    identity.remember(std::slice::from_ref(&file));
    files.write_manifest(identity)?;
    Ok((file, identity.changed_since(&before)))
}

/// Takes in what was changed on disk, in the caller's transaction. Returns the changed files.
pub async fn sync(
    tx: &mut impl Identities,
    files: &impl Files,
    agent: &str,
) -> Result<Vec<&'static str>> {
    let before = tx.identity(agent).await?;
    let mut identity = before.clone();
    if !files.is_there(agent)? {
        provision(files, &mut identity).await?;
    }
    let found = files.read_all(&identity).await?;
    identity.remember(&found);
    files.write_manifest(&identity)?;
    let changed = identity.changed_since(&before);
    if !changed.is_empty() {
        tx.save_identity(&identity).await?;
    }
    Ok(changed)
}

/// Removes the folder of a deleted agent.
pub async fn finish_purge(tx: &mut impl Identities, files: &impl Files, agent: &str) -> Result<()> {
    files.remove(agent)?;
    tx.drop_purge(agent).await
}

/// At start-up: finishes deletions that were interrupted, and gives agents of older versions their
/// files. One failure does not stop the rest; it is tried again at the next start.
pub async fn migrate(tx: &mut impl Identities, files: &impl Files) -> Result<()> {
    for id in tx.purges().await? {
        if let Err(error) = finish_purge(tx, files, &id).await {
            eprintln!("Agent folder cleanup pending for {id}: {error}");
        }
    }
    for before in tx.without_files().await? {
        let id = &before.agent_id;
        let mut identity = before.clone();
        if let Err(error) = provision(files, &mut identity).await {
            eprintln!("Identity migration skipped for {id}: {error}");
            continue;
        }
        if before.soul.text.is_some() && before.soul.text != identity.soul.text {
            eprintln!("Existing SOUL.md superseded cached identity for {id}");
        }
        tx.save_identity(&identity).await?;
    }
    Ok(())
}

async fn announce(tx: &mut impl Events<Event>, proposal: &Proposal) -> Result<()> {
    for topic in ["needs", "node"] {
        let proposal = proposal.clone();
        tx.publish(&Event { topic, proposal }).await?;
    }
    Ok(())
}

impl<A: Adapters> Agents<A> {
    /// The role of an agent and the text that a new one of this role starts with.
    pub async fn soul_template(&self, id: &str) -> Result<(String, &'static str)> {
        let role = self.db.read().await?.identity(id).await?.role;
        let text = default_soul(&role);
        Ok((role, text))
    }

    pub async fn file(&self, id: &str, name: Name) -> Result<Found> {
        self.db.read().await?.require_any_agent(id).await?;
        let folder = self.files.folder(id)?;
        let file = self.files.read(id, name).await?;
        Ok(Found { file, folder })
    }

    async fn write(
        &self,
        tx: &mut impl AgentStore,
        id: &str,
        name: Name,
        expected: &str,
        text: &str,
    ) -> Change<File> {
        let mut identity = tx.identity(id).await?;
        let (file, changed) = write_file(&self.files, &mut identity, name, expected, text).await?;
        if !changed.is_empty() {
            tx.save_identity(&identity).await?;
            tx.files_changed(id, &changed).await?;
        }
        Ok(file)
    }

    pub async fn save_file(
        &self,
        id: &str,
        name: Name,
        expected: &str,
        text: &str,
    ) -> Change<Found> {
        let mut tx = self.db.begin().await?;
        let file = self.write(&mut tx, id, name, expected, text).await?;
        let folder = self.files.folder(id)?;
        tx.commit().await?;
        self.changes.notify();
        Ok(Found { file, folder })
    }

    /// An agent asks for other working rules, with the reason. The owner decides.
    pub async fn propose(
        &self,
        agent: &str,
        text: &str,
        base: &str,
        reason: &str,
    ) -> Change<Proposal> {
        check_hash(base)?;
        let mut tx = self.db.begin().await?;
        tx.identity(agent).await?;
        let file = self.files.read(agent, Name::Instructions).await?;
        if file.hash != base {
            return Err(changed_on_disk(&self.files, agent, file));
        }
        if file.text == text {
            let detail = "The proposal must change AGENTS.md";
            return Err(Error::new(Kind::Validation, detail).into());
        }
        let proposal = Proposal {
            id: tx.new_proposal_id(),
            agent_id: agent.into(),
            base_hash: base.into(),
            before: file.text,
            text: text.into(),
            reason: reason.into(),
            state: Decision::Pending,
            created_at: tx.now(),
        };
        tx.save_proposal(&proposal).await?;
        announce(&mut tx, &proposal).await?;
        tx.commit().await?;
        self.changes.notify();
        Ok(proposal)
    }

    pub async fn proposals(&self, agent: &str) -> Result<Vec<Proposal>> {
        let mut tx = self.db.read().await?;
        tx.require_any_agent(agent).await?;
        tx.proposals(agent).await
    }

    /// The same decision again gives the same answer.
    pub async fn decide(&self, agent: &str, id: &str, decision: Decision) -> Change<Proposal> {
        let mut tx = self.db.begin().await?;
        tx.identity(agent).await?;
        let mut proposal = tx.proposal(id).await?;
        if proposal.agent_id != agent {
            return Err(Error::not_found().into());
        }
        if proposal.state == decision {
            return Ok(proposal);
        }
        if proposal.state != Decision::Pending {
            let detail = "Instruction proposal was already resolved";
            return Err(Error::new(Kind::InvalidTransition, detail).into());
        }
        if decision == Decision::Approved {
            let Proposal {
                base_hash, text, ..
            } = &proposal;
            self.write(&mut tx, agent, Name::Instructions, base_hash, text)
                .await?;
        }
        proposal.state = decision;
        tx.save_proposal(&proposal).await?;
        announce(&mut tx, &proposal).await?;
        tx.commit().await?;
        self.changes.notify();
        Ok(proposal)
    }
}

/// What the chat is told after files of its agent changed.
pub fn applied(changed: &[&str]) -> Option<String> {
    (!changed.is_empty()).then(|| format!("Updated {} applied.", changed.join(" and ")))
}
