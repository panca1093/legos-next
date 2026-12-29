//! The sessions of a space: listed, started, renamed and copied.

use domain::chat::{
    Event, NewSession, PreparedWorktree, Repo, SessionChanges, SessionRecord, Summary, WorktreeAsk,
    fork_title, pick_lead,
};
use domain::{Error, Kind, Result};

use super::Chats;
use super::ports::{Adapters, ChatStore, Git, Neighbours, Node, Records};
use crate::ports::{Changes, Database, Events, Moment, Transaction};

/// What a client asks of a new session.
pub struct Draft {
    pub mode: String,
    pub title: String,
    pub lead_agent_id: Option<String>,
    pub source_id: Option<String>,
    pub worktree: WorktreeAsk,
}

/// Each change is its own answer, so that the first wrong one is told.
#[derive(Default)]
pub struct Patch {
    pub lead_agent_id: Option<String>,
    pub title: Option<Result<String>>,
    pub in_history: Option<Result<bool>>,
}

pub struct Listed {
    pub record: SessionRecord,
    pub summary: Summary,
}

pub struct Sessions {
    pub items: Vec<Listed>,
    pub next: Option<String>,
    pub head: i64,
}

fn conflict(detail: &str) -> Error {
    Error::new(Kind::InvalidTransition, detail)
}

/// Stores a session inside the caller's transaction.
pub async fn insert(
    tx: &mut impl ChatStore,
    space: &str,
    session: &str,
    draft: &Draft,
    source: Option<&Repo>,
    prepared: Option<&PreparedWorktree>,
    extra: Option<String>,
) -> Result<String> {
    let of_space = tx.space_lead(space).await?;
    let lead = pick_lead(draft.lead_agent_id.as_deref(), &of_space)?;
    let participants = tx.join_space(space, &lead).await?;
    let worktree = match (source, prepared) {
        (Some(source), Some(prepared)) => {
            if tx.repository(space, &source.id).await?.path != source.path {
                return Err(conflict(
                    "The repository path changed during session creation",
                ));
            }
            Some(tx.keep_worktree(&source.id, prepared).await?)
        }
        _ => None,
    };
    let session = NewSession {
        id: session.into(),
        space_id: space.into(),
        mode: draft.mode.clone(),
        lead_agent_id: lead,
        title: draft.title.clone(),
        participants,
        worktree,
        extra,
        now: tx.now(),
    };
    let data = tx.add_session(&session).await?;
    tx.publish(&Event::SessionCreated {
        topic: format!("space:{space}"),
        data: data.clone(),
    })
    .await?;
    Ok(data)
}

/// Counts and last words, and whether it lost its worktree. The caller knows whether it runs.
pub async fn summary(tx: &mut impl ChatStore, id: &str, worktree: Option<&str>) -> Result<Summary> {
    let mut summary = tx.summary(id).await?;
    if let Some(worktree) = worktree {
        summary.gone = !tx.worktree_live(worktree).await;
    }
    Ok(summary)
}

