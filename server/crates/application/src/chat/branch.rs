//! The branch of a session's folder is what git says now; a switch is told once to the chat and to each agent.

use domain::Result;
use domain::chat::ChatInfo;
use serde_json::{Value, json};

use super::Chats;
use super::ports::{Adapters, ChatStore, Git, Neighbours, Records};
use crate::ports::{Database, Transaction};

/// The folder of a session, as stored and as git has it.
pub struct Branch {
    /// In the workspace record.
    pub stored: String,
    /// Empty for a detached HEAD.
    pub now: String,
}

/// What was last told, or what the chat started on.
fn before<'a>(session: &'a Value, told: &'a Value, stored: &'a str) -> &'a str {
    told.as_str()
        .or_else(|| session["branch_start"].as_str())
        .unwrap_or(stored)
}

fn named(branch: &str) -> String {
    match branch {
        "" => "no branch".into(),
        branch => format!("`{branch}`"),
    }
}

fn note(before: &str, now: &str) -> String {
    format!(
        "The branch of your working directory changed: it was {}, it is now {}.",
        named(before),
        named(now)
    )
}

fn line(before: &str, now: &str) -> String {
    let plain = |branch: &str| match branch {
        "" => "no branch".to_owned(),
        branch => branch.to_owned(),
    };
    format!("Branch changed: {} → {}", plain(before), plain(now))
}

async fn stored(tx: &mut impl ChatStore, session: &str) -> Result<Value> {
    let record = tx
        .chat_record(domain::chat::ChatKind::Session, session)
        .await?;
    serde_json::from_str(&record).map_err(|_| domain::Error::internal())
}

/// Writes the line of a switch into the chat, once for the whole chat.
pub(super) async fn tell_chat(
    tx: &mut impl ChatStore,
    info: &ChatInfo,
    branch: &Branch,
) -> Result<()> {
    let mut session = stored(tx, &info.id).await?;
    let was = before(&session, &session["branch_told"], &branch.stored);
    if was == branch.now {
        return Ok(());
    }
    let parts = json!([{"type":"text","text":line(was, &branch.now)}]);
    tx.post(info, json!({"kind":"system"}), parts, "completed")
        .await?;
    session["branch_told"] = json!(branch.now);
    tx.save_chat(&session).await
}

impl<A: Adapters> Chats<A> {
    /// `None` when git cannot say, and then nothing is told. Git runs outside every transaction.
    pub(super) async fn live_branch(&self, worktree: &str) -> Option<Branch> {
        let (path, stored) = {
            let mut tx = self.db.read().await.ok()?;
            tx.tree_at(worktree).await.ok()?
        };
        let now = self.git.branch(&path).await?;
        Some(Branch { stored, now })
    }

    /// What this agent has to hear before its turn.
    pub(super) async fn branch_note(
        &self,
        session: &str,
        agent: &str,
        branch: &Branch,
    ) -> Result<Option<String>> {
        let mut tx = self.db.read().await?;
        let session = stored(&mut tx, session).await?;
        let was = before(&session, &session["branches_told"][agent], &branch.stored);
        Ok((was != branch.now).then(|| note(was, &branch.now)))
    }

    pub(super) async fn keep_told(&self, session: &str, agent: &str, now: &str) -> Result<()> {
        let mut tx = self.db.begin().await?;
        let mut session = stored(&mut tx, session).await?;
        session["branches_told"][agent] = json!(now);
        tx.save_chat(&session).await?;
        tx.commit().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_switch_is_measured_from_what_was_last_told() {
        let old = json!({});
        assert_eq!(before(&old, &old["branch_told"], "main"), "main");
        let new = json!({"branch_start":"","branch_told":"feat/a"});
        assert_eq!(before(&new, &new["branches_told"]["agt"], "main"), "");
        assert_eq!(before(&new, &new["branch_told"], "main"), "feat/a");
        assert_eq!(
            note("main", ""),
            "The branch of your working directory changed: it was `main`, it is now no branch."
        );
        assert_eq!(line("", "feat/a"), "Branch changed: no branch → feat/a");
    }
}
