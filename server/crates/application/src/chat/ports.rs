//! What chat needs from the outside and from areas to the right.

use std::future::Future;

use domain::Result;
use domain::chat::{
    ChatInfo, ChatKind, Event, ExternalFilter, ExternalSession, NewSession, Permission,
    PreparedWorktree, Repo, Rule, RunFilter, Search, SessionChanges, SessionRecord, StoredRule,
    Summary, WorktreeAsk,
};
use domain::ops::Level;
use serde_json::Value;

use super::run::Run;
use super::send::{AgentFacts, Desk};
use crate::ops::ports::OpsStore;
use crate::ports::{Changes, Database, Events, Transaction};

/// Sessions that engines ran by themselves on this machine.
pub trait Transcripts: Send + Sync {
    /// All that match, newest first. Starts a new look at the disk when the last one is old.
    fn list(
        &self,
        filter: &ExternalFilter,
    ) -> impl Future<Output = Result<Vec<ExternalSession>>> + Send;
    /// Whether a look at the disk is running.
    fn indexing(&self) -> bool;
}

/// Records of chats inside one transaction.
pub trait Records: Send {
    /// Newest first, each as clients get it (JSON).
    fn runs(&mut self, filter: &RunFilter) -> impl Future<Output = Result<Vec<String>>> + Send;
    fn run(&mut self, id: &str) -> impl Future<Output = Result<String>> + Send;

    /// Of a space, by id, from after the cursor.
    fn sessions(
        &mut self,
        space: &str,
        cursor: Option<&str>,
        worktree: Option<&str>,
        limit: i64,
    ) -> impl Future<Output = Result<Vec<SessionRecord>>> + Send;
    fn session(&mut self, id: &str) -> impl Future<Output = Result<SessionRecord>> + Send;
    /// Counts and last words of a session; `busy` and `gone` are not its to say.
    fn summary(&mut self, id: &str) -> impl Future<Output = Result<Summary>> + Send;
    /// Returns the stored record.
    fn add_session(&mut self, session: &NewSession) -> impl Future<Output = Result<String>> + Send;
    /// Returns the record as it is now.
    fn change_session(
        &mut self,
        id: &str,
        changes: &SessionChanges,
    ) -> impl Future<Output = Result<String>> + Send;
    /// A copy of a session with the messages up to this one. Returns its record.
    fn fork_session(
        &mut self,
        from: &str,
        message: &str,
        id: &str,
        title: &str,
        now: &str,
    ) -> impl Future<Output = Result<String>> + Send;
    /// Stores the worktree, or finds the one it names. Returns its id and its repository.
    fn keep_worktree(
        &mut self,
        source: &str,
        worktree: &PreparedWorktree,
    ) -> impl Future<Output = Result<(String, String)>> + Send;
    fn new_session_id(&self) -> String;

    /// The stored record of a chat of a session or an agent.
    fn chat_record(
        &mut self,
        kind: ChatKind,
        external: &str,
    ) -> impl Future<Output = Result<String>> + Send;
    /// Stores such a record again.
    fn save_chat(&mut self, record: &Value) -> impl Future<Output = Result<()>> + Send;
    /// Messages of a chat after a number, oldest first; the newest ones when `latest`.
    fn messages(
        &mut self,
        chat: &str,
        after: i64,
        limit: i64,
        latest: bool,
    ) -> impl Future<Output = Result<Vec<String>>> + Send;
    /// Adds a message and tells it. Returns it with its number.
    fn post(
        &mut self,
        chat: &ChatInfo,
        author: Value,
        parts: Value,
        state: &str,
    ) -> impl Future<Output = Result<Value>> + Send;
    fn save_message(&mut self, message: &Value) -> impl Future<Output = Result<()>> + Send;
    /// Appends parts (deduplicating cards by `(card, ref)`) to an existing message. False if absent.
    fn attach_parts(
        &mut self,
        chat: &str,
        message_id: &str,
        parts: &[Value],
    ) -> impl Future<Output = Result<bool>> + Send;
    /// Card parts currently stored on a message in SQLite (used to preserve mid-turn offers).
    fn attached_cards(
        &mut self,
        chat: &str,
        message_id: &str,
    ) -> impl Future<Output = Result<Vec<Value>>> + Send;
    /// Stored prompt text of a pending or answered question card.
    fn question_text(&mut self, id: &str) -> impl Future<Output = Result<Option<String>>> + Send;
    /// Marks a stored message `withdrawn: true` and broadcasts `message.completed`.
    fn withdraw_message(
        &mut self,
        chat: &ChatInfo,
        message_id: &str,
    ) -> impl Future<Output = Result<()>> + Send;
    /// Pieces of replies that are older than an hour; the messages have them.
    fn drop_old_pieces(&mut self) -> impl Future<Output = Result<()>> + Send;

    fn new_run_id(&self) -> String;
    fn add_run(&mut self, parent: &str, run: &Run) -> impl Future<Output = Result<()>> + Send;
    fn save_run(&mut self, run: &Run) -> impl Future<Output = Result<()>> + Send;
    /// The running cost of the engine's session of this chat and agent.
    fn keep_total(
        &mut self,
        chat: &str,
        agent: &str,
        engine: &str,
        native: &str,
        total: i64,
    ) -> impl Future<Output = Result<()>> + Send;
    /// Sessions whose title or words hold this text, the last changed first.
    fn search(&mut self, filter: &Search) -> impl Future<Output = Result<Vec<String>>> + Send;

