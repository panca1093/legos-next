//! The work use cases live in the new crates; this wires them to old code.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use application::memory::Caller;
use application::work::Work;
use application::work::ports::{Adapters, Harness, Node};
use domain::chat::{ChatInfo, ChatKind, PreparedWorktree, Repo, WorktreeAsk};
use domain::memory::Source;
use infrastructure::chat::worktrees;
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
    type Held<'a> = tokio::sync::MutexGuard<'a, ()>;
    async fn hold_trees(&self) -> Self::Held<'_> {
        self.0.terminal_paths.lock().await
    }
    async fn prepare_worktree(
        &self,
        source: &Repo,
        session: &str,
    ) -> domain::Result<PreparedWorktree> {
        let data = &self.0.config.data;
        worktrees::prepare_worktree(data, source, &WorktreeAsk::default(), session, "branch").await
    }
    async fn discard_worktree(&self, source: Option<&Repo>, prepared: Option<&PreparedWorktree>) {
        worktrees::discard_worktree(source, prepared).await
    }
    fn retry_delay(&self) -> Duration {
        retry_delay()
    }
    async fn add_tree(
        &self,
        repo: &Path,
        base: &str,
        branch: &str,
        id: &str,
    ) -> domain::Result<(String, String, String)> {
        let (name, sha) = git::base(repo, base).await?;
        let parent = self.0.config.data.join("worktrees");
        tokio::fs::create_dir_all(&parent)
            .await
            .map_err(|_| domain::Error::internal())?;
        let path = parent.join(id).to_string_lossy().into_owned();
        git::add_worktree(repo, branch, &path, &sha).await?;
        Ok((path, name, sha))
    }
    async fn scratch(&self, issue: &str) -> domain::Result<PathBuf> {
        let dir = self.0.config.data.join("scratch").join(issue);
        tokio::fs::create_dir_all(&dir)
            .await
            .map_err(|_| domain::Error::internal())?;
        Ok(dir)
    }
    async fn commit(&self, tree: &Path, message: &str) -> domain::Result<String> {
        git::commit(tree, message).await
    }
    async fn fetch(&self, method: &str, url: &str) -> String {
        git::http_status(method, url).await
    }
    async fn shell(&self, command: &str, tree: &Path, seconds: u64) -> (bool, String) {
        git::shell(command, tree, seconds).await
    }
    fn engines(&self) -> Vec<Harness> {
        crate::goal::handoff::engines(&self.0)
    }

    fn drive(&self, goal: &str) {
        crate::goal::spawn(self.0.clone(), goal.into());
    }
    fn stop_turn(&self, issue: &str) {
        self.0.turns.stop(issue);
    }
    fn source(&self, chat: &ChatInfo, agent: &str) -> Option<Source> {
        let turn = self.0.turns.memory(&chat.id, agent)?;
        let caller = Caller {
            agent,
            chat_id: &chat.id,
            chat_kind: match chat.kind {
                ChatKind::Agent => "agent",
                kind => kind.name(),
            },
            space: &chat.space_id,
            goal_id: Some(chat.goal_id.as_str()).filter(|id| !id.is_empty()),
            source_id: chat.source_id.as_deref(),
            plan_mode: Ok(false),
        };
        Some(caller.source(&turn))
    }
    async fn index(&self, note: &str) {
        crate::memory::of(&self.0).index(note).await;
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

fn retry_delay() -> Duration {
    if cfg!(test) {
        Duration::ZERO
    } else {
        Duration::from_secs(2)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_test_does_not_wait_before_a_retry() {
        assert_eq!(super::retry_delay(), std::time::Duration::ZERO);
    }
}
