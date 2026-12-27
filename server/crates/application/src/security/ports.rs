//! What devices and pairing need from the outside and from areas to the right.

use std::future::Future;

use domain::Result;
use domain::security::{Device, Event, PairRequest, Paired, RequestState, SecretHash};

use super::{Newcomer, Welcome};
use crate::ports::{Changes, Database, Events, Moment, Random, Transaction};

pub trait Devices: Send + Sync {
    /// The device that holds this token and is not revoked.
    fn with_token(&self, token: &str) -> impl Future<Output = Result<Option<Device>>> + Send;
    /// False also for a device that is gone.
    fn may_use_terminals(&self, id: &str) -> impl Future<Output = Result<bool>> + Send;
}

/// Devices, codes, tickets and requests inside one transaction. Secrets are stored only as hashes,
/// except the token of an approval that waits to be collected.
pub trait Store: Send {
    /// Stores a code and returns when it expires. `None` when this code is in use.
    fn add_code(
        &mut self,
        code: &str,
        seconds: i64,
    ) -> impl Future<Output = Result<Option<String>>> + Send;
    /// Whether the code was good. It is not any more.
    fn use_code(&mut self, code: &str) -> impl Future<Output = Result<bool>> + Send;

    /// Whether there ever was a device, also a revoked one.
    fn has_devices(&mut self) -> impl Future<Output = Result<bool>> + Send;
    fn add_device(
        &mut self,
        name: &str,
        platform: &str,
        terminal: bool,
        token: &str,
    ) -> impl Future<Output = Result<Paired>> + Send;
    /// Makes this the one app on the node's own machine, and returns the paired ones that it replaces.
    fn make_local(&mut self, id: &str) -> impl Future<Output = Result<Vec<String>>> + Send;
    fn devices(&mut self) -> impl Future<Output = Result<Vec<Paired>>> + Send;
    /// False when there is no such device, or it is revoked already.
    fn revoke(&mut self, id: &str) -> impl Future<Output = Result<bool>> + Send;
    /// `None` when there is no such device, or it is revoked.
    fn set_terminal(
        &mut self,
        id: &str,
        terminal: bool,
    ) -> impl Future<Output = Result<Option<Paired>>> + Send;

    /// Stores a ticket and returns when it expires.
    fn add_ticket(
        &mut self,
        ticket: &str,
        device: &str,
        target: &str,
        seconds: i64,
    ) -> impl Future<Output = Result<String>> + Send;
    /// Removes a good ticket and returns its device, unless that is revoked.
    fn take_ticket(
        &mut self,
        ticket: &str,
        target: &str,
    ) -> impl Future<Output = Result<Option<Device>>> + Send;
    fn drop_tickets(&mut self, device: &str) -> impl Future<Output = Result<()>> + Send;

    /// An approval that nobody collected in time loses its token, and its device is revoked.
    fn expire_approved(&mut self) -> impl Future<Output = Result<()>> + Send;
    fn drop_old_requests(&mut self) -> impl Future<Output = Result<()>> + Send;
    /// How many requests wait: of everybody, and of this peer.
    fn pending(&mut self, peer: &str) -> impl Future<Output = Result<(i64, i64)>> + Send;
    fn add_request(
        &mut self,
        new: &Newcomer<'_>,
        code: String,
        secret: &str,
        peer: &str,
        seconds: i64,
    ) -> impl Future<Output = Result<PairRequest>> + Send;
    /// The requests that still wait.
    fn requests(&mut self) -> impl Future<Output = Result<Vec<PairRequest>>> + Send;
    /// A request, its state, and the hash of the secret that it is polled with.
    fn request(
        &mut self,
        id: &str,
    ) -> impl Future<Output = Result<Option<(PairRequest, RequestState, SecretHash)>>> + Send;
    fn hash(&self, secret: &str) -> SecretHash;
    fn approve(&mut self, id: &str, welcome: &Welcome) -> impl Future<Output = Result<()>> + Send;
    /// False when the request does not wait any more.
    fn deny(&mut self, id: &str) -> impl Future<Output = Result<bool>> + Send;
    /// Gives out the token of an approval and forgets it.
    fn collect(&mut self, id: &str) -> impl Future<Output = Result<Welcome>> + Send;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Closing {
    Revoked,
    NotAllowed,
}

/// The running node and its terminals.
pub trait Node: Changes {
    /// While this lives, no terminal opens and the terminal switch does not change.
    type Held<'a>: Send
    where
        Self: 'a;

    fn port(&self) -> u16;
    /// What the token file for clients on this machine holds.
    fn local_token(&self) -> Option<String>;
    fn hold_terminals(&self) -> impl Future<Output = Self::Held<'_>> + Send;
    fn terminals_enabled(held: &Self::Held<'_>) -> bool;
    /// Fails when there is no such terminal, or it has ended.
    fn check_terminal(&self, id: &str) -> Result<()>;
    /// Ends the terminals of a device and its views of others, and tells clients.
    fn close_terminals(
        &self,
        device: &str,
        why: Closing,
    ) -> impl Future<Output = Result<()>> + Send;
}

pub trait SecurityStore: Store + Moment + Events<Event> {}
impl<T: Store + Moment + Events<Event>> SecurityStore for T {}

/// The adapters that security runs on, named once so that handlers carry one type.
pub trait Adapters: Send + Sync + 'static {
    type Db: Database<Tx: SecurityStore + Transaction>;
    type Devices: Devices;
    type Random: Random;
    type Node: Node;
}
