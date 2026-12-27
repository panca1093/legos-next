//! Letting devices in, what they may do, and tickets for sockets.

use std::collections::HashMap;
use std::hash::Hash;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use domain::security::{
    CODE_SECONDS, Device, Event, MAX_PENDING, MAX_PENDING_PER_PEER, PairCode, PairRequest, Paired,
    REQUEST_SECONDS, RequestState, STREAM, TICKET_SECONDS, check_platform, compare_code,
    may_use_terminals, pair_code, same_secret, terminal_target,
};
use domain::{Error, Kind, Result};

pub mod ports;

use ports::{Adapters, Closing, Devices, Node, SecurityStore, Store};

use crate::ports::{Changes, Database, Events, Moment, Random, Transaction};

const MINUTE: Duration = Duration::from_secs(60);
const TRIES_PER_MINUTE: u8 = 10;
const MAX_TRACKED: usize = 1024;

/// The device a request comes from: the one login rule of the node.
pub async fn authenticate(devices: &impl Devices, token: Option<&str>) -> Result<Device> {
    let refused = || Error::new(Kind::Unauthenticated, "A valid device token is required");
    let token = token
        .filter(|token| !token.is_empty())
        .ok_or_else(refused)?;
    devices.with_token(token).await?.ok_or_else(refused)
}

/// Counts the tries of each caller in the current minute.
pub struct Tries<K>(Mutex<HashMap<K, (Instant, u8)>>);

impl<K> Default for Tries<K> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<K: Eq + Hash> Tries<K> {
    /// Fails with `refusal` when this caller has no tries left.
    pub fn count(&self, who: K, refusal: &str) -> Result<()> {
        let refused = || Error::new(Kind::RateLimited, refusal);
        let mut tries = self.0.lock().map_err(|_| Error::internal())?;
        if tries.len() >= MAX_TRACKED {
            tries.retain(|_, (since, _)| since.elapsed() < MINUTE);
        }
        if tries.len() >= MAX_TRACKED && !tries.contains_key(&who) {
            return Err(refused());
        }
        let (since, count) = tries.entry(who).or_insert((Instant::now(), 0));
        if since.elapsed() >= MINUTE {
            (*since, *count) = (Instant::now(), 0);
        }
        if *count >= TRIES_PER_MINUTE {
            return Err(refused());
        }
        *count += 1;
        Ok(())
    }

    pub fn clear(&self) {
        if let Ok(mut tries) = self.0.lock() {
            tries.clear();
        }
    }
}

/// Each way to pair counts for itself. Codes and the local token have one count for everybody.
#[derive(Default)]
pub struct Limits {
    pub code: Tries<()>,
    pub local: Tries<()>,
    pub request: Tries<IpAddr>,
}

pub struct Security<A: Adapters> {
    pub db: A::Db,
    pub devices: A::Devices,
    pub random: A::Random,
    pub node: A::Node,
    pub limits: Limits,
}

/// How a new device calls itself.
pub struct Newcomer<'a> {
    pub name: &'a str,
    pub platform: &'a str,
}

/// A device that was just let in, with its token, which is shown only now.
pub struct Welcome {
    pub device: Paired,
    pub token: String,
}

/// What a waiting device gets back, with the secret it polls with.
pub struct Asked {
    pub request: PairRequest,
    pub secret: String,
}

pub struct Ticket {
    pub ticket: String,
    pub expires_at: String,
}

fn invalid(detail: &str) -> Error {
    Error::new(Kind::Validation, detail)
}

fn bytes<const N: usize>(random: &impl Random) -> Result<[u8; N]> {
    let mut bytes = [0; N];
    random.fill(&mut bytes)?;
    Ok(bytes)
}

pub fn new_token(random: &impl Random) -> Result<String> {
    Ok(domain::security::token(bytes(random)?))
}

/// Makes a code for one new device, in the caller's transaction.
pub async fn new_code(
    tx: &mut (impl Store + Moment),
    random: &impl Random,
    port: u16,
) -> Result<PairCode> {
    for _ in 0..8 {
        let code = pair_code(bytes(random)?);
        if let Some(expires_at) = tx.add_code(&code, CODE_SECONDS).await? {
            return Ok(PairCode::new(code, expires_at, port));
        }
    }
    Err(Error::internal())
}

/// Refuses a device from now on. False when there is no such device, or it was refused already.
pub async fn forget(tx: &mut impl Store, id: &str) -> Result<bool> {
    let known = tx.revoke(id).await?;
    if known {
        tx.drop_tickets(id).await?;
    }
    Ok(known)
}

/// The device that a ticket was made for. A ticket works once, for one target.
pub async fn use_ticket(
    db: &impl Database<Tx: Store>,
    ticket: &str,
    target: &str,
) -> Result<Device> {
    let refused = || Error::new(Kind::InvalidTicket, "A fresh stream ticket is required");
    if ticket.len() != 64 {
        return Err(refused());
    }
    let mut tx = db.begin().await?;
    let device = tx.take_ticket(ticket, target).await?.ok_or_else(refused)?;
    tx.commit().await?;
    Ok(device)
}

