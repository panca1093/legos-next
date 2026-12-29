//! What the use cases ask of git and the folders of this machine.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use application::spaces::ports::Repos;
use domain::spaces::{Diff, DirListing, Entry, Repo};
use domain::{Error, Kind, Result};

use super::{files, git};

/// Studio's own folder, below which its repositories and worktrees are.
pub struct Folders(pub PathBuf);

fn invalid(detail: &str) -> Error {
    Error::new(Kind::Validation, detail)
}

impl Repos for Folders {
    type Made = git::DirCleanup;

    fn check_address(&self, url: &str) -> Result<()> {
        git::validate_clone_url(url)
    }

    fn redact(&self, url: &str) -> String {
        git::redact_url(url)
    }

    fn is_web(&self, url: &str) -> bool {
        url::Url::parse(url).is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
    }

    fn existing(&self, path: &str, folder: bool) -> Result<String> {
        let path = git::expand_home_path(path)?
            .canonicalize()
            .map_err(|_| invalid("Source path does not exist"))?;
        if (folder && !path.is_dir()) || (!folder && !path.is_file()) {
            return Err(invalid("The source path has the wrong file type"));
        }
        Ok(path.to_string_lossy().into_owned())
    }

    fn terminal_dir(&self, path: &str, studio: Option<&str>) -> Result<String> {
        let unavailable = || {
            Error::new(
                Kind::OutsideSpace,
                "The terminal directory is no longer available",
            )
        };
        let path = Path::new(path);
        let cwd = path.canonicalize().map_err(|_| unavailable())?;
        let expected = match studio {
            Some(id) => self
                .0
                .canonicalize()
                .map_err(|_| Error::internal())?
                .join("worktrees")
                .join(id),
            None => path.to_owned(),
        };
        if !path.is_absolute() || cwd != expected || !cwd.is_dir() {
            return Err(unavailable());
        }
        Ok(cwd.to_string_lossy().into_owned())
    }

    async fn local(&self, path: &str) -> Result<Repo> {
        git::local_repo(path).await
    }

    async fn destination(&self, path: &str, name: &str) -> Result<String> {
        let dest = git::new_repo_dest(&self.0, path, name).await?;
        Ok(dest.to_string_lossy().into_owned())
    }

    async fn clone_to(&self, url: &str, to: &str) -> Result<Self::Made> {
        git::clone_new(url, Path::new(to)).await?;
        Ok(git::DirCleanup::new(to.into()))
    }

    async fn create(&self, to: &str, name: &str, branch: &str) -> Result<Self::Made> {
        git::create_new_repo(Path::new(to), name, branch).await?;
        Ok(git::DirCleanup::new(to.into()))
    }

    async fn made_at(&self, to: &str, missing: &str) -> Result<(String, String)> {
        let path = Path::new(to).canonicalize().map_err(|_| invalid(missing))?;
        let branch = git::detect_base_branch(&path).await;
        Ok((path.to_string_lossy().into_owned(), branch))
    }

    fn keep(&self, mut made: Self::Made) {
        made.disarm();
    }

    fn is_dir(&self, path: &str) -> bool {
        Path::new(path).is_dir()
    }

    async fn current_branch(&self, repo: &str) -> Result<String> {
        git::git(Path::new(repo), &["branch", "--show-current"]).await
    }

    async fn branches(&self, repo: &str) -> Result<Vec<String>> {
        let args = ["for-each-ref", "--format=%(refname:short)", "refs/heads"];
        let refs = git::git(Path::new(repo), &args).await?;
        Ok(refs.lines().map(str::to_owned).collect())
    }

    async fn checked_out(&self, repo: &str) -> Result<HashSet<String>> {
        git::checked_out_branches(Path::new(repo)).await
    }

    async fn remove_worktree(&self, repo: &str, path: &str, force: bool) -> Result<()> {
        let repo = Path::new(repo);
        if Path::new(path).is_dir() {
            let mut args = vec!["worktree", "remove"];
            if force {
                args.push("--force");
            }
            args.extend(["--", path]);
            git::git(repo, &args).await?;
        } else {
            git::remove_stale_studio_worktree_entry(repo, Path::new(path)).await;
        }
        Ok(())
    }

    async fn holds_loose_commits(&self, repo: &str, path: &str) -> Result<bool> {
        git::holds_loose_commits(Path::new(repo), Path::new(path)).await
    }

    async fn drop_branch(&self, repo: &str, branch: &str, at: &str) {
        let reference = format!("refs/heads/{branch}");
        let args = ["update-ref", "-d", &reference, at];
        let _ = git::git(Path::new(repo), &args).await;
    }

    async fn check_top(&self, dir: &str) -> Result<()> {
        files::check_top(Path::new(dir)).await
    }

    async fn list(&self, dir: &str, path: &str, filter: &str) -> Result<Vec<Entry>> {
        files::list(Path::new(dir), path, filter).await
    }

    async fn read(&self, dir: &str, path: &str) -> Result<(String, String)> {
        files::read(Path::new(dir), path).await
    }

    async fn branch_at(&self, dir: &str, time: &str) -> Result<String> {
        let (dir, before) = (Path::new(dir), format!("--before={time}"));
        // The first parents only: a merge brings commits that this branch did not have then.
        let args = ["rev-list", "-1", "--first-parent", &before, "HEAD"];
        let commit = git::git(dir, &args).await?;
        if !commit.is_empty() {
            return Ok(commit);
        }
        git::git(dir, &["hash-object", "-t", "tree", "/dev/null"]).await
    }

    async fn diff(
        &self,
        dir: &str,
        base: &str,
        candidate: Option<&str>,
        branch: Option<&str>,
    ) -> Result<Diff> {
        files::diff(Path::new(dir), base, candidate, branch).await
    }

    async fn folders(&self, path: Option<String>) -> Result<DirListing> {
        git::list_dirs(path).await
    }
}
