//! The sidebar tree of a space: its repos with their worktrees, and where each session is.

use super::Chats;
use super::ports::{Adapters, Git, Neighbours, Node, Records as ChatRecords};
use super::run::Tx;
use super::sessions::{Listed, summary};
use crate::ports::{Database, Moment};
use crate::spaces::ports::{Records, SpaceStore};
use crate::spaces::space::{self, Shown};
use domain::Result;
use domain::spaces::Worktree;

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
    /// Each with the branch to show when it is not the one in its record.
    pub worktrees: Vec<(R, Option<String>, Vec<Listed>)>,
}

/// Takes the sessions of these worktree records out, in their order.
fn take(sessions: &mut Vec<Listed>, worktrees: &[String]) -> Vec<Listed> {
    let (here, rest) = std::mem::take(sessions).into_iter().partition(|listed| {
        listed
            .record
            .worktree_id
            .as_ref()
            .is_some_and(|id| worktrees.contains(id))
    });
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
        let (mut repos, mut other, mut found_repos) = (vec![], vec![], vec![]);
        for source in tx.sources(id).await? {
            if source.kind != "repo" {
                other.push(source.raw);
                continue;
            }
            let mut folders: Vec<(Worktree, _, Vec<String>)> = vec![];
            for (worktree, record) in tx.worktree_records(&source.id).await? {
                // A folder removed outside Studio (`git worktree remove`) leaves its record behind.
                if !tx.worktree_live(&worktree.id).await {
                    continue;
                }
                // An older version could store the folder of the owner once for each branch.
                let same = folders.iter_mut().find(|(known, ..)| {
                    worktree.external && known.external && known.path == worktree.path
                });
                match same {
                    Some((_, _, ids)) => ids.push(worktree.id),
                    None => {
                        let ids = vec![worktree.id.clone()];
                        folders.push((worktree, record, ids));
                    }
                }
            }
            let folders: Vec<_> = folders
                .into_iter()
                .map(|(worktree, record, ids)| (worktree, record, take(&mut loose, &ids)))
                .collect();
            found_repos.push((source.raw, folders));
        }
        drop(tx);
        // shortcut: one git call for each folder, one after the other; ask once per repository if a tree gets slow.
        for (source, folders) in found_repos {
            let mut worktrees = vec![];
            for (worktree, record, sessions) in folders {
                let now = self.git.branch(&worktree.path).await;
                let now = now.filter(|now| *now != worktree.branch);
                worktrees.push((record, now, sessions));
            }
            repos.push(Checkouts { source, worktrees });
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
