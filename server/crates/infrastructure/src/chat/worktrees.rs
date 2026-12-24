//! The git worktree a new session runs in.

use std::collections::HashSet;
use std::future::Future;
use std::path::{Path, PathBuf};

use domain::{Error, Kind, Result};
use serde_json::{Value, json};

use super::{field, required};
use crate::db::{internal, new_id};

/// Git of the repositories, which `spaces` runs.
pub trait Git: Send + Sync {
    fn git(&self, repo: &Path, args: &[&str]) -> impl Future<Output = Result<String>> + Send;
    /// Branches checked out in a worktree that is still there.
    fn live_branches(&self, porcelain: &str) -> HashSet<String>;
    fn prunable(&self, porcelain: &str, branch: &str) -> Vec<PathBuf>;
    fn remove_stale(&self, repo: &Path, worktree: &Path) -> impl Future<Output = ()> + Send;
}

fn conflict(detail: impl Into<String>) -> Error {
    Error::new(Kind::InvalidTransition, detail)
}

pub enum PreparedWorktree {
    Reuse(String),
    Checkout(Value),
    Branch(Value),
    Existing(Value),
}

pub async fn prepare_worktree(
    forge: &impl Git,
    data: &Path,
    source: &Value,
    input: &Value,
    session: &str,
    mode: &str,
) -> Result<PreparedWorktree> {
    if mode == "reuse" {
        return Ok(PreparedWorktree::Reuse(
            required(input, "worktree_id", 64)?.to_owned(),
        ));
    }
    let repo = field(source, "path");
    let repo_path = Path::new(repo);
    let id = new_id("wt");
    let external = mode == "checkout";
    let existing = mode == "existing";
    let branch = if external || existing {
        let branch = required(input, "branch", 255)?.to_owned();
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
        let branch = input["branch"]
            .as_str()
            .map(str::to_owned)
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
            input["from_branch"]
                .as_str()
                .unwrap_or_else(|| field(source, "base_branch"))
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
    let tree = json!({"id":id,"source_id":source["id"],"kind":"session","session_id":session,"branch":branch,
        "path":path,"external":external,"created_branch":!external && !existing,"state":"active","base_sha":base,"changed_files":0});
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
    source: Option<&Value>,
    prepared: Option<&PreparedWorktree>,
) {
    if let Some(source) = source
        && let Some(PreparedWorktree::Branch(tree) | PreparedWorktree::Existing(tree)) = prepared
    {
        let created = matches!(prepared, Some(PreparedWorktree::Branch(_)));
        remove_new_worktree(forge, Path::new(field(source, "path")), tree, created).await;
    }
}

pub async fn remove_new_worktree(forge: &impl Git, repo: &Path, tree: &Value, delete_branch: bool) {
    if forge
        .git(repo, &["worktree", "remove", "--", field(tree, "path")])
        .await
        .is_ok()
        && delete_branch
    {
        let reference = format!("refs/heads/{}", field(tree, "branch"));
        let _ = forge
            .git(
                repo,
                &["update-ref", "-d", &reference, field(tree, "base_sha")],
            )
            .await;
    }
}
