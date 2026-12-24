//! What the identity of agents needs from the outside and from areas to the right.

use std::future::Future;

use domain::Result;
use domain::agents::{Event, File, Identity, Name, Proposal};

use crate::ports::{Changes, Database, Events, Moment, Transaction};

/// The identity files, one folder for each agent.
pub trait Files: Send + Sync {
    /// The full path of an agent's folder. Fails when it is not a plain folder of ours.
    fn folder(&self, id: &str) -> Result<String>;
    fn is_there(&self, id: &str) -> Result<bool>;
    /// Makes the folder and the files that are missing, and reads them.
    fn provision(&self, identity: &Identity) -> impl Future<Output = Result<Vec<File>>> + Send;
    fn read(&self, id: &str, name: Name) -> impl Future<Output = Result<File>> + Send;
    /// Reads all files, and puts back one that stays missing.
    fn read_all(&self, identity: &Identity) -> impl Future<Output = Result<Vec<File>>> + Send;
    /// Writes a new text, unless the file is no longer the expected one: then that file is the error.
    fn replace(
        &self,
        id: &str,
        name: Name,
        expected: &str,
        text: &str,
    ) -> impl Future<Output = Result<std::result::Result<File, File>>> + Send;
    fn write_manifest(&self, identity: &Identity) -> Result<()>;
    fn remove(&self, id: &str) -> Result<()>;
}

/// Identities and proposals inside one transaction.
pub trait Identities: Send {
    /// The identity of an agent that is not archived.
    fn identity(&mut self, agent: &str) -> impl Future<Output = Result<Identity>> + Send;
    fn save_identity(&mut self, identity: &Identity) -> impl Future<Output = Result<()>> + Send;
    /// Fails when there is no such agent, not even an archived one.
    fn require_any_agent(&mut self, id: &str) -> impl Future<Output = Result<()>> + Send;
    /// Agents of older versions, whose files were never read.
    fn without_files(&mut self) -> impl Future<Output = Result<Vec<Identity>>> + Send;

    fn save_proposal(&mut self, proposal: &Proposal) -> impl Future<Output = Result<()>> + Send;
    fn proposal(&mut self, id: &str) -> impl Future<Output = Result<Proposal>> + Send;
    fn proposals(&mut self, agent: &str) -> impl Future<Output = Result<Vec<Proposal>>> + Send;
    fn new_proposal_id(&self) -> String;

    /// Remembers that the folder of a deleted agent must go, also after an interruption.
    fn add_purge(&mut self, agent: &str) -> impl Future<Output = Result<()>> + Send;
    fn purges(&mut self) -> impl Future<Output = Result<Vec<String>>> + Send;
    fn drop_purge(&mut self, agent: &str) -> impl Future<Output = Result<()>> + Send;
}

/// Questions to the areas right of agents, answered inside the same transaction.
pub trait Neighbours: Send {
    /// Tells clients, and leaves a note in the agent's own chat.
    fn files_changed(
        &mut self,
        agent: &str,
        files: &[&'static str],
    ) -> impl Future<Output = Result<()>> + Send;
}

pub trait AgentStore: Moment + Identities + Neighbours + Events<Event> {}
impl<T: Moment + Identities + Neighbours + Events<Event>> AgentStore for T {}

/// The adapters that agents run on, named once so that handlers carry one type.
pub trait Adapters: Send + Sync + 'static {
    type Db: Database<Tx: AgentStore + Transaction>;
    type Files: Files;
    type Changes: Changes;
}
