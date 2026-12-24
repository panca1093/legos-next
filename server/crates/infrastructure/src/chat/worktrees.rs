//! The git worktree a new session runs in.

use std::collections::HashSet;
use std::future::Future;
use std::path::{Path, PathBuf};

use domain::chat::{PreparedWorktree, Repo, Worktree, WorktreeAsk};
use domain::{Error, Kind, Result};

use crate::db::{internal, new_id};

/// Git of the repositories, which `spaces` runs.
pub trait Git: Send + Sync {
    fn git(&self, repo: &Path, args: &[&str]) -> impl Future<Output = Result<String>> + Send;
    /// Branches checked out in a worktree that is still there.
    fn live_branches(&self, porcelain: &str) -> HashSet<String>;
    fn prunable(&self, porcelain: &str, branch: &str) -> Vec<PathBuf>;
    fn remove_stale(&self, repo: &Path, worktree: &Path) -> impl Future<Output = ()> + Send;
}

/// The worktrees of new sessions.
pub struct Worktrees<G> {
    pub forge: G,
    /// Studio's folder, where the worktrees it makes are put.
    pub data: PathBuf,
}

impl<G: Git> application::chat::ports::Git for Worktrees<G> {
    async fn prepare(
        &self,
        repo: &Repo,
        ask: &WorktreeAsk,
        session: &str,
        mode: &str,
    ) -> Result<PreparedWorktree> {
        prepare_worktree(&self.forge, &self.data, repo, ask, session, mode).await
    }

    async fn discard(&self, repo: &Repo, prepared: &PreparedWorktree) {
        discard_worktree(&self.forge, Some(repo), Some(prepared)).await
    }
}

fn required_text<'a>(value: Option<&'a str>, key: &str, max: usize) -> Result<&'a str> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty() && v.chars().count() <= max)
        .ok_or_else(|| {
            Error::new(
                Kind::Validation,
                format!("{key} must contain 1–{max} characters"),
            )
        })
}

fn conflict(detail: impl Into<String>) -> Error {
    Error::new(Kind::InvalidTransition, detail)
}

pub async fn prepare_worktree(
    forge: &impl Git,
    data: &Path,
    source: &Repo,
    input: &WorktreeAsk,
    session: &str,
    mode: &str,
) -> Result<PreparedWorktree> {
    if mode == "reuse" {
        return Ok(PreparedWorktree::Reuse(
            required_text(input.worktree_id.as_deref(), "worktree_id", 64)?.to_owned(),
        ));
    }
    let repo = source.path.as_str();
    let repo_path = Path::new(repo);
    let id = new_id("wt");
    let external = mode == "checkout";
    let existing = mode == "existing";
    let branch = if external || existing {
        let branch = required_text(input.branch.as_deref(), "branch", 255)?.to_owned();
        if existing {
            forge
                .git(repo_path, &["check-ref-format", "--branch", &branch])
                .await?;
            let reference = format!("refs/heads/{branch}");
            if forge
                .git(
                    repo_path,
                    &[
                        "rev-parse",
                        "--verify",
                        "--quiet",
                        "--end-of-options",
                        &reference,
                    ],
                )
                .await
                .is_err()
            {
                return Err(Error::new(
                    Kind::NotFound,
                    format!("Branch {branch} does not exist locally"),
                ));
            }
            let trees = forge
                .git(repo_path, &["worktree", "list", "--porcelain"])
                .await?;
            if forge.live_branches(&trees).contains(&branch) {
                return Err(conflict(format!(
                    "Branch {branch} is already checked out in another worktree"
                )));
            }
            let prunable = forge.prunable(&trees, &branch);
            if !prunable.is_empty() {
                let studio_root = data.join("worktrees");
                let canonical_root = studio_root.canonicalize().unwrap_or(studio_root);
                if prunable.iter().all(|p| p.starts_with(&canonical_root)) {
                    for p in &prunable {
                        forge.remove_stale(repo_path, p).await;
                    }
                } else {
                    return Err(conflict(format!(
                        "Branch {branch} is registered in another worktree whose folder is unavailable"
                    )));
                }
            }
        } else if forge.git(repo_path, &["branch", "--show-current"]).await? != branch {
            return Err(conflict("Switch to the requested branch first"));
        }
        branch
    } else {
        let branch = input
            .branch
            .clone()
            .unwrap_or_else(|| format!("legos/{session}"));
        forge
            .git(repo_path, &["check-ref-format", "--branch", &branch])
            .await?;
        branch
    };
    let (base, path) = if external {
        (
            forge.git(repo_path, &["rev-parse", "HEAD"]).await?,
            repo.to_owned(),
        )
    } else {
        let base = if existing {
            branch.as_str()
        } else {
            input.from_branch.as_deref().unwrap_or(&source.base_branch)
        };
        let reference = if base.is_empty() {
            "HEAD".to_owned()
        } else {
            format!("refs/heads/{base}")
        };
        let sha = forge
            .git(
                repo_path,
                &[
                    "rev-parse",
                    "--verify",
                    "--end-of-options",
                    &format!("{reference}^{{commit}}"),
                ],
            )
            .await?;
        let parent = data.join("worktrees");
        tokio::fs::create_dir_all(&parent).await.map_err(internal)?;
        (sha, parent.join(&id).to_string_lossy().into_owned())
    };
    let tree = Worktree {
        id,
        source_id: source.id.clone(),
        kind: "session".into(),
        session_id: session.into(),
        branch: branch.clone(),
        path: path.clone(),
        external,
        created_branch: !external && !existing,
        state: "active".into(),
        base_sha: base.clone(),
        changed_files: 0,
    };
    if external {
        return Ok(PreparedWorktree::Checkout(tree));
    }
    let add: Vec<&str> = if existing {
        vec!["worktree", "add", "--", &path, &branch]
    } else {
        vec!["worktree", "add", "-b", &branch, "--", &path, &base]
    };
    if let Err(error) = forge.git(repo_path, &add).await {
        if Path::new(&path).is_dir() {
            remove_new_worktree(forge, repo_path, &tree, !existing).await;
        }
        return Err(error);
    }
    Ok(if existing {
        PreparedWorktree::Existing(tree)
    } else {
        PreparedWorktree::Branch(tree)
    })
}

/// Undoes `prepare_worktree` when the session was not committed.
pub async fn discard_worktree(
    forge: &impl Git,
    source: Option<&Repo>,
    prepared: Option<&PreparedWorktree>,
) {
    if let Some(source) = source
        && let Some(PreparedWorktree::Branch(tree) | PreparedWorktree::Existing(tree)) = prepared
    {
        let created = matches!(prepared, Some(PreparedWorktree::Branch(_)));
        remove_new_worktree(forge, Path::new(&source.path), tree, created).await;
    }
}

pub async fn remove_new_worktree(
    forge: &impl Git,
    repo: &Path,
    tree: &Worktree,
    delete_branch: bool,
) {
    if forge
        .git(repo, &["worktree", "remove", "--", &tree.path])
        .await
        .is_ok()
        && delete_branch
    {
        let reference = format!("refs/heads/{}", tree.branch);
        let _ = forge
            .git(repo, &["update-ref", "-d", &reference, &tree.base_sha])
            .await;
    }
}
