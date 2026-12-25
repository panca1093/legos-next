//! What MCP servers need from the outside.

use std::future::Future;

use domain::Result;
use domain::connections::servers::{Authority, Server, View};
use domain::connections::sign_in::{Client, Reply, Tokens};
use domain::connections::skills::{Meta, Policy, SkillRef, Stored};
use domain::connections::{Owned, Scope};

use super::Apps;
use crate::ports::{Changes, Database, Events, Moment, Transaction};

#[derive(Debug, Clone)]
pub enum Event {
    ServerUpdated(Box<View>),
    ServerDeleted(String),
    SkillUpdated(Box<domain::connections::skills::Version>),
    AgentChanged(String),
}

/// A line of the activity log about a server. Never holds a credential.
#[derive(Debug, Clone, PartialEq)]
pub enum Logged {
    Created { name: String, transport: String },
    Updated { name: String, enabled: bool },
    Confirmed { endpoint: String },
    Deleted,
}

pub trait Servers: Send {
    fn server(&mut self, id: &str) -> impl Future<Output = Result<(Server, i64)>> + Send;
    fn servers(&mut self) -> impl Future<Output = Result<Vec<Server>>> + Send;
    fn add_server(&mut self, server: &Server) -> impl Future<Output = Result<()>> + Send;
    /// Fields that a newer version stored are kept; what was taken out of a map is gone.
    fn save_server(&mut self, server: &Server) -> impl Future<Output = Result<()>> + Send;
    /// Also forgets what was compared when it was imported.
    fn remove_server(&mut self, id: &str) -> impl Future<Output = Result<()>> + Send;
    fn log_server(&mut self, id: &str, line: Logged) -> impl Future<Output = Result<()>> + Send;
    fn new_server_id(&self) -> String;
}

/// What Studio remembers to have written into harness configs.
pub trait Ledger: Send {
    fn owned(
        &mut self,
        kind: &str,
        id: &str,
        harness: &str,
    ) -> impl Future<Output = Result<Option<Owned>>> + Send;
    fn remember(
        &mut self,
        kind: &str,
        id: &str,
        harness: &str,
        owned: &Owned,
    ) -> impl Future<Output = Result<()>> + Send;
    fn forget(
        &mut self,
        kind: &str,
        id: &str,
        harness: &str,
    ) -> impl Future<Output = Result<()>> + Send;
    /// Where a skill is installed, also by versions that kept no ledger.
    fn skill_harnesses(&mut self, slug: &str) -> impl Future<Output = Result<Vec<String>>> + Send;
    /// Forgets the old record of an install, which the ledger replaces.
    fn forget_old_skill(
        &mut self,
        slug: &str,
        harness: &str,
    ) -> impl Future<Output = Result<()>> + Send;
}

/// Secrets at rest. `bound_to` must be the same to open one again.
pub trait Secrets: Send + Sync {
    fn seal(&self, bound_to: &str, plaintext: &str) -> Result<String>;
    /// Headers and environment are sealed as one object of texts.
    fn seal_map(
        &self,
        bound_to: &str,
        map: &std::collections::BTreeMap<&str, &str>,
    ) -> Result<String>;
    fn open(&self, bound_to: &str, sealed: &str) -> Result<String>;
}

/// The config files of the harnesses on this machine.
pub trait HarnessFiles: Send + Sync {
    fn supports(&self, harness: &str) -> bool;
    /// Writes or removes Studio's entry, and returns what was written.
    fn write_server(
        &self,
        harness: &str,
        id: &str,
        enabled: bool,
        owned: Option<&Owned>,
    ) -> Result<Option<Owned>>;
    fn new_revision(&self) -> String;
    fn remove_skill(&self, harness: &str, slug: &str, owned: Option<&Owned>) -> Result<()>;
    /// The harnesses that Studio can write to, in the order they are listed.
    fn writable(&self) -> &'static [&'static str];
    /// Harnesses that read the same skills folder.
    fn shares_skills(&self, a: &str, b: &str) -> bool;
    /// Copies a version of a skill into the harness, or takes it out, and returns what was written.
    fn write_skill(
        &self,
        harness: &str,
        slug: &str,
        hash: Option<&str>,
        owned: Option<&Owned>,
    ) -> Result<()>;
    fn written_skill(&self, harness: &str, slug: &str, hash: &str) -> Result<Owned>;
    fn server_is_current(&self, harness: &str, id: &str) -> Option<bool>;
    fn skill_is_current(&self, harness: &str, slug: &str, hash: &str) -> Option<bool>;
}

