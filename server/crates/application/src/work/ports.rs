//! What work needs from the outside.

use std::future::Future;
use std::path::Path;
use std::time::Duration;

use domain::Result;
use serde_json::Value;

use crate::chat::ports::ChatStore;
use crate::memory::ports::{Neighbours, Notes};
use crate::ports::{Changes, Database, Events, Moment, Transaction};
use domain::chat::ChatInfo;
use domain::memory::Source;

/// Where a record is kept. The last three belong to areas to the left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Table {
    Goal,
    Issue,
    Check,
    Comment,
    Routine,
    Space,
    Agent,
    Session,
    Source,
    Worktree,
    Memory,
    Home,
    Draft,
    AgentChat,
    Handoff,
    Question,
    Permission,
    ArchivedAgent,
}

/// An event as it is stored and as clients receive it.
pub struct Event {
    pub topic: String,
    pub name: &'static str,
    pub data: Value,
}

/// Which packets to list, newest first. Each field that is set narrows the list.
#[derive(Default)]
pub struct PacketFilter {
    pub space_id: Option<String>,
    pub goal_id: Option<String>,
    pub agent_id: Option<String>,
    pub kind: Option<String>,
    pub status: Option<String>,
    pub cursor: Option<i64>,
    pub limit: i64,
}

/// The records of this area inside one transaction.
pub trait Records: Send {
    /// Of one parent or of all, by id.
    fn list(
        &mut self,
        table: Table,
        parent: Option<&str>,
    ) -> impl Future<Output = Result<Vec<Value>>> + Send;
    /// A record and its version.
    fn get(&mut self, table: Table, id: &str) -> impl Future<Output = Result<(Value, i64)>> + Send;
    fn add(
        &mut self,
        table: Table,
        parent: &str,
        record: &Value,
    ) -> impl Future<Output = Result<()>> + Send;
    /// Writes a record whole over the stored one, so a field can be removed.
    fn save(&mut self, record: &Value) -> impl Future<Output = Result<()>> + Send;
    /// Whether there was one.
    fn remove(&mut self, table: Table, id: &str) -> impl Future<Output = Result<bool>> + Send;
    fn new_id(&self, prefix: &str) -> String;
    /// The request and answer that this key of a device was used for, if it still counts.
    fn replay(
        &mut self,
        device: &str,
        key: &str,
    ) -> impl Future<Output = Result<Option<(String, String)>>> + Send;
    fn remember(
        &mut self,
        device: &str,
        key: &str,
        path: &str,
        answer: &str,
    ) -> impl Future<Output = Result<()>> + Send;
    fn has_messages(&mut self, chat: &str) -> impl Future<Output = Result<bool>> + Send;
    /// Removes the issues and checks of a goal.
    fn clear_plan(&mut self, goal: &str) -> impl Future<Output = Result<()>> + Send;
    /// Cancels the checks of a goal that wait or run.
    fn cancel_checks(&mut self, goal: &str) -> impl Future<Output = Result<()>> + Send;

    /// Claims a time for a routine. False when it already ran then or later.
    fn fire(&mut self, routine: &str, at: &str) -> impl Future<Output = Result<bool>> + Send;
    /// Writes what happened to a routine into the activity log.
    fn log_routine(
        &mut self,
        space: &str,
        actor: &str,
        action: &str,
        routine: &str,
        data: &Value,
    ) -> impl Future<Output = Result<()>> + Send;

