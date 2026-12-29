//! What agents, spaces, sources, worktrees and terminals need from the outside and from areas to the right.

use std::collections::HashSet;
use std::future::Future;

use domain::Result;
use domain::engines::Engine;
use domain::spaces::{
    Agent, Diff, DirListing, Entry, OpenTerminal, Repo, Source, Space, Terminal, What, Worktree,
};

use crate::agents::ports::{Files, Identities};
use crate::engines::ports::Probes;
use crate::memory::ports::Notes;
use crate::ops::ports::OpsStore;
use crate::ports::{Changes, Database, Events, Transaction};
use crate::security::ports::Devices;

/// The two kinds an agent is stored as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    Active,
    Archived,
}

/// The records of this area inside one transaction. `Raw` is a record as stored, which answers
/// and events repeat, so that a field a newer version wrote is not lost.
pub trait Records: Send {
    type Raw: Clone + PartialEq + Send + Sync;

    fn agent_record(
        &mut self,
        kept: Kept,
        id: &str,
    ) -> impl Future<Output = Result<(Agent<Self::Raw>, i64)>> + Send;
    fn agent_records(
        &mut self,
        kept: Kept,
    ) -> impl Future<Output = Result<Vec<Agent<Self::Raw>>>> + Send;
    /// The agent that backs the direct chats of an engine.
    fn implicit_agent(
        &mut self,
        engine: &str,
    ) -> impl Future<Output = Result<Option<Agent<Self::Raw>>>> + Send;
    /// A new agent with what the request names, and the defaults for the rest.
    fn new_agent(&self, input: &Self::Raw) -> Agent<Self::Raw>;
    fn new_engine_agent(&self, engine: &Engine) -> Agent<Self::Raw>;
    /// The agent with the fields that the request names.
    fn changed_agent(&self, before: &Agent<Self::Raw>, input: &Self::Raw) -> Agent<Self::Raw>;
    fn insert_agent(&mut self, agent: &Agent<Self::Raw>)
    -> impl Future<Output = Result<()>> + Send;
    fn save_agent(&mut self, agent: &Agent<Self::Raw>) -> impl Future<Output = Result<()>> + Send;
    fn move_agent(
        &mut self,
        agent: &Agent<Self::Raw>,
        to: Kept,
    ) -> impl Future<Output = Result<()>> + Send;
    /// Removes an agent for good, with the proposals about it.
    fn delete_agent(&mut self, id: &str) -> impl Future<Output = Result<()>> + Send;
    /// The notes of an agent that nobody else has accepted.
    fn unread_notes(&mut self, agent: &str) -> impl Future<Output = Result<Vec<String>>> + Send;
    /// The record of an agent as it is stored now.
    fn record(agent: &Agent<Self::Raw>) -> Self::Raw;

    /// Also an archived one.
    fn space(&mut self, id: &str) -> impl Future<Output = Result<(Space<Self::Raw>, i64)>> + Send;
    fn spaces(&mut self) -> impl Future<Output = Result<Vec<Space<Self::Raw>>>> + Send;
    fn new_space(&self, input: &Self::Raw) -> Space<Self::Raw>;
    fn changed_space(&self, before: &Space<Self::Raw>, input: &Self::Raw) -> Space<Self::Raw>;
    fn insert_space(&mut self, space: &Space<Self::Raw>)
    -> impl Future<Output = Result<()>> + Send;
    fn save_space(&mut self, space: &Space<Self::Raw>) -> impl Future<Output = Result<()>> + Send;
    fn space_record(space: &Space<Self::Raw>) -> Self::Raw;

    fn source(&mut self, id: &str) -> impl Future<Output = Result<Source<Self::Raw>>> + Send;
    fn sources(
        &mut self,
        space: &str,
    ) -> impl Future<Output = Result<Vec<Source<Self::Raw>>>> + Send;
    fn new_source(&self, space: &str, name: &str, what: &What) -> Self::Raw;
    fn insert_source(
        &mut self,
        space: &str,
        source: &Self::Raw,
    ) -> impl Future<Output = Result<()>> + Send;
    fn delete_source(&mut self, id: &str) -> impl Future<Output = Result<()>> + Send;

