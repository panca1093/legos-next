//! Sources of a space, the worktrees of a repository, and what is read in them.

use std::collections::HashSet;
use std::path::Path;

use domain::spaces::{Diff, DirListing, Entry, Given, Repo, Source, What, Worktree, valid_path};
use domain::{Error, Kind, Result};

use super::ports::{Adapters, Event, Neighbours, Records, Repos, Shells, SpaceStore};
use super::space::get;
use super::{Snapshot, Spaces, conflict, invalid, ports::Node};
use crate::ports::{Changes, Database, Events, Moment, Transaction};

/// A source as the request describes it.
pub struct NewSource {
    pub kind: String,
    pub name: String,
    pub mode: String,
    pub url: Given<String>,
    pub path: Given<String>,
    pub base_branch: Option<String>,
}

/// One local branch, and whether a session may open it.
pub struct Branch {
    pub name: String,
    pub current: bool,
    pub worktree_id: Option<String>,
    pub checked_out_elsewhere: bool,
}

pub struct Branches {
    pub current: String,
    pub items: Vec<Branch>,
}

/// Saves a source in the caller's transaction.
pub async fn save<S: SpaceStore>(tx: &mut S, space: &str, source: &S::Raw) -> Result<()> {
    tx.insert_source(space, source).await?;
    let event = Event::SourceAttached {
        space: space.to_owned(),
        source: source.clone(),
    };
    tx.publish(&event).await
}

fn live(repos: &impl Repos, tree: &Worktree) -> bool {
    tree.external || repos.is_dir(&tree.path)
}

fn unavailable() -> Error {
    conflict("The worktree is no longer available")
}

type Raw<A> = <<<A as Adapters>::Db as Database>::Tx as Records>::Raw;

