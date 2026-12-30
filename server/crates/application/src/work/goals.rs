//! What can be read of goals and issues, and the comments on an issue.

use domain::{Error, Result};
use serde_json::{Value, json};

use super::ports::{Adapters, Records, Table};
use super::{Work, comments_of, issues_of, open_space, public, tell_issue, view};
use crate::chat::ports::Records as _;
use crate::ports::{Changes, Database, Moment, Transaction};

/// The answer and the newest event it includes.
pub type Read<T> = Result<(T, i64)>;

impl<A: Adapters> Work<A> {
    pub async fn goals(
        &self,
        space: Option<&str>,
        status: Option<&str>,
        kind: Option<&str>,
    ) -> Read<Vec<Value>> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        if let Some(space) = space {
            open_space(&mut tx, space).await?;
        }
        let mut items = vec![];
        for goal in tx.list(Table::Goal, space).await? {
            if status.is_none_or(|status| goal["status"] == status)
                && kind.is_none_or(|kind| goal["type"] == kind)
            {
                items.push(view(&mut tx, goal).await?);
            }
        }
        Ok((items, head))
    }

    /// A goal, the newest event and its version.
    pub async fn goal(&self, id: &str) -> Result<(Value, i64, i64)> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        let (goal, version) = tx.get(Table::Goal, id).await?;
        Ok((view(&mut tx, goal).await?, head, version))
    }

    pub async fn issues(&self, space: &str) -> Read<Vec<Value>> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        open_space(&mut tx, space).await?;
        let mut items = vec![];
        for goal in tx.list(Table::Goal, Some(space)).await? {
            let goal = goal["id"].as_str().unwrap_or_default();
            items.extend(issues_of(&mut tx, goal).await?.into_iter().map(public));
        }
        Ok((items, head))
    }

    pub async fn issue(&self, id: &str) -> Read<Value> {
        let mut tx = self.db.read().await?;
        let (issue, _) = tx.get(Table::Issue, id).await?;
        Ok((public(issue), tx.head().await?))
    }

    pub async fn comments(&self, issue: &str) -> Read<Vec<Value>> {
        let mut tx = self.db.read().await?;
        tx.get(Table::Issue, issue).await?;
        let items = comments_of(&mut tx, issue).await?;
        Ok((items, tx.head().await?))
    }

    /// What was said in the turns of an issue: the newest 500 messages, oldest first.
    pub async fn conversation(&self, issue: &str) -> Read<Vec<Value>> {
        let mut tx = self.db.read().await?;
        tx.get(Table::Issue, issue).await?;
        let messages = tx.messages(issue, 0, 500, true).await?;
        let items = messages
            .iter()
            .map(|message| serde_json::from_str(message).map_err(|_| Error::internal()))
            .collect::<Result<_>>()?;
        Ok((items, tx.head().await?))
    }

    /// A comment of the user.
    pub async fn comment(&self, issue_id: &str, body: &str) -> Result<Value> {
        let mut tx = self.db.begin().await?;
        let (issue, _) = tx.get(Table::Issue, issue_id).await?;
        let seq = tx.list(Table::Comment, Some(issue_id)).await?.len() + 1;
        let comment = json!({"id":tx.new_id("cmt"),"seq":seq,"issue_id":issue_id,"author":"user",
            "body":body,"created_at":tx.now()});
        tx.add(Table::Comment, issue_id, &comment).await?;
        tell_issue(&mut tx, &issue, "issue.comment_added", &comment).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(comment)
    }

    pub async fn runs_of_issue(&self, id: &str) -> Read<Vec<Value>> {
        let mut tx = self.db.read().await?;
        tx.get(Table::Issue, id).await?;
        let runs = tx.issue_runs(id).await?;
        Ok((runs, tx.head().await?))
    }
}
