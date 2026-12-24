//! The use cases of engines live in the new crates; this wires them to old code.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use application::engines::Engines;
use application::engines::ports::{Adapters, Node, Probes};
use domain::Result;
use domain::engines::{Engine, Probe};
use infrastructure::db::{Session, SqliteDatabase};
use infrastructure::engines::EnginePrograms;
use laravel::db::sqlx::SqliteConnection;
use laravel::prelude::Router;
use serde_json::{Value, json};

use crate::{
    Daemon,
    hub::{ActivityLog, Running},
};

pub use infrastructure::engines::{is_installed, save_probe};

pub struct Legacy;

impl Adapters for Legacy {
    type Db = SqliteDatabase<ActivityLog>;
    type Programs = EnginePrograms;
    type Node = Running;
}

impl Node for Running {
    fn engines(&self) -> &[Engine] {
        &self.0.engines
    }
    fn is_local(&self) -> bool {
        self.0.config.kind.as_deref().unwrap_or("local") == "local"
    }
    fn restart_engines(&self) {
        self.0.invalidate_peers();
    }
}

pub fn cases(daemon: Arc<Daemon>) -> Engines<Legacy> {
    Engines {
        db: SqliteDatabase {
            activity: ActivityLog,
        },
        programs: EnginePrograms {
            data: daemon.config.data.clone(),
            keys: daemon.apikeys.clone(),
            sign_ins: daemon.logins.clone(),
        },
        node: Running(daemon),
        usage: Default::default(),
        preparing: Default::default(),
    }
}

pub fn routes(route: &mut Router) {
    api::engines::routes::<Legacy>(route);
}

pub async fn probe(db: &mut SqliteConnection, engine: &Engine) -> Result<Probe> {
    let (probe, _) = Session::within(db, ActivityLog).probe(engine).await?;
    Ok(probe)
}

const POLL_INTERVAL: Duration = Duration::from_secs(60);

/// Asks for usage while somebody looks.
pub fn start(daemon: Arc<Daemon>, engines: Arc<Engines<Legacy>>) {
    laravel::task::spawn(async move {
        let mut interval = tokio::time::interval(POLL_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        interval.tick().await;
        loop {
            interval.tick().await;
            if daemon.node_subscribers.load(Ordering::Relaxed) > 0 {
                let _ = engines.poll_usage().await;
            }
        }
    });
}

/// Adds the page and code of a running sign-in to its stored `waiting` event, for a live client.
/// They are never stored.
pub fn reveal(daemon: &Daemon, data: &mut Value) {
    let id = data["engine_id"].as_str();
    let Some(id) = id.filter(|_| data["state"] == "waiting") else {
        return;
    };
    if let Some(active) = daemon.logins.active(id) {
        data["url"] = json!(active.page.url);
        data["code"] = json!(active.page.code);
    }
}