    fn worktree(&mut self, id: &str) -> impl Future<Output = Result<Worktree>> + Send;
    fn worktrees(&mut self, source: &str) -> impl Future<Output = Result<Vec<Worktree>>> + Send;
    /// Each with its record as stored.
    fn worktree_records(
        &mut self,
        source: &str,
    ) -> impl Future<Output = Result<Vec<(Worktree, Self::Raw)>>> + Send;
    fn delete_worktree(&mut self, id: &str) -> impl Future<Output = Result<()>> + Send;

    fn identity_of(agent: &Agent<Self::Raw>) -> domain::agents::Identity;
    /// Writes what is remembered of the identity files into the agent.
    fn remember(agent: &mut Agent<Self::Raw>, identity: &domain::agents::Identity);

    fn new_id(&self, prefix: &str) -> String;
    /// A refused terminal, for the activity log.
    fn record_denied(&mut self, detail: &str) -> impl Future<Output = Result<()>> + Send;
}

/// What a goal says about the worktree it delivers from.
pub struct Candidate {
    pub worktree_id: Option<String>,
    pub sha: Option<String>,
    pub opened: bool,
}

/// Questions to chat and work, answered inside the same transaction.
pub trait Neighbours: Send {
    /// A model that a running node has checked, ready to be saved.
    type Choice: Send;
    /// The turn that keeps the engine from starting while its model changes.
    type Reservation: Send;
    type Record;

    /// Fails when the record holds a budget that is not an amount.
    fn check_budget(&self, record: &Self::Record) -> Result<()>;
    fn is_home_agent(&mut self, agent: &str) -> impl Future<Output = Result<bool>> + Send;
    /// Whether a session is led by this agent, which no routine keeps.
    fn leads_session(&mut self, agent: &str) -> impl Future<Output = Result<bool>> + Send;
    fn owns_routines(&mut self, agent: &str) -> impl Future<Output = Result<bool>> + Send;
    /// The sessions of a worktree, each with whether it is in the history.
    fn sessions_in(
        &mut self,
        worktree: &str,
    ) -> impl Future<Output = Result<Vec<(String, bool)>>> + Send;
    /// The folder of a session and the commit it started on, which an older session does not know.
    fn session_start(
        &mut self,
        session: &str,
    ) -> impl Future<Output = Result<(String, Option<String>)>> + Send;
    /// Whether a goal that runs delivers from this worktree.
    fn goal_runs_on(&mut self, worktree: &str) -> impl Future<Output = Result<bool>> + Send;
    fn candidate(&mut self, goal: &str) -> impl Future<Output = Result<Candidate>> + Send;
    /// Gives the agent's own chat its first access level.
    fn start_with(&mut self, agent: &str, level: &str) -> impl Future<Output = Result<()>> + Send;
    fn use_model(
        &mut self,
        agent: &str,
        choice: Self::Choice,
    ) -> impl Future<Output = Result<Self::Reservation>> + Send;
}

/// Everything that happens in this area.
#[derive(Debug, Clone)]
pub enum Event<R> {
    AgentCreated(R),
    AgentUpdated(R),
    AgentDeleted(String),
    SpaceCreated(R),
    SpaceUpdated(R),
    SpaceArchived(String),
    SourceAttached {
        space: String,
        source: R,
    },
    SourceDetached {
        space: String,
        id: String,
    },
    WorktreeRemoved {
        space: String,
        id: String,
    },
    TerminalCreated(Terminal),
    TerminalExited {
        space: String,
        id: String,
        code: Option<i32>,
    },
    TerminalClosed {
        space: String,
        id: String,
    },
}

pub trait SpaceStore:
    Records
    + Neighbours<Record = <Self as Records>::Raw>
    + Identities
    + crate::agents::ports::Neighbours
    + crate::security::ports::Store
    + Probes
    + Notes
    + OpsStore
    + Events<Event<<Self as Records>::Raw>>
    + Events<domain::memory::Event>
{
}
impl<T> SpaceStore for T where
    T: Records
        + Neighbours<Record = <T as Records>::Raw>
        + Identities
        + crate::agents::ports::Neighbours
        + crate::security::ports::Store
        + Probes
        + Notes
        + OpsStore
        + Events<Event<<T as Records>::Raw>>
        + Events<domain::memory::Event>
{
}

