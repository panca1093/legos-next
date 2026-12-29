//! Git as sources use it: clone, create, look at a repo, and the worktrees of it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use domain::spaces::{DirListing, Folder, Repo};
use domain::{Error, Kind, Result};

use crate::exec;

fn invalid(detail: impl Into<String>) -> Error {
    Error::new(Kind::Validation, detail)
}

fn conflict(detail: impl Into<String>) -> Error {
    Error::new(Kind::InvalidTransition, detail)
}

const CLONE_TIMEOUT_SECS: u64 = 120;
const CLONE_MAX_BYTES: u64 = 1024 * 1024 * 1024; // 1 GiB

pub fn validate_clone_url(raw: &str) -> Result<()> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || trimmed.chars().any(char::is_whitespace)
        || trimmed.contains('\0')
    {
        return Err(invalid("Enter a valid Git SSH or HTTPS URL"));
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("ext::") || lower.contains("fd::") || lower.starts_with("file:") {
        return Err(invalid(
            "Only HTTPS, HTTP, SSH, and git:// repository URLs are allowed",
        ));
    }
    if let Ok(parsed) = url::Url::parse(trimmed) {
        if matches!(parsed.scheme(), "https" | "http" | "ssh" | "git") && parsed.has_host() {
            return Ok(());
        }
        return Err(invalid(
            "Only HTTPS, HTTP, SSH, and git:// repository URLs are allowed",
        ));
    }
    // SCP-style SSH syntax: [user@]host:owner/repo(.git)
    if let Some((host_part, path_part)) = trimmed.split_once(':') {
        let valid_host = !host_part.is_empty()
            && !host_part.contains('/')
            && !host_part.starts_with('-')
            && !path_part.is_empty()
            && !path_part.starts_with(':');
        if valid_host {
            return Ok(());
        }
    }
    Err(invalid("Enter a valid Git SSH or HTTPS URL"))
}

pub fn redact_url(raw: &str) -> String {
    if let Ok(mut parsed) = url::Url::parse(raw.trim())
        && (!parsed.username().is_empty() || parsed.password().is_some())
    {
        let _ = parsed.set_username("");
        let _ = parsed.set_password(None);
        return parsed.to_string();
    }
    raw.trim().to_owned()
}

pub fn redact_credentials(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find("://") {
        let scheme_end = pos + 3;
        out.push_str(&rest[..scheme_end]);
        rest = &rest[scheme_end..];
        let token_end = rest
            .find(|c: char| c.is_whitespace() || matches!(c, '\'' | '"' | ')' | ']' | '>'))
            .unwrap_or(rest.len());
        let segment = &rest[..token_end];
        let slash = segment.find('/').unwrap_or(segment.len());
        if let Some(at) = segment[..slash].rfind('@') {
            out.push_str("[REDACTED]@");
            out.push_str(&segment[at + 1..]);
        } else {
            out.push_str(segment);
        }
        rest = &rest[token_end..];
    }
    out.push_str(rest);
    out
}