impl<A: Adapters> Security<A> {
    pub async fn pairing_code(&self) -> Result<PairCode> {
        let mut tx = self.db.begin().await?;
        let code = new_code(&mut tx, &self.random, self.node.port()).await?;
        tx.commit().await?;
        Ok(code)
    }

    /// Only the very first device may use terminals; the owner decides about later ones.
    async fn let_in(&self, tx: &mut impl SecurityStore, new: &Newcomer<'_>) -> Result<Welcome> {
        let terminal = !tx.has_devices().await?;
        self.add(tx, new, terminal).await
    }

    async fn add(
        &self,
        tx: &mut impl SecurityStore,
        new: &Newcomer<'_>,
        terminal: bool,
    ) -> Result<Welcome> {
        let token = new_token(&self.random)?;
        let device = tx
            .add_device(new.name, new.platform, terminal, &token)
            .await?;
        Ok(Welcome { device, token })
    }

    pub async fn pair(&self, new: Newcomer<'_>, code: &str) -> Result<Welcome> {
        check_platform(new.platform)?;
        let code = code.trim().to_ascii_uppercase();
        if code.len() != 6 {
            return Err(invalid(
                "Enter the six-character code printed by studio pair",
            ));
        }
        self.limits
            .code
            .count((), "Try pairing again in one minute")?;
        let mut tx = self.db.begin().await?;
        if !tx.use_code(&code).await? {
            return Err(invalid("Pairing code is invalid, used or expired"));
        }
        let welcome = self.let_in(&mut tx, &new).await?;
        tx.commit().await?;
        Ok(welcome)
    }

    /// Whether the caller can read the token file, so runs as the user of this machine.
    pub fn is_on_this_machine(&self, token: &str) -> Result<()> {
        self.limits
            .local
            .count((), "Try pairing again in one minute")?;
        let expected = self
            .node
            .local_token()
            .ok_or_else(|| invalid("local.token is missing; run studio init"))?;
        let expected = expected.trim();
        if expected.is_empty() || !same_secret(token, expected) {
            return Err(Error::new(Kind::Forbidden, "local.token does not match"));
        }
        Ok(())
    }

    /// For a client on this machine, which can read the token file.
    pub async fn pair_local(&self, new: Newcomer<'_>, token: &str) -> Result<Welcome> {
        check_platform(new.platform)?;
        self.is_on_this_machine(token)?;
        let _held = self.node.hold_terminals().await;
        let mut tx = self.db.begin().await?;
        // Who can read the token file already has a shell, and one machine has one app.
        let welcome = self.add(&mut tx, &new, true).await?;
        let replaced = tx.make_local(&welcome.device.id).await?;
        for id in &replaced {
            tx.drop_tickets(id).await?;
            let device_id = id.as_str().into();
            tx.publish(&Event::Revoked { device_id }).await?;
        }
        tx.commit().await?;
        for id in &replaced {
            self.node.close_terminals(id, Closing::Revoked).await?;
        }
        Ok(welcome)
    }

    pub async fn devices(&self) -> Result<(Vec<Paired>, i64)> {
        let mut tx = self.db.read().await?;
        Ok((tx.devices().await?, tx.head().await?))
    }

    pub async fn revoke(&self, token: Option<&str>, id: &str) -> Result<()> {
        let _held = self.node.hold_terminals().await;
        // Read again: the caller may have been revoked while this waited.
        authenticate(&self.devices, token).await?.may_revoke(id)?;
        let mut tx = self.db.begin().await?;
        if !tx.revoke(id).await? {
            return Err(Error::not_found());
        }
        let device_id = id.into();
        tx.publish(&Event::Revoked { device_id }).await?;
        tx.commit().await?;
        self.node.close_terminals(id, Closing::Revoked).await
    }

    /// `terminal` carries its own error, so that a caller without the permission learns that first.
    pub async fn permit_terminals(
        &self,
        token: Option<&str>,
        id: &str,
        terminal: Result<bool>,
    ) -> Result<Paired> {
        let _held = self.node.hold_terminals().await;
        authenticate(&self.devices, token)
            .await?
            .may_change_devices()?;
        let terminal = terminal?;
        let mut tx = self.db.begin().await?;
        let device = tx
            .set_terminal(id, terminal)
            .await?
            .ok_or_else(Error::not_found)?;
        tx.publish(&Event::PermissionChanged {
            device_id: id.into(),
            terminal,
        })
        .await?;
        tx.commit().await?;
        if terminal {
            self.node.notify();
        } else {
            self.node.close_terminals(id, Closing::NotAllowed).await?;
        }
        Ok(device)
    }

    async fn ticket(&self, device: &Device, target: &str) -> Result<Ticket> {
        let ticket = new_token(&self.random)?;
        let mut tx = self.db.begin().await?;
        let expires_at = tx
            .add_ticket(&ticket, &device.id, target, TICKET_SECONDS)
            .await?;
        tx.commit().await?;
        Ok(Ticket { ticket, expires_at })
    }

