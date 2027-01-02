//! What can be read of goals and issues, and the comments on an issue.

use domain::chat::Attachment;
use domain::{Error, Kind, Result};
use serde_json::{Value, json};

use super::deliver::Once;
use super::plan::attach;
use super::ports::{Adapters, Event, Node, Records, Table};
use super::{Work, comments_of, issues_of, open_space, public, tell_issue, text, view};
use crate::chat::ports::Records as _;
use crate::ports::{Changes, Database, Events, Moment, Transaction};

/// The answer and the newest event it includes.
pub type Read<T> = Result<(T, i64)>;

pub(super) async fn add_comment(
    tx: &mut (impl Records + Events<Event> + Moment),
    issue: &Value,
    body: &str,
    files: Vec<Attachment>,
) -> Result<Value> {
    let issue_id = text(issue, "id");
    let goal_id = text(issue, "goal_id");
    let seq = tx.list(Table::Comment, Some(issue_id)).await?.len() + 1;
    let files = attach(tx, goal_id, files).await?;
    let comment = json!({"id":tx.new_id("cmt"),"seq":seq,"issue_id":issue_id,"author":"user",
            "body":body,"created_at":tx.now(),"read_at":null,"files":files});
    tx.add(Table::Comment, issue_id, &comment).await?;
    tell_issue(tx, issue, "issue.comment_added", &comment).await?;
    Ok(comment)
}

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
        if issue["look"] == true {
            let (goal, _) = tx.get(Table::Goal, text(&issue, "goal_id")).await?;
            let goal = view(&mut tx, goal).await?;
            let look = goal["looks"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|l| l["id"] == id)
                .ok_or_else(Error::not_found)?;
            return Ok((look.clone(), tx.head().await?));
        }
        Ok((public(issue), tx.head().await?))
    }

    pub async fn comments(&self, issue: &str) -> Read<Vec<Value>> {
        let mut tx = self.db.read().await?;
        let (job, _) = tx.get(Table::Issue, issue).await?;
        let read = job["last_comment_seq"].as_i64().unwrap_or(0);
        let items = comments_of(&mut tx, issue).await?;
        let items = items.into_iter().map(|item| shown(item, read)).collect();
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

    /// A message of the user to the agent of a job, read in its next turn. A request with the key
    /// of an earlier one gets its answer; `request` is what makes two requests the same one.
    pub async fn comment(
        &self,
        issue_id: &str,
        body: &str,
        files: Vec<Attachment>,
        interrupt: bool,
        once: Option<(Once<'_>, &str)>,
    ) -> Result<Value> {
        let request = once.as_ref().map_or("", |(_, request)| request);
        let path = format!(
            "issue-comment:{issue_id}:{}",
            self.node.fingerprint(request)
        );
        // Everything in one write: the job cannot end, and no key is used twice, meanwhile.
        let mut tx = self.db.begin().await?;
        if let Some((once, _)) = &once
            && let Some((target, answer)) = Records::replay(&mut tx, once.device, once.key).await?
        {
            if target != path {
                return Err(Error::new(
                    Kind::IdempotencyConflict,
                    "This key was used for a different request",
                ));
            }
            return serde_json::from_str(&answer).map_err(|_| Error::internal());
        }
        let (mut issue, _) = tx.get(Table::Issue, issue_id).await?;
        let goal_id = &text(&issue, "goal_id").to_owned();
        let (goal, _) = tx.get(Table::Goal, goal_id).await?;
        if issue["look"] == true {
            if !super::look::current(&goal, &issue)
                || goal["paused"] == true
                || issue["status"] == "cancelled"
            {
                return Err(Error::new(
                    Kind::InvalidTransition,
                    "This conversation is no longer active",
                ));
            }
            if issue["status"] == "done" {
                issue = super::state::change_issue(&mut tx, issue_id, "todo", |i| {
                    i["wake_reason"] = json!("message")
                })
                .await?;
                super::look::queue(&mut tx, &issue).await?;
            }
        } else if matches!(text(&issue, "status"), "done" | "cancelled")
            || goal["status"] != "running"
            // The question that a lead holds is answered, not written to.
            || issue["escalates"].is_string()
        {
            return Err(Error::new(
                Kind::InvalidTransition,
                "This job takes no more messages",
            ));
        }
        let comment = add_comment(&mut tx, &issue, body, files).await?;
        if let Some((once, _)) = &once {
            Records::remember(&mut tx, once.device, once.key, &path, &comment.to_string()).await?;
        }
        // Before the commit, so that the turn that is stopped is the one that was running.
        if interrupt && matches!(text(&issue, "status"), "in_progress" | "in_review") {
            // Kept, so that the next server knows of the stop when the engine ends with this one.
            issue["stopped_run"] = issue["run_id"].clone();
            tx.save(&issue).await?;
            self.node.stop_turn(issue_id);
        }
        tx.commit().await?;
        self.node.notify();
        Ok(comment)
    }

    /// A file of a task, those of its messages and answers too.
    pub async fn goal_file(&self, id: &str, index: i64) -> Result<(String, Vec<u8>)> {
        let mut tx = self.db.read().await?;
        let (goal, _) = tx.get(Table::Goal, id).await?;
        download(&mut tx, id, &goal["files"], index).await
    }

    /// A file of a message of any chat.
    pub async fn message_file(&self, id: &str, index: i64) -> Result<(String, Vec<u8>)> {
        let mut tx = self.db.read().await?;
        let message = tx.stored_message(id).await?;
        download(&mut tx, id, &message["parts"], index).await
    }

    pub async fn runs_of_issue(&self, id: &str) -> Read<Vec<Value>> {
        let mut tx = self.db.read().await?;
        tx.get(Table::Issue, id).await?;
        let runs = tx.issue_runs(id).await?;
        Ok((runs, tx.head().await?))
    }
}

/// A message as clients see it. One from before has no time of reading and no files: a turn had
/// read it when its number was passed, at a time that nobody kept.
pub(super) fn shown(mut comment: Value, read: i64) -> Value {
    if comment.get("read_at").is_none() {
        let was = comment["seq"].as_i64().is_some_and(|seq| seq <= read);
        comment["read_at"] = if was {
            comment["created_at"].clone()
        } else {
            Value::Null
        };
    }
    if comment.get("files").is_none() {
        comment["files"] = json!([]);
    }
    comment
}

/// One of the listed files, by the number that names it. A folder is not one.
async fn download(
    tx: &mut impl Records,
    owner: &str,
    listed: &Value,
    index: i64,
) -> Result<(String, Vec<u8>)> {
    let file = listed
        .as_array()
        .into_iter()
        .flatten()
        .find(|file| file["index"] == index && file["kind"] == "file")
        .ok_or_else(Error::not_found)?;
    let name = file["name"].as_str().unwrap_or_default().to_owned();
    let data = tx.file(owner, index).await?.ok_or_else(Error::not_found)?;
    Ok((name, data))
}
