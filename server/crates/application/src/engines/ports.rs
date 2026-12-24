//! What engines need from the outside and from areas to the right.

use std::future::Future;

use domain::Result;
use domain::engines::{Ending, Engine, Event, Failure, PollResult, Probe, Recipe, Status};

use crate::ports::{Changes, Database, Events, Moment, Transaction};

pub trait Probes: Send {
    /// What the last test found, and its version, which is 0 before the first.
    fn probe(&mut self, engine: &Engine) -> impl Future<Output = Result<(Probe, i64)>> + Send;
}

/// What a person must open, and the code to type there if it needs one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub url: Option<String>,
    pub code: Option<String>,
}

/// How a running sign-in looks from outside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Active {
    pub kind: &'static str,
    pub state: &'static str,
    pub page: Page,
}

/// One running sign-in. When it is dropped, a waiting cancel or new sign-in goes on.
pub trait SignIn: Send + 'static {
    fn kind(&self) -> &'static str;
    /// The next page to show. `None` when the sign-in has stopped.
    fn next(&mut self) -> impl Future<Output = Option<Page>> + Send;
    /// Opens the page on this machine, where the tool does not do it itself.
    fn open(&mut self, page: &Page) -> impl Future<Output = ()> + Send;
    /// Waits until the program is gone.
    fn finish(&mut self) -> impl Future<Output = Ending> + Send;
    /// From now on it is no longer the running sign-in of its engine.
    fn release(&self);
}

/// The programs of the engines on this machine, and the keychain.
pub trait Programs: Send + Sync {
    type SignIn: SignIn;

    fn is_installed(&self, engine: &Engine) -> bool;
    fn install_if_missing(
        &self,
        engine: &Engine,
    ) -> impl Future<Output = std::result::Result<(), Failure>> + Send;
    /// Starts the engine without a prompt, and says whether somebody must sign in first.
    fn needs_sign_in(
        &self,
        engine: &Engine,
    ) -> impl Future<Output = std::result::Result<bool, Failure>> + Send;
    fn poll(&self, engines: &[Engine]) -> impl Future<Output = Vec<(String, PollResult)>> + Send;

    /// `with_key`: a stored key counts as signed in.
    fn status(
        &self,
        engine: &Engine,
        recipe: &Recipe,
        with_key: bool,
    ) -> impl Future<Output = Status> + Send;
    fn has_screen(&self) -> bool;
    /// Starts the tool of the engine. A running sign-in of the same engine is cancelled first.
    fn sign_in(
        &self,
        engine: &Engine,
        recipe: &Recipe,
        browser: bool,
        force: bool,
    ) -> impl Future<Output = Result<Self::SignIn>> + Send;
    fn active(&self, engine_id: &str) -> Option<Active>;
    /// Sends a code to the running sign-in and returns its kind.
    fn submit(
        &self,
        engine_id: &str,
        code: &str,
    ) -> impl Future<Output = Result<&'static str>> + Send;
    fn cancel(&self, engine_id: &str) -> impl Future<Output = ()> + Send;

    fn takes_key(&self, engine: &Engine) -> bool;
    /// False also when the keychain cannot be read.
    fn has_key(&self, engine: &Engine) -> bool;
    /// Asks the provider, then starts the engine with the key. Neither spends tokens.
    fn check_key(&self, engine: &Engine, key: &str) -> impl Future<Output = Result<()>> + Send;
    fn save_key(&self, engine: &Engine, key: &str) -> Result<()>;
    fn delete_key(&self, engine: &Engine) -> Result<()>;
}

/// The running node.
pub trait Node: Changes {
    fn engines(&self) -> &[Engine];
    /// Whether the node is meant for the person at this machine, and not a server elsewhere.
    fn is_local(&self) -> bool;
    /// Running engines start again before their next turn.
    fn restart_engines(&self);
}

pub trait EngineStore: Moment + Probes + Events<Event> {}
impl<T: Moment + Probes + Events<Event>> EngineStore for T {}

/// The adapters that engines run on, named once so that handlers carry one type.
pub trait Adapters: Send + Sync + 'static {
    type Db: Database<Tx: EngineStore + Transaction>;
    type Programs: Programs;
    type Node: Node;
}