fn dir_size_bytes(path: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                stack.push(entry.path());
            } else {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

pub fn expand_home_path(raw: &str) -> Result<PathBuf> {
    let path = match raw.strip_prefix("~/") {
        Some(rest) => {
            PathBuf::from(std::env::var_os("HOME").ok_or_else(|| invalid("HOME is not set"))?)
                .join(rest)
        }
        None => PathBuf::from(raw),
    };
    if !path.is_absolute() {
        return Err(invalid("The source path must be absolute"));
    }
    Ok(path)
}

fn sanitize_repo_slug(name: &str) -> String {
    let slug: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let slug = slug.trim_matches(|c| c == '-' || c == '.');
    if slug.is_empty() {
        "repo".to_owned()
    } else {
        slug.to_owned()
    }
}

pub struct DirCleanup(Option<PathBuf>);

impl DirCleanup {
    pub fn new(path: PathBuf) -> Self {
        Self(Some(path))
    }
    pub fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for DirCleanup {
    fn drop(&mut self) {
        if let Some(dir) = self.0.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// What a clone writes into the repo: ssh signs in as the user of the address. Over HTTP the user may be a token.
fn address_to_keep(url: &str) -> String {
    ssh_without_password(url).unwrap_or_else(|| redact_url(url))
}

/// An ssh address without its password, which ssh never uses but prints.
pub fn ssh_without_password(url: &str) -> Option<String> {
    let mut parsed = url::Url::parse(url.trim()).ok()?;
    if parsed.scheme() != "ssh" {
        return None;
    }
    let _ = parsed.set_password(None);
    Some(parsed.to_string())
}

/// A clone within the time and size Studio allows.
pub async fn clone_new(url: &str, dest: &Path) -> Result<()> {
    guarded_git_clone(url, dest, CLONE_TIMEOUT_SECS, CLONE_MAX_BYTES).await
}

pub async fn guarded_git_clone(
    url: &str,
    dest: &Path,
    timeout_secs: u64,
    max_bytes: u64,
) -> Result<()> {
    validate_clone_url(url)?;
    if dest.exists() {
        return Err(conflict("Destination path already exists"));
    }
    let mut cleanup = DirCleanup::new(dest.to_path_buf());
    // The clone may sign in with a token.
    let mut cmd = crate::process::with_tokens("git");
    cmd.args([
        "-c",
        "protocol.ext.allow=never",
        "-c",
        "protocol.file.allow=never",
        "-c",
        "protocol.https.allow=always",
        "-c",
        "protocol.http.allow=always",
        "-c",
        "protocol.ssh.allow=always",
        "-c",
        "protocol.git.allow=always",
        "clone",
        "--no-recurse-submodules",
        "--",
        url,
    ])
    .arg(dest)
    .env("GIT_TERMINAL_PROMPT", "0")
    .env("GIT_ASKPASS", "")
    .stdin(std::process::Stdio::null())
    .stdout(std::process::Stdio::null())
    .stderr(std::process::Stdio::piped())
    .kill_on_drop(true);
    if std::env::var_os("GIT_SSH_COMMAND").is_none() {
        cmd.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
    }
    let mut child = cmd
        .spawn()
        .map_err(|err| invalid(format!("Failed to start git clone: {err}")))?;
    let mut stderr_pipe = child.stderr.take();
    let stderr_task = laravel::task::spawn(async move {
        let mut buf = Vec::new();
        if let Some(ref mut pipe) = stderr_pipe {
            use tokio::io::AsyncReadExt;
            let mut chunk = [0u8; 4096];
            while let Ok(n) = pipe.read(&mut chunk).await {
                if n == 0 {
                    break;
                }
                if buf.len() < 64 * 1024 {
                    let take = n.min(64 * 1024 - buf.len());
                    buf.extend_from_slice(&chunk[..take]);
                }
            }
        }
        String::from_utf8_lossy(&buf).into_owned()
    });
    let deadline = Instant::now() + std::time::Duration::from_secs(timeout_secs);
    let mut next_size_check = Instant::now() + std::time::Duration::from_secs(1);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => {
                let now = Instant::now();
                if now >= deadline {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    break Err(invalid("Git clone timed out"));
                }
                if now >= next_size_check {
                    next_size_check = now + std::time::Duration::from_secs(1);
                    let probe = dest.to_path_buf();
                    let size = tokio::task::spawn_blocking(move || {
                        if probe.exists() {
                            dir_size_bytes(&probe)
                        } else {
                            0
                        }
                    })
                    .await
                    .unwrap_or(0);
                    if size > max_bytes {
                        let _ = child.kill().await;
                        let _ = child.wait().await;
                        break Err(invalid("Repository exceeds the clone size limit"));
                    }
                }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            Err(err) => {
                let _ = child.kill().await;
                break Err(invalid(format!("Git clone failed: {err}")));
            }
        }
    };
    let raw_stderr = stderr_task.await.unwrap_or_default();
    let status = status?;
    if !status.success() {
        let clean = redact_credentials(raw_stderr.trim());
        return Err(invalid(if clean.is_empty() {
            "Git clone failed".to_owned()
        } else {
            clean
        }));
    }
    let probe = dest.to_path_buf();
    let final_size = tokio::task::spawn_blocking(move || dir_size_bytes(&probe))
        .await
        .unwrap_or(0);
    if final_size > max_bytes {
        return Err(invalid("Repository exceeds the clone size limit"));
    }
    let clean_url = address_to_keep(url);
    if clean_url != url.trim() {
        let _ = git(dest, &["remote", "set-url", "origin", &clean_url]).await;
    }
    cleanup.disarm();
    Ok(())
}

pub async fn create_new_repo(dest: &Path, name: &str, branch: &str) -> Result<()> {
    if dest.exists() {
        return Err(conflict("Destination path already exists"));
    }
    let mut cleanup = DirCleanup::new(dest.to_path_buf());
    tokio::fs::create_dir_all(dest)
        .await
        .map_err(|_| invalid("Cannot create repository directory"))?;
    git(dest, &["init", "-b", branch]).await?;
    tokio::fs::write(dest.join("README.md"), format!("# {name}\n"))
        .await
        .map_err(|_| Error::internal())?;
    git(dest, &["add", "README.md"]).await?;
    git(
        dest,
        &[
            "-c",
            "user.name=Legos Studio",
            "-c",
            "user.email=studio@legos.local",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--no-verify",
            "-m",
            "Initial commit",
        ],
    )
    .await?;
    cleanup.disarm();
    Ok(())
}

pub async fn detect_base_branch(repo: &Path) -> String {
    if let Ok(branch) = git(repo, &["branch", "--show-current"]).await
        && !branch.is_empty()
    {
        return branch;
    }
    if let Ok(branch) = git(repo, &["symbolic-ref", "--short", "HEAD"]).await
        && !branch.is_empty()
    {
        return branch;
    }
    "main".to_owned()
}

/// Name and reference of the stored base branch, else of the default branch of `origin`, else of what is checked out.
pub async fn live_base(repo: &Path, stored: &str) -> Result<(String, String)> {
    if !stored.is_empty() {
        let origin = ["symbolic-ref", "--short", "refs/remotes/origin/HEAD"];
        let default = git(repo, &origin).await.unwrap_or_default();
        let default = default.trim_start_matches("origin/");
        for (name, reference) in [
            (stored, format!("refs/heads/{stored}")),
            (default, format!("refs/heads/{default}")),
            (default, format!("refs/remotes/origin/{default}")),
        ] {
            let found = git(repo, &["show-ref", "--verify", &reference]).await;
            if found.is_ok() {
                return Ok((name.to_owned(), reference));
            }
        }
    }
    let current = git(repo, &["branch", "--show-current"]).await?;
    Ok((current, "HEAD".to_owned()))
}

/// Where the checked-out branch left the default branch, as a pull request would see it.
pub async fn branch_point(dir: &Path) -> Result<String> {
    let mut default = "HEAD";
    for reference in [
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/main",
        "refs/remotes/origin/master",
        "refs/heads/main",
        "refs/heads/master",
    ] {
        let commit = format!("{reference}^{{commit}}");
        let found = git(dir, &["rev-parse", "--verify", "--quiet", &commit]).await;
        if found.is_ok() {
            default = reference;
            break;
        }
    }
    let point = exec::run("git", &["merge-base", default, "HEAD"], dir, 20, false).await;
    if point.ok {
        return Ok(String::from_utf8_lossy(&point.stdout).trim().to_owned());
    }
    // Without a common commit all of it is new: compare with an empty tree.
    git(dir, &["hash-object", "-t", "tree", "/dev/null"]).await
}

/// Path, base branch and redacted origin of the git repo that contains `path`.
pub async fn local_repo(raw: &str) -> Result<Repo> {
    let path = expand_home_path(raw)?
        .canonicalize()
        .map_err(|_| invalid("Source path does not exist"))?;
    let top = PathBuf::from(git(&path, &["rev-parse", "--show-toplevel"]).await?);
    let remote = git(&top, &["remote", "get-url", "origin"]).await.ok();
    Ok(Repo {
        base_branch: detect_base_branch(&top).await,
        remote_url: remote.map(|url| redact_url(&url)),
        path: top.to_string_lossy().into_owned(),
    })
}

pub async fn git(path: &Path, args: &[&str]) -> Result<String> {
    git_for(path, args, 20).await
}

pub async fn common_dir(repo: &Path) -> Option<PathBuf> {
    let args = ["rev-parse", "--git-common-dir"];
    let out = exec::run("git", &args, repo, 20, false).await;
    out.ok
        .then(|| repo.join(String::from_utf8_lossy(&out.stdout).trim()))
}

/// Git reads every `.git/worktrees` entry without a lock and fails on one another process is still writing.
pub async fn lock_worktrees(common_dir: PathBuf) -> tokio::sync::OwnedMutexGuard<()> {
    static REPOS: Mutex<Option<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>> = Mutex::new(None);
    let repo = REPOS
        .lock()
        .unwrap()
        .get_or_insert_default()
        .entry(common_dir)
        .or_default()
        .clone();
    repo.lock_owned().await
}

pub async fn git_for(path: &Path, args: &[&str], seconds: u64) -> Result<String> {
    let run = || exec::git_local(args, path, seconds);
    // Reading the list joins the queue only after it met a half-written entry, so it never waits for a checkout.
    let listed = match args {
        ["worktree", "list", ..] => Some(run().await).filter(|out| out.ok),
        _ => None,
    };
    let out = if let Some(out) = listed {
        out
    } else {
        let _worktrees = match args.first() {
            Some(&"worktree") => match common_dir(path).await {
                Some(common) => Some(lock_worktrees(common).await),
                None => None,
            },
            _ => None,
        };
        run().await
    };
    if !out.ok {
        return Err(invalid(out.stderr.trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// Whether the folder of a worktree is still there. A checkout of the owner is never judged.
pub fn worktree_live(external: bool, path: &str) -> bool {
    external || Path::new(path).is_dir()
}

pub async fn checked_out_branches(path: &Path) -> Result<std::collections::HashSet<String>> {
    let trees = git(path, &["worktree", "list", "--porcelain"]).await?;
    Ok(parse_live_worktree_branches(&trees))
}

/// Parses `git worktree list --porcelain` and returns branches checked out in non-prunable worktrees.
pub fn parse_live_worktree_branches(porcelain: &str) -> std::collections::HashSet<String> {
    let mut branches = std::collections::HashSet::new();
    for stanza in porcelain.split("\n\n") {
        let mut branch = None;
        let mut prunable = false;
        let mut dir_missing = false;
        for line in stanza.lines() {
            if let Some(wt_path) = line.strip_prefix("worktree ") {
                if !Path::new(wt_path).is_dir() {
                    dir_missing = true;
                }
            } else if let Some(name) = line.strip_prefix("branch refs/heads/") {
                branch = Some(name);
            } else if line == "prunable" || line.starts_with("prunable ") {
                prunable = true;
            }
        }
        if !prunable
            && !dir_missing
            && let Some(name) = branch
        {
            branches.insert(name.to_owned());
        }
    }
    branches
}

/// Returns paths of prunable/missing worktree registrations for `branch` from porcelain output.
pub fn prunable_worktree_paths(porcelain: &str, branch: &str) -> Vec<PathBuf> {
    let reference = format!("branch refs/heads/{branch}");
    let mut paths = Vec::new();
    for stanza in porcelain.split("\n\n") {
        let mut wt_path = None;
        let mut matches_branch = false;
        let mut prunable = false;
        for line in stanza.lines() {
            if let Some(p) = line.strip_prefix("worktree ") {
                wt_path = Some(PathBuf::from(p));
            } else if line == reference {
                matches_branch = true;
            } else if line == "prunable" || line.starts_with("prunable ") {
                prunable = true;
            }
        }
        if matches_branch
            && let Some(p) = wt_path
            && (prunable || !p.is_dir())
        {
            paths.push(p);
        }
    }
    paths
}

/// A folder that is gone still has its HEAD in what git remembers of it.
pub async fn holds_loose_commits(repo: &Path, path: &Path) -> Result<bool> {
    let (dir, head) = if path.is_dir() {
        (path, "HEAD".to_owned())
    } else if !repo.is_dir() {
        // Nothing is left to protect, and the record may go.
        return Ok(false);
    } else {
        let trees = git(repo, &["worktree", "list", "--porcelain"]).await?;
        // By name, because git spells the path with links resolved and the folder cannot be.
        let detached = trees.split("\n\n").find_map(|stanza| {
            let mut lines = stanza.lines();
            let listed = Path::new(lines.next()?.strip_prefix("worktree ")?);
            let head = lines.next()?.strip_prefix("HEAD ")?;
            (listed.file_name() == path.file_name() && lines.any(|line| line == "detached"))
                .then(|| head.to_owned())
        });
        match detached {
            Some(head) => (repo, head),
            None => return Ok(false),
        }
    };
    let args = [
        "rev-list",
        "-n",
        "1",
        &head,
        "--not",
        "--branches",
        "--remotes",
        "--tags",
    ];
    Ok(!git(dir, &args).await?.is_empty())
}

/// Removes only the single git worktree admin entry matching `wt_path` (never runs repo-wide prune).
pub async fn remove_stale_studio_worktree_entry(repo: &Path, wt_path: &Path) {
    let Some(common) = common_dir(repo).await else {
        return;
    };
    let admin_root = common.join("worktrees");
    let _worktrees = lock_worktrees(common).await;
    let Ok(mut entries) = tokio::fs::read_dir(&admin_root).await else {
        return;
    };
    let expected = wt_path.join(".git");
    while let Ok(Some(entry)) = entries.next_entry().await {
        let gitdir_file = entry.path().join("gitdir");
        if let Ok(raw) = tokio::fs::read_to_string(&gitdir_file).await {
            let recorded = PathBuf::from(raw.trim());
            if recorded == expected || recorded.parent() == Some(wt_path) {
                let _ = tokio::fs::remove_dir_all(entry.path()).await;
                break;
            }
        }
    }
}

/// Where a new or cloned repo goes: the path asked for, or a folder of Studio's own.
pub async fn new_repo_dest(data: &Path, raw: &str, name: &str) -> Result<PathBuf> {
    let raw = raw.trim();
    if !raw.is_empty() {
        if raw.chars().count() > 4096 {
            return Err(invalid("path is too long"));
        }
        let dest = expand_home_path(raw)?;
        if dest.exists() {
            return Err(conflict("Destination path already exists"));
        }
        if let Some(parent) = dest.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|_| invalid("Cannot create destination parent directory"))?;
        }
        return Ok(dest);
    }
    let root = data.join("repos");
    tokio::fs::create_dir_all(&root)
        .await
        .map_err(|_| Error::internal())?;
    let slug = sanitize_repo_slug(name);
    let candidate = root.join(&slug);
    if !candidate.exists() {
        return Ok(candidate);
    }
    Ok(root.join(format!("{slug}-{}", crate::db::new_id("r"))))
}

/// The folders inside a folder of this machine, for choosing a repository.
pub async fn list_dirs(query: Option<String>) -> Result<DirListing> {
    let home = PathBuf::from(std::env::var_os("HOME").ok_or_else(|| invalid("HOME is not set"))?);
    let path = match query.filter(|path| !path.trim().is_empty()) {
        None => home,
        Some(path) => match path.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None if path == "~" => home,
            None => PathBuf::from(path),
        },
    };
    if !path.is_absolute() {
        return Err(invalid("The path must be absolute"));
    }
    let path = path
        .canonicalize()
        .map_err(|_| invalid("Directory does not exist"))?;
    let mut entries = Vec::new();
    let mut read = tokio::fs::read_dir(&path)
        .await
        .map_err(|_| invalid("Directory cannot be read"))?;
    while let Ok(Some(entry)) = read.next_entry().await {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !entry.metadata().await.is_ok_and(|meta| meta.is_dir()) {
            continue;
        }
        let is_repo = entry.path().join(".git").exists();
        entries.push(Folder { name, is_repo });
    }
    entries.sort_by_key(|entry| entry.name.to_lowercase());
    Ok(DirListing {
        parent: path.parent().map(|p| p.to_string_lossy().into_owned()),
        is_repo: path.join(".git").exists(),
        path: path.to_string_lossy().into_owned(),
        entries,
    })
}

/// The object and text of a file as committed on a branch, if it is there and not larger than `max`.
pub async fn committed(
    cwd: &Path,
    branch: &str,
    path: &str,
    max: usize,
) -> Option<(String, String)> {
    let branch = format!("refs/heads/{branch}");
    let revision = git_for(cwd, &["rev-parse", "--verify", &branch], 2)
        .await
        .ok()?;
    let object = format!("{}:{path}", revision.trim());
    let size = git_for(cwd, &["cat-file", "-s", &object], 2).await.ok()?;
    if size.trim().parse::<usize>().ok()? > max {
        return None;
    }
    let content = git_for(cwd, &["show", &object], 2).await.ok()?;
    Some((object, content))
}

#[cfg(test)]
mod committed_tests {
    #[test]
    fn a_clone_keeps_the_ssh_user_and_no_password() {
        for (given, kept) in [
            ("ssh://git@host/o/r.git", "ssh://git@host/o/r.git"),
            ("ssh://git:secret@host/o/r.git", "ssh://git@host/o/r.git"),
            ("https://ghp_token@host/o/r.git", "https://host/o/r.git"),
            ("https://name:secret@host/o/r.git", "https://host/o/r.git"),
            ("git@host:o/r.git", "git@host:o/r.git"),
        ] {
            assert_eq!(super::address_to_keep(given), kept);
        }
    }

    use super::*;

    #[tokio::test]
    async fn a_committed_file_over_the_limit_proves_nothing() {
        let dir = std::env::temp_dir().join(crate::db::new_id("committed"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a"), "12345").unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["add", "a"],
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-qm",
                "a",
            ],
        ] {
            git(&dir, args).await.unwrap();
        }
        assert_eq!(committed(&dir, "main", "a", 5).await.unwrap().1, "12345");
        assert!(committed(&dir, "main", "a", 4).await.is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn a_deleted_folder_still_counts_the_commits_only_it_had() {
        let dir = tempfile::tempdir().unwrap();
        let (repo, tree) = (dir.path().join("repo"), dir.path().join("wt_gone"));
        std::fs::create_dir_all(&repo).unwrap();
        let path = tree.to_str().unwrap();
        let commit = [
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "a",
        ];
        git(&repo, &["init", "-q", "-b", "main"]).await.unwrap();
        git(&repo, &commit).await.unwrap();
        git(&repo, &["worktree", "add", "-q", "--detach", path])
            .await
            .unwrap();
        assert!(!holds_loose_commits(&repo, &tree).await.unwrap());
        git(&tree, &commit).await.unwrap();
        assert!(holds_loose_commits(&repo, &tree).await.unwrap());
        std::fs::remove_dir_all(&tree).unwrap();
        assert!(holds_loose_commits(&repo, &tree).await.unwrap());
        std::fs::remove_dir_all(&repo).unwrap();
        assert!(!holds_loose_commits(&repo, &tree).await.unwrap());
    }
}