/// What the address and headers of a server may look like, and whether it answers.
pub trait Upstreams: Send + Sync {
    fn is_web_address(&self, address: &str) -> bool;
    fn is_header_name(&self, name: &str) -> bool;
    fn is_header_value(&self, value: &str) -> bool;
    /// The names of its tools, or why it cannot be used.
    fn probe(
        &self,
        server: &Server,
    ) -> impl Future<Output = std::result::Result<Vec<String>, String>> + Send;
    /// Ends the sign-in of a server that is about to be deleted. Best effort.
    fn sign_out(&self, id: &str) -> impl Future<Output = ()> + Send;
}

/// The Composio service and the owner's key to it.
pub trait Composio: Send + Sync {
    fn has_key(&self) -> bool;
    /// Asks Composio before saving.
    fn save_key(&self, key: &str) -> impl Future<Output = Result<()>> + Send;
    fn delete_key(&self) -> Result<()>;
    fn apps(
        &self,
        query: &str,
        cursor: &str,
        limit: usize,
    ) -> impl Future<Output = Result<Apps>> + Send;
    /// The page on which one app is connected.
    fn link(&self, slug: &str) -> impl Future<Output = Result<String>> + Send;
}

/// Why the sign-in of a server could not start.
pub enum Fail {
    Unreachable(String),
    Unsupported(String),
}

/// What a sign-in server says about itself.
pub struct Found {
    pub authority: Authority,
    pub registration_endpoint: Option<String>,
}

