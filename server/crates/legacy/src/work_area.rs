//! The work use cases live in the new crates; this wires them to old code.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use application::work::Work;
use application::work::ports::{Adapters, Node};
use infrastructure::db::{Session, SqliteDatabase};
use infrastructure::work::git;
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
    async fn pause(&self, time: Duration) {
        tokio::time::sleep(time).await;
    }
    async fn clean_up(&self, worktree: &str) {
        let _ = crate::http::worktree::cleanup_delivered(&self.0, worktree, true).await;
    }
    async fn origin_is(&self, repo: &Path, remote: &str) -> bool {
        git::origin_is(repo, remote).await
    }
    async fn push(&self, repo: &Path, remote: &str, sha: &str, branch: &str) -> Result<(), String> {
        git::push(repo, remote, sha, branch).await
    }
    async fn pull_request(
        &self,
        repo: &Path,
        remote: &str,
        branch: &str,
        base: &str,
        title: &str,
        body: &str,
    ) -> Result<(i64, String), String> {
        git::pull_request(repo, remote, branch, base, title, body).await
    }
}
