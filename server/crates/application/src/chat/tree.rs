//! The sidebar tree of a space: its repos with their worktrees, and where each session is.

use super::Chats;
use super::ports::{Adapters, Neighbours, Node, Records as ChatRecords};
use super::run::Tx;
use super::sessions::{Listed, summary};
use crate::ports::{Database, Moment};
use crate::spaces::ports::{Records, SpaceStore};
use crate::spaces::space::{self, Shown};
use domain::Result;

pub struct Tree<R> {
    pub space: Shown<R>,
    pub repos: Vec<Checkouts<R>>,
    /// Attached things that are not a repo.
    pub other: Vec<R>,
    /// Sessions in none of the worktrees shown.
    pub loose: Vec<Listed>,
    pub head: i64,
}

pub struct Checkouts<R> {
    pub source: R,
    pub worktrees: Vec<(R, Vec<Listed>)>,
}

/// Takes the sessions of one worktree out, in their order.
fn take(sessions: &mut Vec<Listed>, worktree: &str) -> Vec<Listed> {
    let (here, rest) = std::mem::take(sessions)
        .into_iter()
        .partition(|listed| listed.record.worktree_id.as_deref() == Some(worktree));
    *sessions = rest;
    here
}

impl<A: Adapters> Chats<A>
where
    Tx<A>: SpaceStore,
{
    pub async fn tree(&self, id: &str) -> Result<Tree<<Tx<A> as Records>::Raw>> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        let (found, _) = space::get(&mut tx, id).await?;
        let shown = space::shown(&mut tx, &found).await?;
        let mut loose = vec![];
        for record in ChatRecords::sessions(&mut tx, id, None, None, i64::MAX).await? {
            let worktree = record.worktree_id.as_deref();
            let mut summary = summary(&mut tx, &record.id, worktree).await?;
            summary.busy = self.node.turn_busy(&record.id);
            loose.push(Listed { record, summary });
        }
        let (mut repos, mut other) = (vec![], vec![]);
        for source in tx.sources(id).await? {
            if source.kind != "repo" {
                other.push(source.raw);
                continue;
            }
            let mut worktrees = vec![];
            for (worktree, record) in tx.worktree_records(&source.id).await? {
                // A folder removed outside Studio (`git worktree remove`) leaves its record behind.
                if tx.worktree_live(&worktree.id).await {
                    worktrees.push((record, take(&mut loose, &worktree.id)));
                }
            }
            repos.push(Checkouts {
                source: source.raw,
                worktrees,
            });
        }
        Ok(Tree {
            space: shown,
            repos,
            other,
            loose,
            head,
        })
    }
}
