//! The work use cases live in the new crates; this wires them to old code.

use std::sync::Arc;

use application::work::Work;
use application::work::ports::{Adapters, Node};
use infrastructure::db::{Session, SqliteDatabase};
use laravel::db::sqlx::SqliteConnection;
use laravel::prelude::Router;

use crate::{
    Daemon,
    hub::{ActivityLog, Running},
};

pub struct Legacy;

impl Adapters for Legacy {
    type Db = SqliteDatabase<ActivityLog>;
    type Node = Running;
}

pub fn cases(daemon: Arc<Daemon>) -> Work<Legacy> {
    Work {
        db: SqliteDatabase {
            activity: ActivityLog,
        },
        node: Running(daemon),
    }
}

pub fn routes(route: &mut Router) {
    api::work::routes::<Legacy>(route);
}

/// The stores of work inside a transaction of old code.
pub fn within(db: &mut SqliteConnection) -> Session<&mut SqliteConnection, ActivityLog> {
    Session::within(db, ActivityLog)
}

impl Node for Running {
    fn drive(&self, goal: &str) {
        crate::goal::spawn(self.0.clone(), goal.into());
    }
    fn stop_turn(&self, issue: &str) {
        self.0.turns.stop(issue);
    }
    async fn settle(&self, goal: &str, done: bool) {
        crate::memory::of(&self.0).settle(goal, done).await;
    }
}
