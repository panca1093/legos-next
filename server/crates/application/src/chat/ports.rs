//! What chat needs from the outside and from areas to the right.

use std::future::Future;

use domain::Result;
use domain::chat::{
    ChatInfo, ChatKind, Event, ExternalFilter, ExternalSession, Permission, Rule, RunFilter,
    StoredRule,
};
use domain::ops::Level;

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

    fn new_permission_id(&self) -> String;
    /// The stored form of the time this many seconds from now.
    fn later(&self, seconds: i64) -> String;
    fn add_permission(
        &mut self,
        permission: &Permission,
    ) -> impl Future<Output = Result<()>> + Send;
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
    /// A card in the chat, as a message of the system.
    fn card(
        &mut self,
        chat: &ChatInfo,
        card: &str,
        reference: &str,
    ) -> impl Future<Output = Result<()>> + Send;
}

/// The running node: its engines and turns.
pub trait Node: Changes {
    type Watch: Send;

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
    type Node: Node;
    type Transcripts: Transcripts;
}
