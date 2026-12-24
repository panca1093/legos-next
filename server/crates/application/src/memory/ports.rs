//! What the memory use cases need from the outside and from areas to the right.

use std::future::Future;

use domain::Result;
use domain::memory::{Draft, Event, Note};

use crate::ports::{Database, Events, Transaction};

/// Notes and their search vectors, inside one transaction.
pub trait Notes: Send {
    /// The number of the newest event, so a client knows where to continue.
    fn head(&mut self) -> impl Future<Output = Result<i64>> + Send;
    fn now(&self) -> String;
    /// A note and its version.
    fn get(&mut self, id: &str) -> impl Future<Output = Result<(Note, i64)>> + Send;
    fn add(&mut self, draft: Draft) -> impl Future<Output = Result<Note>> + Send;
    /// Writes the note over what is stored, keeps fields it does not know and raises the version.
    fn save(&mut self, note: &Note) -> impl Future<Output = Result<()>> + Send;
    /// The scope key of a note, without reading the rest of it.
    fn scope_of(&mut self, id: &str) -> impl Future<Output = Result<String>> + Send;
    fn delete(&mut self, id: &str) -> impl Future<Output = Result<()>> + Send;
    fn find(&mut self, filter: &Filter) -> impl Future<Output = Result<Vec<Note>>> + Send;
    fn pending_of_goal(&mut self, goal: &str) -> impl Future<Output = Result<Vec<Note>>> + Send;
    fn saved_like(
        &mut self,
        scope_key: &str,
        title: &str,
        body: &str,
    ) -> impl Future<Output = Result<Option<Note>>> + Send;
    /// Saved and pending notes that this turn wrote, oldest first.
    fn written_in(&mut self, turn: &str) -> impl Future<Output = Result<Vec<Note>>> + Send;
    /// Saved notes that have no vector yet.
    fn unembedded(&mut self) -> impl Future<Output = Result<Vec<String>>> + Send;
    fn set_vector(&mut self, id: &str, vector: &[f32]) -> impl Future<Output = Result<()>> + Send;
    fn drop_vector(&mut self, id: &str) -> impl Future<Output = Result<()>> + Send;
    fn move_vector(&mut self, id: &str) -> impl Future<Output = Result<()>> + Send;
    /// Pinned notes of the scopes, then the nearest `k`; each counts one more use.
    fn retrieve(
        &mut self,
        scopes: &[String],
        query: Option<&[f32]>,
        k: usize,
    ) -> impl Future<Output = Result<Vec<Note>>> + Send;
}

/// Questions to the areas right of memory, answered inside the same transaction.
pub trait Neighbours: Send {
    fn agent_memory_on(&mut self, agent: &str) -> impl Future<Output = bool> + Send;
    fn require_agent(&mut self, id: &str) -> impl Future<Output = Result<()>> + Send;
    fn require_archived_agent(&mut self, id: &str) -> impl Future<Output = Result<()>> + Send;
    /// Also an archived one.
    fn require_any_space(&mut self, id: &str) -> impl Future<Output = Result<()>> + Send;
    /// A space that is not archived.
    fn require_space(&mut self, id: &str) -> impl Future<Output = Result<()>> + Send;
    fn goal_status(&mut self, id: &str) -> impl Future<Output = Result<String>> + Send;
}

/// What shows that a lesson for a space is true.
pub trait Proof: Send + Sync {
    /// The texts of a message that the owner wrote.
    fn owner_message(
        &self,
        chat: &str,
        message: &str,
    ) -> impl Future<Output = Result<Vec<String>>> + Send;
    /// The name and content of a file committed on the base branch of a space's repository.
    fn committed_file(
        &self,
        space: &str,
        source: &str,
        path: &str,
        max_bytes: usize,
    ) -> impl Future<Output = Result<Option<(String, String)>>> + Send;
}

pub trait SearchModel: Send + Sync {
    fn passage(&self, text: &str) -> impl Future<Output = Result<Vec<f32>>> + Send;
    fn query(&self, text: &str) -> impl Future<Output = Result<Vec<f32>>> + Send;
    fn loaded(&self) -> bool;
}

/// Tells live clients that there are new events.
pub trait Changes: Send + Sync {
    fn notify(&self);
}

#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub scope_key: Option<String>,
    /// Matched in title and body, without regard to case.
    pub text: Option<String>,
    pub awaiting_review: bool,
    pub saved_by: Option<String>,
}

pub trait MemoryTx: Transaction + Notes + Neighbours + Events<Event> {}
impl<T: Transaction + Notes + Neighbours + Events<Event>> MemoryTx for T {}

/// The adapters that memory runs on, named once so that handlers carry one type.
pub trait Adapters: Send + Sync + 'static {
    type Db: Database<Tx: MemoryTx>;
    type Model: SearchModel;
    type Proof: Proof;
    type Changes: Changes;
}