/// Git and the folders of this machine.
pub trait Repos: Send + Sync {
    /// Removes a folder again when it is dropped before `keep`.
    type Made: Send;

    /// Where a terminal of a source or worktree starts; `studio` names a worktree that Studio made.
    fn terminal_dir(&self, path: &str, studio: Option<&str>) -> Result<String>;
    /// Fails unless this is an address a repository may be cloned from.
    fn check_address(&self, url: &str) -> Result<()>;
    /// Without the password or token.
    fn redact(&self, url: &str) -> String;
    fn is_web(&self, url: &str) -> bool;
    /// The absolute path of a folder or a file that is there.
    fn existing(&self, path: &str, folder: bool) -> Result<String>;
    /// The top of the repository that holds this path.
    fn local(&self, path: &str) -> impl Future<Output = Result<Repo>> + Send;
    /// Where a new repository goes: the path that was asked for, or one of Studio's own.
    fn destination(&self, path: &str, name: &str) -> impl Future<Output = Result<String>> + Send;
    fn clone_to(&self, url: &str, to: &str) -> impl Future<Output = Result<Self::Made>> + Send;
    fn create(
        &self,
        to: &str,
        name: &str,
        branch: &str,
    ) -> impl Future<Output = Result<Self::Made>> + Send;
    /// The path and branch of a repository that was just made.
    fn made_at(
        &self,
        to: &str,
        missing: &str,
    ) -> impl Future<Output = Result<(String, String)>> + Send;
    fn keep(&self, made: Self::Made);

    fn is_dir(&self, path: &str) -> bool;
    fn current_branch(&self, repo: &str) -> impl Future<Output = Result<String>> + Send;
    fn branches(&self, repo: &str) -> impl Future<Output = Result<Vec<String>>> + Send;
    /// The branches that some worktree has checked out.
    fn checked_out(&self, repo: &str) -> impl Future<Output = Result<HashSet<String>>> + Send;
    /// Removes the folder of a worktree, or what git remembers of one that is gone.
    fn remove_worktree(
        &self,
        repo: &str,
        path: &str,
        force: bool,
    ) -> impl Future<Output = Result<()>> + Send;
    /// Whether the HEAD of a worktree holds commits that no branch or tag has. Fails when git cannot tell.
    fn holds_loose_commits(
        &self,
        repo: &str,
        path: &str,
    ) -> impl Future<Output = Result<bool>> + Send;
    /// Deletes a branch only while it is still at this commit.
    fn drop_branch(&self, repo: &str, branch: &str, at: &str) -> impl Future<Output = ()> + Send;

    /// Fails unless `dir` is the top of a checkout that is still there.
    fn check_top(&self, dir: &str) -> impl Future<Output = Result<()>> + Send;
    fn list(
        &self,
        dir: &str,
        path: &str,
        filter: &str,
    ) -> impl Future<Output = Result<Vec<Entry>>> + Send;
    /// The last commit that a folder has in common with `since`. `None` when there is none.
    fn common_commit(&self, dir: &str, since: &str) -> impl Future<Output = Option<String>> + Send;
    /// The text of a file and its extension.
    fn read(&self, dir: &str, path: &str) -> impl Future<Output = Result<(String, String)>> + Send;
    fn diff(
        &self,
        dir: &str,
        base: &str,
        candidate: Option<&str>,
        branch: Option<&str>,
    ) -> impl Future<Output = Result<Diff>> + Send;
    fn folders(&self, path: Option<String>) -> impl Future<Output = Result<DirListing>> + Send;
}

/// How a terminal ended.
pub struct Ended {
    pub terminal: Terminal,
    /// The exit code when it ended by itself.
    pub code: Option<Option<i32>>,
    /// The shell goes on without this server.
    pub goes_on: bool,
}

/// What a host held while no server was there.
pub struct Resumed<S> {
    /// Each with the device that opened it.
    pub running: Vec<(String, S)>,
    pub ended: Vec<Ended>,
}

impl<S> Default for Resumed<S> {
    fn default() -> Self {
        Self {
            running: vec![],
            ended: vec![],
        }
    }
}

/// The running shells.
pub trait Shells: Send + Sync {
    type Shell: Send + 'static;
    type View: View;