    /// Packets with their place in the list, one more than the limit when there are more.
    fn packets(
        &mut self,
        filter: &PacketFilter,
    ) -> impl Future<Output = Result<Vec<(i64, Value)>>> + Send;
    fn packet(&mut self, id: &str) -> impl Future<Output = Result<Value>> + Send;
    fn add_packet(&mut self, packet: &Value) -> impl Future<Output = Result<()>> + Send;
    fn save_packet(&mut self, packet: &Value) -> impl Future<Output = Result<()>> + Send;
    /// Of one goal, the packets that wait for the user.
    fn waiting_for_user(&mut self, goal: &str) -> impl Future<Output = Result<Vec<String>>> + Send;
    /// Of running goals, the packets that wait for the user, oldest first.
    fn asked_of_user(&mut self) -> impl Future<Output = Result<Vec<Value>>> + Send;
    /// Of one goal, the packets to an agent, oldest first.
    fn packets_to(
        &mut self,
        goal: &str,
        agent: &str,
    ) -> impl Future<Output = Result<Vec<Value>>> + Send;
    /// Of one goal, the packets that ask someone higher to approve, oldest first.
    fn escalations(&mut self, goal: &str) -> impl Future<Output = Result<Vec<Value>>> + Send;
}

/// What runs: the drivers of goals, the turns of engines, and memory.
pub trait Node: Changes {
    fn engines(&self) -> Vec<Harness>;
    /// Makes sure that somebody drives this goal.
    fn drive(&self, goal: &str);
    fn stop_turn(&self, issue: &str);
    /// Where a note that the running turn of this agent saves comes from.
    fn source(&self, chat: &ChatInfo, agent: &str) -> Option<Source>;
    /// Makes a new note findable.
    fn index(&self, note: &str) -> impl Future<Output = ()> + Send;
    /// Keeps or drops what was learned for a goal that ended.
    fn settle(&self, goal: &str, done: bool) -> impl Future<Output = ()> + Send;
    fn pause(&self, time: Duration) -> impl Future<Output = ()> + Send;
    /// Removes the worktree of a delivered goal, when the settings say so.
    fn clean_up(&self, worktree: &str) -> impl Future<Output = ()> + Send;

    /// Whether the repository still pushes where the source was attached to.
    fn origin_is(&self, repo: &Path, remote: &str) -> impl Future<Output = bool> + Send;
    fn push(
        &self,
        repo: &Path,
        remote: &str,
        sha: &str,
        branch: &str,
    ) -> impl Future<Output = std::result::Result<(), String>> + Send;
    /// The pull request of a branch, the open one or a new one: its number and address.
    fn pull_request(
        &self,
        repo: &Path,
        remote: &str,
        branch: &str,
        base: &str,
        title: &str,
        body: &str,
    ) -> impl Future<Output = std::result::Result<(i64, String), String>> + Send;
}

/// An engine as the rules of handoffs know it.
#[derive(Clone)]
pub struct Harness {
    pub id: String,
    pub key: String,
    pub name: String,
    pub installed: bool,
    pub read_only: bool,
}

/// What accepting a draft asks of spaces and agents, inside one transaction.
pub trait Desk<T>: Send + Sync {
    fn create_space(&self, tx: &mut T, input: &Value)
    -> impl Future<Output = Result<Value>> + Send;
    fn create_agent(&self, tx: &mut T, spec: &Value) -> impl Future<Output = Result<Value>> + Send;
    fn join_space(
        &self,
        tx: &mut T,
        agent: &Value,
        space: &str,
    ) -> impl Future<Output = Result<()>> + Send;
    fn add_source(
        &self,
        tx: &mut T,
        space: &str,
        source: &Value,
    ) -> impl Future<Output = Result<()>> + Send;
    /// The git repository at this folder of the computer.
    fn local_repo(&self, path: &str) -> impl Future<Output = Result<Value>> + Send;
}

pub trait Store: Records + ChatStore + Events<Event> + Memories + Moment + Transaction {}
impl<T: Records + ChatStore + Events<Event> + Memories + Moment + Transaction> Store for T {}

/// The stores that a note is added through.
pub trait Memories: Notes + Neighbours + Events<domain::memory::Event> {}
impl<T: Notes + Neighbours + Events<domain::memory::Event>> Memories for T {}

pub trait Adapters: Send + Sync + 'static {
    type Db: Database<Tx: Store>;
    type Node: Node + Desk<<Self::Db as Database>::Tx>;
}
