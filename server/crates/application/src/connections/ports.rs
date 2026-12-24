//! What MCP servers need from the outside.

use std::future::Future;

use domain::Result;
use domain::connections::Owned;
use domain::connections::servers::{Authority, Server, View};
use domain::connections::sign_in::{Client, Reply, Tokens};

use super::Apps;
use crate::ports::{Changes, Database, Events, Moment, Transaction};

#[derive(Debug, Clone)]
pub enum Event {
    ServerUpdated(Box<View>),
    ServerDeleted(String),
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
}

/// Secrets at rest. `bound_to` must be the same to open one again.
pub trait Secrets: Send + Sync {
    fn seal(&self, bound_to: &str, plaintext: &str) -> Result<String>;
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

/// The running node.
pub trait Node: Changes {
    /// Running engines start again before their next turn.
    fn restart_engines(&self);
}

pub trait ConnectionStore: Moment + Servers + Ledger + Events<Event> {}
impl<T: Moment + Servers + Ledger + Events<Event>> ConnectionStore for T {}

/// The adapters that connections run on, named once so that handlers carry one type.
pub trait Adapters: Send + Sync + 'static {
    type Db: Database<Tx: ConnectionStore + Transaction>;
    type Secrets: Secrets;
    type Harness: HarnessFiles;
    type Upstreams: Upstreams;
    type Composio: Composio;
    type Node: Node;
}