    /// Fails when there is no such terminal, or it has ended.
    fn check(&self, id: &str) -> Result<()>;
    fn holds_worktree(&self, id: &str) -> bool;
    /// Running ones, and those that still end.
    fn occupied(&self) -> usize;
    /// The shell that a new terminal runs.
    fn program(&self) -> String;
    fn spawn(
        &self,
        terminal: Terminal,
        owner: &str,
    ) -> impl Future<Output = Result<Self::Shell>> + Send;
    /// Takes over the shells of the server before this one.
    fn resume(&self) -> impl Future<Output = Resumed<Self::Shell>> + Send;
    fn id<'a>(&self, shell: &'a Self::Shell) -> &'a str;
    fn keep(&self, shell: &Self::Shell);
    fn discard(&self, shell: &Self::Shell);
    fn follow(&self, shell: Self::Shell) -> impl Future<Output = Ended> + Send + 'static;
    fn list(&self) -> impl Future<Output = Vec<OpenTerminal>> + Send;
    /// The command that runs in a terminal, if any.
    fn command(&self, id: &str) -> impl Future<Output = Option<String>> + Send;
    fn detail(&self, id: &str, title: Option<&str>) -> Result<Terminal>;
    /// The terminal that was closed, and whether it was still running.
    fn close(&self, id: &str, code: u16) -> Result<(Terminal, bool)>;
    fn resize(&self, id: &str, cols: u16, rows: u16) -> Result<()>;
    fn view(&self, id: &str, device: String) -> Result<Self::View>;
}

/// What a socket is told next.
pub enum Next {
    Output(Vec<u8>),
    Exit(Option<i32>),
    /// Closed with this code.
    Stopped(u16),
}

/// One socket's look at a terminal.
pub trait View: Send + Sync + 'static {
    fn size(&self) -> (u16, u16);
    /// How many bytes of earlier output come first.
    fn replay(&self) -> usize;
    fn next(&mut self) -> impl Future<Output = Next> + Send;
    /// Ends when the terminal is closed or the device may not look any more.
    fn stopped(&self) -> impl Future<Output = ()> + Send + 'static;
    fn why_stopped(&self) -> Option<u16>;
    /// False when the terminal did not take the input in time.
    fn write(&mut self, data: &[u8]) -> impl Future<Output = bool> + Send;
    fn resize(&self, cols: u16, rows: u16);
}

/// The running node.
pub trait Node: Changes {
    type Choice: Send;
    type Reservation: Send;
    /// While this lives, no worktree is removed and no terminal or session opens in one.
    type Paths<'a>: Send
    where
        Self: 'a;
    /// While this lives, the terminal switch does not change.
    type Switch<'a>: Send
    where
        Self: 'a;

    fn engines(&self) -> &[Engine];
    fn is_installed(&self, engine: &Engine) -> bool;
    fn identity_folder(&self, agent: &str) -> Result<String>;
    /// `working`, `waiting` or `idle`.
    fn status(&self, agent: &str) -> &'static str;
    fn is_busy(&self, chat: &str) -> bool;
    fn restart_engines(&self);
    /// Lets work that waited for a budget try again.
    fn resume_waiting(&self);
    /// Starts the engine, without a turn, to check that it offers this model.
    fn check_model(
        &self,
        engine: &Engine,
        model: &str,
    ) -> impl Future<Output = Result<Self::Choice>> + Send;
    fn evict(&self, reservation: Self::Reservation);
    fn hold_paths(&self) -> impl Future<Output = Self::Paths<'_>> + Send;
    fn hold_switch(&self) -> impl Future<Output = Self::Switch<'_>> + Send;
    fn terminals_enabled(switch: &Self::Switch<'_>) -> bool;
    fn is_stopping(&self) -> bool;
}

/// The adapters that spaces run on, named once so that handlers carry one type.
pub trait Adapters: Send + Sync + 'static {
    type Db: Database<Tx: SpaceStore + Transaction>;
    type Node: Node<
            Choice = <<Self::Db as Database>::Tx as Neighbours>::Choice,
            Reservation = <<Self::Db as Database>::Tx as Neighbours>::Reservation,
        >;
    type Files: Files;
    type Repos: Repos;
    type Shells: Shells;
    type Devices: Devices;
}