    pub async fn stream_ticket(&self, device: &Device) -> Result<Ticket> {
        self.ticket(device, STREAM).await
    }

    /// `terminal` carries its own error, so that a caller that may not use terminals learns that first.
    pub async fn terminal_ticket(
        &self,
        token: Option<&str>,
        terminal: Result<&str>,
    ) -> Result<Ticket> {
        let held = self.node.hold_terminals().await;
        let device = authenticate(&self.devices, token).await?;
        may_use_terminals(A::Node::terminals_enabled(&held), device.terminal)?;
        let id = terminal?;
        self.node.check_terminal(id)?;
        self.ticket(&device, &terminal_target(id)).await
    }

    /// A new device asks to be let in.
    pub async fn ask(&self, new: Newcomer<'_>, peer: IpAddr) -> Result<Asked> {
        check_platform(new.platform)?;
        self.limits.request.count(peer, "Try again in one minute")?;
        let code = compare_code(bytes(&self.random)?);
        let secret = new_token(&self.random)?;
        let peer = peer.to_string();
        let mut tx = self.db.begin().await?;
        tx.expire_approved().await?;
        tx.drop_old_requests().await?;
        let (all, own) = tx.pending(&peer).await?;
        if all >= MAX_PENDING || own >= MAX_PENDING_PER_PEER {
            let detail = "Too many pending pairing requests";
            return Err(Error::new(Kind::RateLimited, detail));
        }
        let request = tx
            .add_request(&new, code, &secret, &peer, REQUEST_SECONDS)
            .await?;
        tx.publish(&Event::Asked(request.clone())).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(Asked { request, secret })
    }

    pub async fn requests(&self, caller: &Device) -> Result<(Vec<PairRequest>, i64)> {
        caller.may_let_in()?;
        let mut tx = self.db.read().await?;
        Ok((tx.requests().await?, tx.head().await?))
    }

    /// The answer for a waiting device. The token of an approval is given out once.
    pub async fn poll(&self, id: &str, secret: &str) -> Result<(RequestState, Option<Welcome>)> {
        let mut tx = self.db.begin().await?;
        tx.expire_approved().await?;
        let (request, state, hash) = tx.request(id).await?.ok_or_else(Error::not_found)?;
        if !same_secret(&hash.0, &tx.hash(secret).0) {
            return Err(Error::not_found());
        }
        let state = state.at(&tx.now(), &request.expires_at);
        let welcome = if state == RequestState::Approved {
            Some(tx.collect(id).await?)
        } else {
            None
        };
        tx.commit().await?;
        Ok((state, welcome))
    }

    pub async fn approve(&self, caller: &Device, id: &str) -> Result<()> {
        caller.may_let_in()?;
        let mut tx = self.db.begin().await?;
        let (request, state, _) = tx.request(id).await?.ok_or_else(Error::not_found)?;
        if state.at(&tx.now(), &request.expires_at) != RequestState::Pending {
            let detail = "Pairing request is no longer pending";
            return Err(Error::new(Kind::InvalidTransition, detail));
        }
        let new = Newcomer {
            name: &request.device_name,
            platform: &request.platform,
        };
        let welcome = self.add(&mut tx, &new, false).await?;
        tx.approve(id, &welcome).await?;
        self.resolve(tx, id, RequestState::Approved).await
    }

    pub async fn deny(&self, caller: &Device, id: &str) -> Result<()> {
        caller.may_let_in()?;
        let mut tx = self.db.begin().await?;
        if !tx.deny(id).await? {
            return Err(Error::not_found());
        }
        self.resolve(tx, id, RequestState::Denied).await
    }

    async fn resolve(
        &self,
        mut tx: <A::Db as Database>::Tx,
        id: &str,
        state: RequestState,
    ) -> Result<()> {
        let id = id.into();
        tx.publish(&Event::Resolved { id, state }).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    use super::*;

    struct Known;

    impl Devices for Known {
        async fn may_use_terminals(&self, id: &str) -> Result<bool> {
            Ok(id == "dev_1")
        }

        async fn with_token(&self, token: &str) -> Result<Option<Device>> {
            Ok((token == "good").then(|| Device {
                id: "dev_1".into(),
                terminal: false,
            }))
        }
    }

    fn now<T>(future: impl Future<Output = T>) -> T {
        match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("the fake never waits"),
        }
    }

    #[test]
    fn only_a_known_token_logs_in() {
        for (token, want) in [
            (Some("good"), Ok("dev_1")),
            (Some("bad"), Err(Kind::Unauthenticated)),
            (Some(""), Err(Kind::Unauthenticated)),
            (None, Err(Kind::Unauthenticated)),
        ] {
            let got = now(authenticate(&Known, token));
            let got = got.as_ref().map(|d| d.id.as_str()).map_err(|e| e.kind);
            assert_eq!(got, want, "{token:?}");
        }
    }
}