/// The sign-in server, and what it takes to talk to it safely.
pub trait SignInServer: Send + Sync {
    fn discover(
        &self,
        endpoint: &str,
    ) -> impl Future<Output = Result<std::result::Result<Found, Fail>>> + Send;
    fn register(
        &self,
        found: &Found,
        redirect: &str,
    ) -> impl Future<Output = Result<std::result::Result<Client, Fail>>> + Send;
    /// The error is the code of the server, `network` or `server_error`.
    fn token(
        &self,
        endpoint: &str,
        form: &[(&'static str, String)],
    ) -> impl Future<Output = std::result::Result<Reply, String>> + Send;
    fn revoke(
        &self,
        endpoint: &str,
        form: &[(&'static str, String)],
    ) -> impl Future<Output = ()> + Send;
    fn authorization_url(
        &self,
        authority: &Authority,
        client_id: &str,
        redirect: &str,
        state: &str,
        verifier: &str,
    ) -> Result<String>;
    fn random(&self, bytes: usize) -> Result<String>;
    fn digest(&self, value: &str) -> String;
    fn seal_client(&self, id: &str, client: &Client) -> Result<String>;
    fn open_client(&self, id: &str, sealed: &str) -> Option<Client>;
    fn seal_tokens(&self, id: &str, tokens: &Tokens) -> Result<String>;
    fn open_tokens(&self, id: &str, sealed: &str) -> Option<Tokens>;
    fn seal_verifier(&self, id: &str, verifier: &str) -> Result<String>;
    fn open_verifier(&self, id: &str, sealed: &str) -> Result<String>;
    /// Held while one token is renewed, so that two requests do not both do it.
    fn one_renewal(&self) -> impl Future<Output = impl Send> + Send;
}

pub trait SignInStore: Moment + Servers + Events<Event> {}
impl<T: Moment + Servers + Events<Event>> SignInStore for T {}

/// The adapters that a sign-in runs on. It needs no running node, only somebody to tell.
pub trait SignInAdapters: Send + Sync + 'static {
    type Db: Database<Tx: SignInStore + Transaction>;
    type Server: SignInServer;
}

/// A version that was put into the library.
pub struct Added {
    pub meta: Meta,
    pub slug: String,
    pub hash: String,
    pub trust: String,
}

/// The files of a version, and those that are too big or no text.
pub struct ReadFiles {
    pub files: std::collections::BTreeMap<String, String>,
    pub skipped: Vec<String>,
}

/// A folder cloned for an import, gone when dropped.
pub trait Folder: Send {
    fn path(&self) -> &std::path::Path;
}

/// The library of skill folders.
pub trait SkillFiles: Send + Sync {
    /// Copies a folder into the library, unless it is there already.
    fn add(&self, source: &std::path::Path) -> Result<Added>;
    fn add_texts(&self, files: &[(String, String)]) -> Result<Added>;
    fn read(&self, slug: &str, hash: &str) -> Result<ReadFiles>;
    fn clone_commit(
        &self,
        url: &str,
        commit: &str,
    ) -> impl Future<Output = Result<tempfile::TempDir>> + Send;
}

/// A line of the activity log about a skill.
#[derive(Debug, Clone, PartialEq)]
pub enum SkillLine {
    Imported { trust: String },
    Edited { trust: String },
    Restored,
    Confirmed { skill: String },
}

/// A saved test input of a skill.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Input {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub text: String,
    pub created_at: String,
    pub updated_at: String,
}

pub trait Skills: Send {
    fn latest_hash(&mut self, slug: &str) -> impl Future<Output = Result<Option<String>>> + Send;
    /// The newest version of each skill, by slug.
    fn latest_versions(&mut self) -> impl Future<Output = Result<Vec<Stored>>> + Send;
    /// Newest first.
    fn versions(&mut self, slug: &str) -> impl Future<Output = Result<Vec<Stored>>> + Send;
    fn version(
        &mut self,
        slug: &str,
        hash: &str,
    ) -> impl Future<Output = Result<Option<Stored>>> + Send;
    fn is_enabled(&mut self, slug: &str) -> impl Future<Output = Result<bool>> + Send;
    fn policy(&mut self, slug: &str) -> impl Future<Output = Result<Policy>> + Send;
    /// Which agents name a skill in their settings.
    fn assigned(
        &mut self,
    ) -> impl Future<Output = Result<std::collections::HashMap<String, Vec<String>>>> + Send;
    fn set_access(
        &mut self,
        slug: &str,
        enabled: Option<bool>,
        scope: Option<&Scope>,
    ) -> impl Future<Output = Result<()>> + Send;
    /// Sets only what is given, as an import does.
    fn set_policy(
        &mut self,
        slug: &str,
        scope: Option<&Scope>,
        owner: Option<&str>,
        provenance: Option<&domain::connections::servers::Provenance>,
    ) -> impl Future<Output = Result<()>> + Send;
    /// `false` when this version is stored already.
    fn add_version(&mut self, version: &Stored) -> impl Future<Output = Result<bool>> + Send;
    /// Makes a version the newest. `false` when it is the newest already.
    fn promote(&mut self, slug: &str, hash: &str) -> impl Future<Output = Result<bool>> + Send;
    /// Forgets the installs of a skill, and returns them.
    fn take_installs(
        &mut self,
        slug: &str,
    ) -> impl Future<Output = Result<Vec<(String, Option<Owned>)>>> + Send;
    fn inputs(&mut self, slug: &str) -> impl Future<Output = Result<Vec<Input>>> + Send;
    fn add_input(&mut self, input: &Input) -> impl Future<Output = Result<()>> + Send;
    /// `false` when the skill has no such input.
    fn change_input(&mut self, input: &Input) -> impl Future<Output = Result<bool>> + Send;
    fn input(&mut self, slug: &str, id: &str)
    -> impl Future<Output = Result<Option<Input>>> + Send;
    fn remove_input(&mut self, slug: &str, id: &str) -> impl Future<Output = Result<bool>> + Send;
    fn new_input_id(&self) -> String;
    /// The id of the engine an agent runs on.
    fn agent_engine(&mut self, agent: &str) -> impl Future<Output = Result<Option<String>>> + Send;
    /// The versions an agent's settings name, as the agent sees them.
    fn agent_skills(
        &mut self,
        agent: &str,
        harness: Option<&str>,
    ) -> impl Future<Output = Result<Vec<SkillRef>>> + Send;
    fn confirm(
        &mut self,
        agent: &str,
        slug: &str,
        hash: &str,
    ) -> impl Future<Output = Result<()>> + Send;
    fn log_skill(&mut self, id: &str, line: SkillLine) -> impl Future<Output = Result<()>> + Send;
}

/// The token that a signed-in server takes, renewed when it is about to end.
pub trait Bearer: Send + Sync {
    fn bearer(&self, server: &str) -> impl Future<Output = Option<String>> + Send;
}

/// The running node.
pub trait Node: Changes {
    /// Running engines start again before their next turn.
    fn restart_engines(&self);
}

pub trait ConnectionStore:
    Moment + Servers + Ledger + Skills + super::takeover::Baselines + Events<Event>
{
}
impl<T: Moment + Servers + Ledger + Skills + super::takeover::Baselines + Events<Event>>
    ConnectionStore for T
{
}

/// The adapters that connections run on, named once so that handlers carry one type.
pub trait Adapters: Send + Sync + 'static {
    type Db: Database<Tx: ConnectionStore + Transaction>;
    type Secrets: Secrets;
    type Harness: HarnessFiles;
    type Upstreams: Upstreams;
    type Composio: Composio;
    type Skills: SkillFiles;
    type Node: Node;
}
