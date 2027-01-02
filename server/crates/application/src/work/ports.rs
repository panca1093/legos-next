//! What work needs from the outside.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::time::Duration;

use std::pin::Pin;

use crate::chat::run::IssueChat;
use crate::chat::send::Refusal;
use domain::Error;
use domain::Result;
use domain::chat::{Attachment, ChatKind, PreparedWorktree, Repo};
use domain::ops::Waiting;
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
    LookWait,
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
    Report,
    Question,
    Budget,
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

pub struct Recovery {
    pub resume: Vec<String>,
    pub stopped: Vec<Value>,
    pub lost_looks: Vec<Value>,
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
    fn queued_message(&mut self, chat: &str) -> impl Future<Output = Result<bool>> + Send;
    fn has_messages(&mut self, chat: &str) -> impl Future<Output = Result<bool>> + Send;
    /// The runs of an issue as clients see them, oldest first.
    fn issue_runs(&mut self, issue: &str) -> impl Future<Output = Result<Vec<Value>>> + Send;
    /// Puts an issue in the line of those that wait for money.
    fn queue(&mut self, waiting: &Waiting) -> impl Future<Output = Result<()>> + Send;
    /// Whether the last test of this engine said that it cannot use MCP.
    fn lacks_mcp(&mut self, engine: &str) -> impl Future<Output = Result<bool>> + Send;
    /// Ends what was running when the daemon stopped, but for the turns that go on. Names the
    /// running goals that may go on by themselves.
    fn repair_after_restart(&mut self) -> impl Future<Output = Result<Recovery>> + Send;
    /// Removes the issues and checks of a goal.
    fn clear_plan(&mut self, goal: &str) -> impl Future<Output = Result<()>> + Send;
    /// Puts a goal under another space.
    fn move_goal(&mut self, goal: &str, space: &str) -> impl Future<Output = Result<()>> + Send;
    /// Keeps files that the user gave with a goal, as those of a message with the goal's id.
    /// `first` is how many it has already.
    fn keep_files(
        &mut self,
        goal: &str,
        first: usize,
        files: Vec<Attachment>,
    ) -> impl Future<Output = Result<()>> + Send;
    /// The bytes of a single file of a message, or of a goal under its id.
    fn file(
        &mut self,
        owner: &str,
        index: i64,
    ) -> impl Future<Output = Result<Option<Vec<u8>>>> + Send;
    fn stored_message(&mut self, id: &str) -> impl Future<Output = Result<Value>> + Send;
    /// Forgets one of the files that a goal carries.
    fn drop_file(&mut self, goal: &str, index: i64) -> impl Future<Output = Result<()>> + Send;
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
    type Held<'a>: Send
    where
        Self: 'a;
    /// Holds back changes to worktrees and the terminals in them.
    fn hold_trees(&self) -> impl Future<Output = Self::Held<'_>> + Send;
    /// The worktree of a new session on its own branch.
    fn prepare_worktree(
        &self,
        source: &Repo,
        session: &str,
    ) -> impl Future<Output = Result<PreparedWorktree>> + Send;
    /// Removes it again when the session was not kept.
    fn discard_worktree(
        &self,
        source: Option<&Repo>,
        prepared: Option<&PreparedWorktree>,
    ) -> impl Future<Output = ()> + Send;
    /// Stands for a request, so that a key is not taken for another one.
    fn fingerprint(&self, request: &str) -> String;
    /// How long a failed turn waits before it is tried again.
    fn retry_delay(&self) -> Duration;
    /// A new worktree of the repository on a new branch: its path, the base branch and its commit.
    fn add_tree(
        &self,
        repo: &Path,
        base: &str,
        branch: &str,
        id: &str,
    ) -> impl Future<Output = Result<(String, String, String)>> + Send;
    /// An empty folder for an issue without a repository.
    fn scratch(&self, issue: &str) -> impl Future<Output = Result<PathBuf>> + Send;
    fn commit(&self, tree: &Path, message: &str) -> impl Future<Output = Result<String>> + Send;
    /// The status code of a URL, as text.
    fn fetch(&self, method: &str, url: &str) -> impl Future<Output = String> + Send;
    fn shell(
        &self,
        command: &str,
        tree: &Path,
        seconds: u64,
    ) -> impl Future<Output = (bool, String)> + Send;
    fn engines(&self) -> Vec<Harness>;
    /// Makes sure that somebody drives this goal.
    fn drive(&self, goal: &str);
    fn stop_turn(&self, issue: &str);
    fn busy_chat(&self, chat: &str) -> bool;
    fn is_stopping(&self) -> bool;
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

/// Runs an admitted turn with its prompt and the message that started it. An issue's turn answers
/// with why it failed, if it did. A chat's turn runs on by itself.
pub type Turn =
    Box<dyn FnOnce(String, String) -> Pin<Box<dyn Future<Output = Option<String>> + Send>> + Send>;

pub type Admission = std::result::Result<Turn, Refusal<Error>>;

/// What accepting a draft asks of spaces and agents, inside one transaction.
pub trait Desk<T>: Send + Sync {
    /// Takes the place of the turn of an issue, inside this transaction.
    fn admit_issue(
        &self,
        tx: &mut T,
        chat: &IssueChat,
        agent: &Value,
    ) -> impl Future<Output = Admission> + Send;
    /// The same for a session or an agent's chat, from its stored record.
    fn admit_chat(
        &self,
        tx: &mut T,
        kind: ChatKind,
        chat: &Value,
        agent: &Value,
    ) -> impl Future<Output = Admission> + Send;
    /// The agent that stands for an engine, made when there is none.
    fn engine_agent(&self, tx: &mut T, engine: &str) -> impl Future<Output = Result<Value>> + Send;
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
