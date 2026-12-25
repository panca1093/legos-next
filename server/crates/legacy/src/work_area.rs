//! The work use cases live in the new crates; this wires them to old code.

use std::sync::Arc;

use application::work::Work;
use application::work::ports::Adapters;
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
    type Changes = Running;
}

pub fn cases(daemon: Arc<Daemon>) -> Work<Legacy> {
    Work {
        db: SqliteDatabase {
            activity: ActivityLog,
        },
        changes: Running(daemon),
    }
}

pub fn routes(route: &mut Router) {
    api::work::routes::<Legacy>(route);
}

/// The stores of work inside a transaction of old code.
pub fn within(db: &mut SqliteConnection) -> Session<&mut SqliteConnection, ActivityLog> {
    Session::within(db, ActivityLog)
}