impl<A: Adapters> Spaces<A> {
    pub async fn sources(&self, space: &str) -> Result<Snapshot<Vec<Raw<A>>>> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        get(&mut tx, space).await?;
        let data = tx
            .sources(space)
            .await?
            .into_iter()
            .map(|s| s.raw)
            .collect();
        Ok(Snapshot { data, head })
    }

    pub async fn attach(&self, space: &str, new: NewSource) -> Result<Raw<A>> {
        let kind = new.kind.as_str();
        let mode = new.mode.as_str();
        if kind == "repo" && !matches!(mode, "local" | "clone" | "create") {
            return Err(invalid("mode must be local, clone, or create"));
        }
        get(&mut self.db.read().await?, space).await?;
        let path = new.path.text().unwrap_or_default();
        let mut made = None;
        let what = match kind {
            "repo" if mode == "clone" => {
                let url = new.url.required("url", 4096)?;
                self.repos.check_address(url)?;
                let to = self.repos.destination(path, &new.name).await?;
                made = Some(self.repos.clone_to(url, &to).await?);
                let (path, base_branch) = self
                    .repos
                    .made_at(&to, "Cloned repository path does not exist")
                    .await?;
                What::Repo(Repo {
                    path,
                    base_branch,
                    remote_url: Some(self.repos.redact(url)),
                })
            }
            "repo" if mode == "create" => {
                let branch = new
                    .base_branch
                    .as_deref()
                    .map(str::trim)
                    .filter(|b| !b.is_empty())
                    .unwrap_or("main");
                if branch.starts_with('-') || branch.len() > 255 {
                    return Err(invalid("Invalid branch name"));
                }
                let to = self.repos.destination(path, &new.name).await?;
                made = Some(self.repos.create(&to, &new.name, branch).await?);
                let (path, base_branch) = self
                    .repos
                    .made_at(&to, "Created repository path does not exist")
                    .await?;
                What::Repo(Repo {
                    path,
                    base_branch,
                    remote_url: None,
                })
            }
            "repo" | "folder" | "doc" => {
                let path = new.path.required("path", 4096)?;
                match kind {
                    "repo" => What::Repo(self.repos.local(path).await?),
                    "folder" => What::Folder(self.repos.existing(path, true)?),
                    _ => What::Doc(self.repos.existing(path, false)?),
                }
            }
            "link" => {
                let url = new.url.required("url", 4096)?;
                if !self.repos.is_web(url) {
                    return Err(invalid("Enter an HTTP(S) URL"));
                }
                What::Link(url.to_owned())
            }
            _ => return Err(invalid("Unknown source kind")),
        };
        let mut tx = self.db.begin().await?;
        get(&mut tx, space).await?;
        let source = tx.new_source(space, &new.name, &what);
        save(&mut tx, space, &source).await?;
        tx.commit().await?;
        if let Some(made) = made {
            self.repos.keep(made);
        }
        self.node.notify();
        Ok(source)
    }

    pub async fn detach(&self, id: &str) -> Result<()> {
        let _paths = self.node.hold_paths().await;
        let mut tx = self.db.begin().await?;
        let source = tx.source(id).await?;
        let trees = tx.worktrees(id).await?;
        if trees.iter().any(|tree| live(&self.repos, tree)) {
            return Err(conflict("Source has an active worktree"));
        }
        for tree in trees {
            tx.delete_worktree(&tree.id).await?;
        }
        tx.delete_source(id).await?;
        let event = Event::<Raw<A>>::SourceDetached {
            space: source.space_id,
            id: id.to_owned(),
        };
        tx.publish(&event).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(())
    }

    pub async fn folders(&self, path: Option<String>) -> Result<DirListing> {
        self.repos.folders(path).await
    }

    pub async fn branches(&self, source: &str) -> Result<Snapshot<Branches>> {
        let (source, trees, head) = {
            let mut tx = self.db.read().await?;
            let head = tx.head().await?;
            let source = tx.source(source).await?;
            let trees = tx.worktrees(&source.id).await?;
            (source, trees, head)
        };
        if source.kind != "repo" {
            return Err(invalid("Source is not a Git repository"));
        }
        let current = self.repos.current_branch(&source.path).await?;
        let names = self.repos.branches(&source.path).await?;
        let checked_out = match self.repos.checked_out(&source.path).await {
            Ok(set) => set,
            Err(error) => {
                eprintln!("branches: failed to list git worktrees: {error}");
                HashSet::new()
            }
        };
        let mut reusable = vec![];
        for tree in &trees {
            if !tree.external && tree.active && self.repos.is_dir(&tree.path) {
                let now = self.repos.current_branch(&tree.path).await;
                reusable.push((now.unwrap_or_else(|_| tree.branch.clone()), tree));
            }
        }
        let items = names
            .into_iter()
            .map(|name| {
                let tree = reusable
                    .iter()
                    .find(|(branch, _)| *branch == name)
                    .map(|(_, tree)| tree);
                Branch {
                    current: name == current,
                    worktree_id: tree.map(|tree| tree.id.clone()),
                    checked_out_elsewhere: name != current
                        && tree.is_none()
                        && checked_out.contains(&name),
                    name,
                }
            })
            .collect();
        Ok(Snapshot {
            data: Branches { current, items },
            head,
        })
    }

    async fn in_use(&self, tx: &mut <A::Db as Database>::Tx, id: &str) -> Result<bool> {
        if self.shells.holds_worktree(id) || tx.goal_runs_on(id).await? {
            return Ok(true);
        }
        Ok(tx
            .sessions_in(id)
            .await?
            .iter()
            .any(|(session, in_history)| !in_history || self.node.is_busy(session)))
    }

    pub async fn remove_worktree(&self, id: &str) -> Result<()> {
        let _paths = self.node.hold_paths().await;
        let (tree, source) = {
            let mut tx = self.db.read().await?;
            let tree = tx.worktree(id).await?;
            if self.in_use(&mut tx, id).await? {
                return Err(conflict("This worktree is in use"));
            }
            let source = tx.source(&tree.source_id).await?;
            (tree, source)
        };
        self.remove_checkout(&tree, &source, false).await
    }

    /// Removes the worktree of a goal whose pull request is open, when nothing uses it.
    pub async fn cleanup_delivered(&self, id: &str, force: bool) -> Result<()> {
        let _paths = self.node.hold_paths().await;
        let (tree, source) = {
            let mut tx = self.db.read().await?;
            let Ok(tree) = tx.worktree(id).await else {
                return Ok(());
            };
            let Some(goal) = tree.goal_id.clone() else {
                return Ok(());
            };
            let candidate = tx.candidate(&goal).await?;
            if !candidate.opened
                || candidate.worktree_id.as_deref() != Some(id)
                || self.in_use(&mut tx, id).await?
            {
                return Ok(());
            }
            let source = tx.source(&tree.source_id).await?;
            (tree, source)
        };
        self.remove_checkout(&tree, &source, force).await
    }

    async fn remove_checkout(
        &self,
        tree: &Worktree,
        source: &Source<Raw<A>>,
        force: bool,
    ) -> Result<()> {
        if !tree.external {
            // Also when forced: nothing but this folder's HEAD keeps such commits.
            if self
                .repos
                .holds_loose_commits(&source.path, &tree.path)
                .await?
            {
                return Err(conflict("This worktree has commits that are on no branch"));
            }
            self.repos
                .remove_worktree(&source.path, &tree.path, force)
                .await?;
            if tree.created_branch
                && tree.branch.starts_with("legos/ses_")
                && !tree.base_sha.is_empty()
                // The worktree may have moved on, and the branch be checked out elsewhere.
                && self
                    .repos
                    .checked_out(&source.path)
                    .await
                    .is_ok_and(|busy| !busy.contains(&tree.branch))
            {
                self.repos
                    .drop_branch(&source.path, &tree.branch, &tree.base_sha)
                    .await;
            }
        }
        let mut tx = self.db.begin().await?;
        tx.delete_worktree(&tree.id).await?;
        let event = Event::<Raw<A>>::WorktreeRemoved {
            space: source.space_id.clone(),
            id: tree.id.clone(),
        };
        tx.publish(&event).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(())
    }

    /// A worktree that can be read, with the commit of its goal when `candidate` asks for it.
    async fn open_tree(
        &self,
        id: &str,
        candidate: Option<&str>,
    ) -> Result<(Worktree, Option<String>, i64)> {
        let (tree, sha, head) = {
            let mut tx = self.db.read().await?;
            let head = tx.head().await?;
            let tree = tx.worktree(id).await?;
            let sha = match candidate {
                None | Some("false") => None,
                Some("true") => {
                    let goal = tree
                        .goal_id
                        .as_deref()
                        .ok_or_else(|| conflict("This worktree has no goal candidate"))?;
                    let found = tx.candidate(goal).await?;
                    if found.worktree_id.as_deref() != Some(id) {
                        return Err(conflict("This worktree is no longer the goal candidate"));
                    }
                    let sha = found.sha.filter(|sha| !sha.is_empty()).ok_or_else(|| {
                        conflict("The goal candidate has no committed changes yet")
                    })?;
                    Some(sha)
                }
                _ => return Err(invalid("candidate must be true or false")),
            };
            (tree, sha, head)
        };
        if !tree.active || !Path::new(&tree.path).is_absolute() {
            return Err(unavailable());
        }
        self.repos.check_top(&tree.path).await?;
        Ok((tree, sha, head))
    }

    pub async fn files(&self, id: &str, path: &str, filter: &str) -> Result<Snapshot<Vec<Entry>>> {
        let (tree, _, head) = self.open_tree(id, None).await?;
        inside(path, true)?;
        let data = self.repos.list(&tree.path, path, filter).await?;
        Ok(Snapshot { data, head })
    }

    /// The text of a file and its extension.
    pub async fn file(&self, id: &str, path: &str) -> Result<Snapshot<(String, String)>> {
        let (tree, _, head) = self.open_tree(id, None).await?;
        inside(path, false)?;
        let data = self.repos.read(&tree.path, path).await?;
        Ok(Snapshot { data, head })
    }

    /// With a session, since that session started; a goal candidate has a base of its own.
    pub async fn diff(
        &self,
        id: &str,
        candidate: Option<&str>,
        session: Option<&str>,
    ) -> Result<Snapshot<Diff>> {
        let (tree, sha, head) = self.open_tree(id, candidate).await?;
        if let (Some(session), None) = (session, &sha) {
            let (folder, start) = self.db.read().await?.session_start(session).await?;
            if folder != tree.path {
                let words = "This session works in another folder";
                return Err(Error::new(Kind::OutsideSpace, words));
            }
            if let Some(start) = start {
                let base = self.repos.common_commit(&tree.path, &start).await;
                let base = base.as_deref().unwrap_or("HEAD");
                let data = self.repos.diff(&tree.path, base, None, None).await?;
                return Ok(Snapshot { data, head });
            }
        }
        let switched = (tree.external && sha.is_none()).then_some(tree.branch.as_str());
        let data = self
            .repos
            .diff(&tree.path, &tree.base_sha, sha.as_deref(), switched)
            .await?;
        Ok(Snapshot { data, head })
    }
}

fn inside(path: &str, root_allowed: bool) -> Result<()> {
    if (root_allowed && path.is_empty()) || valid_path(path) {
        Ok(())
    } else {
        Err(Error::new(
            Kind::Validation,
            "Choose a relative path inside this worktree",
        ))
    }
}

/// Longer than any path a disk holds.
pub fn repo_path_fits(path: &str) -> bool {
    path.chars().count() <= 4096
}

/// A repository found on disk is named after its folder.
pub fn name_of(path: &str) -> String {
    Path::new(path).file_name().map_or_else(
        || "repo".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// What a drafted space answers for a `repo_path` it cannot use.
pub fn invalid_repo() -> domain::Error {
    domain::Error::new(
        domain::Kind::InvalidRepo,
        "repo_path must be an existing folder inside a git repository",
    )
}

#[cfg(test)]
mod repo_path_tests {
    use super::*;

    #[test]
    fn a_repository_path_is_bounded_and_names_the_repository() {
        assert!(repo_path_fits(&"a".repeat(4096)));
        assert!(!repo_path_fits(&"a".repeat(4097)));
        assert_eq!(name_of("/work/legos"), "legos");
        assert_eq!(name_of("/"), "repo");
    }
}