    fn new_permission_id(&self) -> String;
    /// The stored form of the time this many seconds from now.
    fn later(&self, seconds: i64) -> String;
    fn save_permission(
        &mut self,
        permission: &Permission,
    ) -> impl Future<Output = Result<()>> + Send;
    fn permission(&mut self, id: &str) -> impl Future<Output = Result<Permission>> + Send;
    /// Of one chat, or of all, oldest first.
    fn permissions(
        &mut self,
        chat: Option<&str>,
    ) -> impl Future<Output = Result<Vec<Permission>>> + Send;
    fn rule_exists(&mut self, fingerprint: &str) -> impl Future<Output = Result<bool>> + Send;
    fn add_rule(&mut self, rule: &Rule) -> impl Future<Output = Result<()>> + Send;
    fn rules(&mut self) -> impl Future<Output = Result<Vec<StoredRule>>> + Send;
    /// False when there is no such rule.
    fn remove_rule(&mut self, id: &str) -> impl Future<Output = Result<bool>> + Send;

    /// The level a stored chat says for itself. `None` when the chat is not stored.
    fn stored_access(
        &mut self,
        kind: ChatKind,
        id: &str,
    ) -> impl Future<Output = Result<Option<Option<Level>>>> + Send;
    fn set_access(
        &mut self,
        kind: ChatKind,
        id: &str,
        level: Option<Level>,
    ) -> impl Future<Output = Result<()>> + Send;
}

/// Questions to chats and goals that have not moved, answered inside the same transaction.
pub trait Neighbours: Send {
    /// The chat of a session or an agent; the chat of an agent is made when it is missing.
    fn ensure(
        &mut self,
        kind: ChatKind,
        external: &str,
    ) -> impl Future<Output = Result<ChatInfo>> + Send;
    fn find(
        &mut self,
        kind: ChatKind,
        external: &str,
    ) -> impl Future<Output = Result<Option<ChatInfo>>> + Send;
    /// The chat a goal started from: `None` without such a goal, `Some(None)` without a chat.
    fn goal_chat(
        &mut self,
        goal: &str,
    ) -> impl Future<Output = Option<Option<(ChatKind, String)>>> + Send;
    /// The engine of the agent that answers in this chat.
    fn lead_engine(&mut self, chat: &ChatInfo) -> impl Future<Output = Result<String>> + Send;
    /// Fails when the space is gone or archived. Returns its lead, which may be empty.
    fn space_lead(&mut self, space: &str) -> impl Future<Output = Result<String>> + Send;
    fn ensure_can_lead(&mut self, agent: &str) -> impl Future<Output = Result<()>> + Send;
    /// Adds the agent to the space when it is not in it. Returns the agents of the space.
    fn join_space(
        &mut self,
        space: &str,
        agent: &str,
    ) -> impl Future<Output = Result<Vec<String>>> + Send;
    fn repository(
        &mut self,
        space: &str,
        source: &str,
    ) -> impl Future<Output = Result<Repo>> + Send;
    /// The folder of a worktree and the branch in its record, empty when detached.
    fn tree_at(&mut self, id: &str) -> impl Future<Output = Result<(String, String)>> + Send;
    /// Whether the folder of a worktree is still there. False also when it is unknown.
    fn worktree_live(&mut self, id: &str) -> impl Future<Output = bool> + Send;
    /// Whether a worktree is active and there. Fails when it is unknown.
    fn worktree_usable(&mut self, id: &str) -> impl Future<Output = Result<bool>> + Send;
    fn agent(&mut self, id: &str) -> impl Future<Output = Result<AgentFacts>> + Send;
    fn agents(&mut self) -> impl Future<Output = Result<Vec<AgentFacts>>> + Send;
    /// The lead of a space, which may be empty, and its agents. Fails as `space_lead` does.
    fn space_members(
        &mut self,
        space: &str,
    ) -> impl Future<Output = Result<(String, Vec<String>)>> + Send;
}

/// Git of the repositories.
pub trait Git: Send + Sync {
    fn prepare(
        &self,
        repo: &Repo,
        ask: &WorktreeAsk,
        session: &str,
        mode: &str,
    ) -> impl Future<Output = Result<PreparedWorktree>> + Send;
    /// Undoes `prepare` when the session was not stored.
    fn discard(&self, repo: &Repo, prepared: &PreparedWorktree) -> impl Future<Output = ()> + Send;
    /// What is checked out in a folder, empty for a detached HEAD. `None` when git cannot say.
    fn branch(&self, path: &str) -> impl Future<Output = Option<String>> + Send;
}

/// The running node: its engines and turns.
pub trait Node: Changes {
    type Watch: Send;
    /// While this lives, no terminal opens in a folder that is being made or removed.
    type Held<'a>: Send
    where
        Self: 'a;

    fn hold_paths(&self) -> impl Future<Output = Self::Held<'_>> + Send;
    fn turn_busy(&self, chat: &str) -> bool;
    fn stop_turns(&self, chat: &str);

    fn engine_reads_only(&self, engine_id: &str) -> Result<bool>;
    fn turn_waiting(&self, chat: &str, agent: &str, waiting: bool);
    /// Follows changes for this long.
    fn watch(&self, seconds: i64) -> Self::Watch;
    /// False when the time is up.
    fn changed(&self, watch: &mut Self::Watch) -> impl Future<Output = bool> + Send;
}

pub trait ChatStore: Records + Neighbours + OpsStore + Events<Event> {}
impl<T: Records + Neighbours + OpsStore + Events<Event>> ChatStore for T {}

/// The adapters that chat runs on, named once so that handlers carry one type.
pub trait Adapters: Send + Sync + 'static {
    type Db: Database<Tx: ChatStore + Transaction>;
    type Node: Node + Desk<<Self::Db as Database>::Tx>;
    type Git: Git;
    type Transcripts: Transcripts;
}