impl<A: Adapters> Chats<A> {
    pub async fn sessions(
        &self,
        space: &str,
        cursor: Option<&str>,
        worktree: Option<&str>,
        limit: i64,
    ) -> Result<Sessions> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        tx.space_lead(space).await?;
        let records = tx.sessions(space, cursor, worktree, limit + 1).await?;
        let more = records.len() as i64 > limit;
        let mut items = vec![];
        for record in records.into_iter().take(limit as usize) {
            let worktree = record.worktree_id.as_deref();
            let mut summary = summary(&mut tx, &record.id, worktree).await?;
            summary.busy = self.node.turn_busy(&record.id);
            items.push(Listed { record, summary });
        }
        let next = items
            .last()
            .filter(|_| more)
            .map(|item| item.record.id.clone());
        Ok(Sessions { items, next, head })
    }

    pub async fn session(&self, id: &str) -> Result<(Listed, i64)> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        let record = tx.session(id).await?;
        tx.space_lead(&record.space_id).await?;
        let worktree = record.worktree_id.as_deref();
        let mut summary = summary(&mut tx, &record.id, worktree).await?;
        summary.busy = self.node.turn_busy(&record.id);
        Ok((Listed { record, summary }, head))
    }

    pub async fn create_session(&self, space: &str, draft: Draft) -> Result<String> {
        let mut tx = self.db.read().await?;
        let session = tx.new_session_id();
        let source = if draft.mode == "none" {
            None
        } else {
            let of_space = tx.space_lead(space).await?;
            tx.ensure_can_lead(&pick_lead(draft.lead_agent_id.as_deref(), &of_space)?)
                .await?;
            let source = draft
                .source_id
                .as_deref()
                .map(str::trim)
                .filter(|id| !id.is_empty() && id.chars().count() <= 64)
                .ok_or_else(|| {
                    Error::new(Kind::Validation, "source_id must contain 1–64 characters")
                })?;
            Some(tx.repository(space, source).await?)
        };
        let reused = match (&draft.worktree.worktree_id, draft.mode.as_str()) {
            (Some(id), "reuse") => tx.tree_at(id.trim()).await.ok(),
            _ => None,
        };
        drop(tx);
        let prepared = match &source {
            Some(source) => Some(
                self.git
                    .prepare(source, &draft.worktree, &session, &draft.mode)
                    .await?,
            ),
            None => None,
        };
        // What a switch of branch and the changes of this chat are measured from.
        let start = match &prepared {
            Some(PreparedWorktree::Reuse(_)) => match &reused {
                Some((path, _)) => Some((self.git.branch(path).await, self.git.head(path).await)),
                None => None,
            },
            Some(
                PreparedWorktree::Checkout(tree)
                | PreparedWorktree::Branch(tree)
                | PreparedWorktree::Existing(tree),
            ) => Some((Some(tree.branch.clone()), Some(tree.base_sha.clone()))),
            None => None,
        };
        let extra = start.map(|(branch, commit)| {
            serde_json::json!({"branch_start":branch,"commit_start":commit}).to_string()
        });
        let result = {
            let _paths = self.node.hold_paths().await;
            let repo = source.as_ref();
            self.commit_session(space, &session, &draft, repo, prepared.as_ref(), extra)
                .await
        };
        match (&result, &source, &prepared) {
            (Ok(_), ..) => self.node.notify(),
            (Err(_), Some(source), Some(prepared)) => self.git.discard(source, prepared).await,
            _ => {}
        }
        result
    }

    async fn commit_session(
        &self,
        space: &str,
        session: &str,
        draft: &Draft,
        source: Option<&Repo>,
        prepared: Option<&PreparedWorktree>,
        extra: Option<String>,
    ) -> Result<String> {
        let mut tx = self.db.begin().await?;
        let data = insert(&mut tx, space, session, draft, source, prepared, extra).await?;
        tx.commit().await?;
        Ok(data)
    }

    /// A new session in the same worktree, with the chat up to this message.
    pub async fn fork_session(&self, id: &str, message: &str) -> Result<String> {
        let _paths = self.node.hold_paths().await;
        let mut tx = self.db.begin().await?;
        let source = tx.session(id).await?;
        tx.space_lead(&source.space_id).await?;
        if let Some(worktree) = &source.worktree_id
            && !tx.worktree_usable(worktree).await?
        {
            return Err(conflict("This session's worktree is no longer available"));
        }
        let (fork, now) = (tx.new_session_id(), tx.now());
        let data = tx
            .fork_session(id, message, &fork, &fork_title(&source.title), &now)
            .await?;
        tx.publish(&Event::SessionCreated {
            topic: format!("space:{}", source.space_id),
            data: data.clone(),
        })
        .await?;
        tx.commit().await?;
        self.node.notify();
        Ok(data)
    }

    pub async fn change_session(&self, id: &str, patch: Patch) -> Result<String> {
        let mut tx = self.db.begin().await?;
        let record = tx.session(id).await?;
        tx.space_lead(&record.space_id).await?;
        let mut changes = SessionChanges::default();
        if let Some(agent) = &patch.lead_agent_id {
            if self.node.turn_busy(id) {
                return Err(conflict("Stop the current turn before changing the lead"));
            }
            let agent = pick_lead(Some(agent), "")?;
            tx.join_space(&record.space_id, &agent).await?;
            changes.lead_agent_id = Some(agent);
        }
        if let Some(title) = patch.title {
            changes.title = Some(title?);
        }
        if changes.lead_agent_id.is_some() || changes.title.is_some() {
            changes.updated_at = Some(tx.now());
        }
        if let Some(flag) = patch.in_history {
            let flag = flag?;
            if flag && self.node.turn_busy(id) {
                return Err(conflict(
                    "A running session stays in the sidebar until it finishes",
                ));
            }
            if !flag
                && let Some(worktree) = &record.worktree_id
                && !tx.worktree_live(worktree).await
            {
                return Err(conflict("This session's worktree is no longer available"));
            }
            changes.in_history = Some(flag);
        }
        let data = tx.change_session(id, &changes).await?;
        for topic in [
            format!("space:{}", record.space_id),
            format!("session:{id}"),
        ] {
            tx.publish(&Event::SessionUpdated {
                topic,
                data: data.clone(),
            })
            .await?;
        }
        tx.commit().await?;
        self.node.notify();
        Ok(data)
    }
}
