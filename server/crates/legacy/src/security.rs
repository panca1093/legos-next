//! The security use cases live in the new crates; this wires them to the terminals and the start-up.

use std::sync::Arc;

use application::ports::Changes;
use application::security::ports::{Adapters, Closing, Node};
use application::security::{self, Security, authenticate};
use axum::http::HeaderMap;
use domain::security::{Device, PairCode};
use domain::{Error, Result};
use infrastructure::db::{Session, SqliteDatabase};
use infrastructure::security::{OsRandom, SqliteDevices};
use laravel::db::sqlx::SqliteConnection;
use laravel::prelude::Router;

use crate::{Daemon, http, hub, hub::ActivityLog, node::Config, term};

pub use api::security::{bearer, is_desktop_origin, is_local_peer, origin_allowed, same_machine};
pub use infrastructure::security::token_hash as hash;

pub struct Legacy;

impl Adapters for Legacy {
    type Db = SqliteDatabase<ActivityLog>;
    type Devices = SqliteDevices;
    type Random = OsRandom;
    type Node = Running;
}

pub struct Running(Arc<Daemon>);

impl Changes for Running {
    fn notify(&self) {
        hub::notify(&self.0);
    }
}

fn failed(error: http::Error) -> Error {
    match error.1 {
        "not_found" => Error::not_found(),
        "invalid_transition" => Error::new(domain::Kind::InvalidTransition, error.2),
        _ => Error::internal(),
    }
}

impl Node for Running {
    type Held<'a> = tokio::sync::MutexGuard<'a, Config>;

    fn port(&self) -> u16 {
        self.0.config.port
    }

    fn local_token(&self) -> Option<String> {
        std::fs::read_to_string(self.0.config.data.join("local.token")).ok()
    }

    async fn hold_terminals(&self) -> Self::Held<'_> {
        self.0.settings.lock().await
    }

    fn terminals_enabled(held: &Self::Held<'_>) -> bool {
        held.terminal.enabled
    }

    fn check_terminal(&self, id: &str) -> Result<()> {
        self.0.terminals.check(id).map_err(failed)
    }

    async fn close_terminals(&self, device: &str, why: Closing) -> Result<()> {
        let code = match why {
            Closing::Revoked => 4003,
            Closing::NotAllowed => 4009,
        };
        let closed = self.0.terminals.revoke(Some(device), code);
        self.notify();
        term::record_closed(&self.0, closed).await.map_err(failed)
    }
}

pub fn cases(daemon: Arc<Daemon>) -> Security<Legacy> {
    Security {
        db: database(),
        devices: SqliteDevices,
        random: OsRandom,
        node: Running(daemon),
        limits: Default::default(),
    }
}

fn database() -> SqliteDatabase<ActivityLog> {
    SqliteDatabase {
        activity: ActivityLog,
    }
}

pub fn public_routes(route: &mut Router) {
    api::security::public_routes::<Legacy>(route);
}

pub fn routes(route: &mut Router) {
    api::security::routes::<Legacy>(route);
}

pub fn token() -> Result<String> {
    security::new_token(&OsRandom)
}

/// Reads the device again. Only for a decision taken after waiting for a lock: every private route has checked the login already.
pub async fn auth(headers: &HeaderMap) -> Result<Device> {
    authenticate(&SqliteDevices, bearer(headers)).await
}

pub async fn use_ticket(ticket: &str, target: &str) -> Result<Device> {
    security::use_ticket(&database(), ticket, target).await
}

pub async fn new_pair_code(db: &mut SqliteConnection, port: u16) -> Result<PairCode> {
    security::new_code(&mut Session::within(db, ActivityLog), &OsRandom, port).await
}

pub async fn forget(db: &mut SqliteConnection, id: &str) -> Result<bool> {
    security::forget(&mut Session::within(db, ActivityLog), id).await
}
