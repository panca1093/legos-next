//! What a goal does outside the program: its worktree and commits, delivery through `gh`, checks.

use std::path::{Path, PathBuf};

use domain::Result;
use serde_json::Value;

use crate::db::internal;
use crate::exec;
use crate::spaces::git::{git, live_base, ssh_without_password};
use crate::spaces::git::{redact_credentials, redact_url};

/// The name and the commit of the branch a goal starts from; an empty name means the checked out one.
pub async fn base(repo: &Path, branch: &str) -> Result<(String, String)> {
    let (name, from) = live_base(repo, branch).await?;
    let sha = git(
        repo,
        &["rev-parse", "--verify", &format!("{from}^{{commit}}")],
    )
    .await?;
    Ok((name, sha))
}

pub async fn add_worktree(repo: &Path, branch: &str, path: &str, sha: &str) -> Result<()> {
    git(repo, &["worktree", "add", "-b", branch, "--", path, sha]).await?;
    Ok(())
}

/// Commits all that changed, if anything did, and names the head.
pub async fn commit(tree: &Path, message: &str) -> Result<String> {
    git(tree, &["add", "-A"]).await?;
    if !git(tree, &["status", "--porcelain"]).await?.is_empty() {
        let identity = git(tree, &["config", "user.email"])
            .await
            .unwrap_or_default();
        let mut args = vec!["-c", "commit.gpgsign=false"];
        if identity.is_empty() {
            args.extend(["-c", "user.name=Legos", "-c", "user.email=legos@localhost"]);
        }
        args.extend(["commit", "--no-verify", "-m", message]);
        git(tree, &args).await?;
    }
    git(tree, &["rev-parse", "HEAD"]).await
}

/// The address of `origin`, when it is `remote` apart from the user it names.
pub async fn origin_behind(repo: &Path, remote: &str) -> Option<String> {
    let origin = git(repo, &["remote", "get-url", "origin"]).await.ok()?;
    (redact_url(&origin) == remote).then(|| ssh_without_password(&origin).unwrap_or(origin))
}

pub async fn origin_is(repo: &Path, remote: &str) -> bool {
    origin_behind(repo, remote).await.is_some()
}

pub async fn push(
    repo: &Path,
    remote: &str,
    sha: &str,
    branch: &str,
) -> std::result::Result<(), String> {
    let refspec = format!("{sha}:refs/heads/{branch}");
    let to = origin_behind(repo, remote).await;
    let args = ["push", to.as_deref().unwrap_or(remote), &refspec];
    match exec::text("git", &args, repo, 120, true).await {
        (true, _) => Ok(()),
        (false, output) => Err(format!("git push failed: {}", redact_credentials(&output))),
    }
}

fn pr_number(url: &str) -> Option<i64> {
    url.trim().rsplit('/').next()?.parse().ok()
}

/// The pull request of the branch: the open one, or a new one.
pub async fn pull_request(
    repo: &Path,
    remote: &str,
    branch: &str,
    base: &str,
    title: &str,
    body: &str,
) -> std::result::Result<(i64, String), String> {
    let view = ["pr", "view", branch, "-R", remote, "--json", "number,url"];
    let (found, shown) = exec::text("gh", &view, repo, 60, true).await;
    if found
        && let Ok(pr) = serde_json::from_str::<Value>(&shown)
        && let Some(number) = pr["number"].as_i64()
    {
        return Ok((number, pr["url"].as_str().unwrap_or_default().to_owned()));
    }
    let mut args = vec!["pr", "create", "-R", remote, "--head", branch];
    if !base.is_empty() {
        args.extend(["--base", base]);
    }
    args.extend(["--title", title, "--body", body]);
    let (created, output) = exec::text("gh", &args, repo, 60, true).await;
    let url = output.lines().last().unwrap_or_default().to_owned();
    match (created, pr_number(&url)) {
        (true, Some(number)) => Ok((number, url)),
        _ => Err(format!("gh pr create failed: {output}")),
    }
}

/// The status code a URL answers, as `curl` writes it.
pub async fn http_status(method: &str, url: &str) -> String {
    let args = [
        "-s",
        "-o",
        "/dev/null",
        "-m",
        "30",
        "-X",
        method,
        "-w",
        "%{http_code}",
        url,
    ];
    exec::text("curl", &args, Path::new("/"), 40, false).await.1
}

/// The command of a check: whether it passed, and the end of what it printed.
pub async fn shell(command: &str, tree: &Path, seconds: u64) -> (bool, String) {
    exec::check(command, tree, seconds).await
}

/// A worktree of `repo` under Studio's folder, on a new branch from `base`.
pub async fn add_tree(
    data: &Path,
    repo: &Path,
    base_branch: &str,
    branch: &str,
    id: &str,
) -> Result<(String, String, String)> {
    let (name, sha) = base(repo, base_branch).await?;
    let parent = data.join("worktrees");
    tokio::fs::create_dir_all(&parent).await.map_err(internal)?;
    clear_leftover(&parent, repo, branch).await;
    let path = parent.join(id).to_string_lossy().into_owned();
    add_worktree(repo, branch, &path, &sha).await?;
    Ok((path, name, sha))
}

/// Takes away what a server that died left of this very branch, when nothing is lost with it: no
/// commit of its own, and no worktree but one in `worktrees` without uncommitted files. What
/// stays makes git refuse the new branch.
async fn clear_leftover(worktrees: &Path, repo: &Path, branch: &str) {
    let full = format!("refs/heads/{branch}");
    let others = format!("--exclude={branch}");
    let own = [
        "rev-list",
        "-n",
        "1",
        &full,
        "--not",
        &others,
        "--branches",
        "--remotes",
        "--tags",
    ];
    // An error means that there is no such branch.
    if !git(repo, &own).await.is_ok_and(|commit| commit.is_empty()) {
        return;
    }
    let Ok(list) = git(repo, &["worktree", "list", "--porcelain"]).await else {
        return;
    };
    let checked_out = format!("branch {full}");
    let at = list.split("\n\n").find_map(|tree| {
        let path = tree.lines().next()?.strip_prefix("worktree ")?;
        let initializing = tree.lines().any(|line| line == "locked initializing");
        tree.lines()
            .any(|line| line == checked_out)
            .then_some((path, initializing))
    });
    if let Some((at, initializing)) = at {
        let ours = Path::new(at).parent().map(Path::canonicalize);
        if !matches!((ours, worktrees.canonicalize()), (Some(Ok(a)), Ok(b)) if a == b) {
            return;
        }
        if initializing {
            let path = Path::new(at);
            if !matches!(path.try_exists(), Ok(false))
                && !git(path, &["status", "--porcelain", "--ignored"])
                    .await
                    .is_ok_and(|s| s.is_empty())
            {
                return;
            }
        }
        if !remove_leftover(repo, at, initializing).await {
            return;
        }
    }
    let _ = git(repo, &["branch", "-D", "--", branch]).await;
}

async fn remove_leftover(repo: &Path, at: &str, initializing: bool) -> bool {
    if initializing && git(repo, &["worktree", "unlock", "--", at]).await.is_err() {
        return false;
    }
    // Without `--force`, git keeps a worktree with uncommitted files.
    let removed = git(repo, &["worktree", "remove", "--", at]).await.is_ok();
    if initializing && !removed {
        let _ = git(
            repo,
            &["worktree", "lock", "--reason", "initializing", "--", at],
        )
        .await;
    }
    removed
}

/// The folder of an issue that works on no repository.
pub async fn scratch(data: &Path, issue: &str) -> Result<PathBuf> {
    let dir = data.join("scratch").join(issue);
    tokio::fs::create_dir_all(&dir).await.map_err(internal)?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_left_over_goal_branch_is_replaced_only_when_nothing_is_lost() {
        let dir = tempfile::tempdir().unwrap();
        let (repo, data) = (dir.path().join("repo"), dir.path().join("data"));
        let trees = data.join("worktrees");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::create_dir_all(&trees).unwrap();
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
            "kept",
        ];
        git(&repo, &["init", "-q", "-b", "main"]).await.unwrap();
        git(&repo, &commit).await.unwrap();
        for (n, (left, replaced)) in [
            ("a branch alone", true),
            ("a clean worktree", true),
            ("manual lock", false),
            ("dirty initialization", false),
            ("locked initialization", true),
            ("missing initialization", true),
            ("a worktree whose folder is gone", true),
            ("an uncommitted file", false),
            ("a commit", false),
            ("a worktree outside Studio's folder", false),
        ]
        .into_iter()
        .enumerate()
        {
            let branch = format!("goal/{n}");
            let at = match left {
                "a worktree outside Studio's folder" => dir.path().join("mine"),
                _ => trees.join(format!("wt_old{n}")),
            };
            let folder = at.to_str().unwrap();
            if left == "a branch alone" {
                git(&repo, &["branch", &branch]).await.unwrap();
            } else {
                add_worktree(&repo, &branch, folder, "main").await.unwrap();
            }
            if left.contains("initialization") || left == "manual lock" {
                let reason = if left == "manual lock" {
                    "keep"
                } else {
                    "initializing"
                };
                git(&repo, &["worktree", "lock", "--reason", reason, folder])
                    .await
                    .unwrap();
            }
            match left {
                "a worktree whose folder is gone" | "missing initialization" => {
                    std::fs::remove_dir_all(&at).unwrap()
                }
                "an uncommitted file" | "dirty initialization" => {
                    std::fs::write(at.join("work"), "mine").unwrap()
                }
                "a commit" => drop(git(&at, &commit).await.unwrap()),
                _ => (),
            }
            let tip = git(&repo, &["rev-parse", &branch]).await.unwrap();
            let new = add_tree(&data, &repo, "main", &branch, &format!("wt_new{n}")).await;
            assert_eq!(new.is_ok(), replaced, "{left}: {new:?}");
            if !replaced {
                let after = git(&repo, &["rev-parse", &branch]).await.unwrap();
                assert_eq!(after, tip, "{left}");
                assert!(at.exists(), "{left}");
                if matches!(left, "manual lock" | "dirty initialization") {
                    git(&repo, &["worktree", "unlock", folder])
                        .await
                        .expect("lock preserved");
                }
            }
        }
    }

    #[test]
    fn pull_request_number_comes_from_the_url() {
        assert_eq!(pr_number("https://github.com/acme/api/pull/42\n"), Some(42));
        assert_eq!(pr_number("created"), None);
    }

    #[tokio::test]
    async fn a_goal_branches_commits_and_pushes() {
        let dir = tempfile::tempdir().unwrap();
        let (repo, bare, tree) = (
            dir.path().join("repo"),
            dir.path().join("bare.git"),
            dir.path().join("tree"),
        );
        std::fs::create_dir_all(&repo).unwrap();
        let remote = bare.to_str().unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &[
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
                "first",
            ],
            &["init", "-q", "--bare", remote],
            &["remote", "add", "origin", remote],
        ] {
            git(&repo, args).await.unwrap();
        }

        let (name, sha) = base(&repo, "").await.unwrap();
        assert_eq!(name, "main");
        let main = (name, sha.clone());
        assert_eq!(base(&repo, "main").await.unwrap(), main);
        assert_eq!(
            base(&repo, "gone").await.unwrap(),
            main,
            "no origin: the checked out one"
        );
        for args in [
            &["update-ref", "refs/remotes/origin/trunk", &sha][..],
            &[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/trunk",
            ],
        ] {
            git(&repo, args).await.unwrap();
        }
        assert_eq!(
            base(&repo, "gone").await.unwrap(),
            ("trunk".to_owned(), sha.clone()),
            "the default branch counts without a local copy"
        );

        add_worktree(&repo, "goal/x", tree.to_str().unwrap(), &sha)
            .await
            .unwrap();
        assert_eq!(commit(&tree, "nothing").await.unwrap(), sha);
        std::fs::write(tree.join("new"), "x").unwrap();
        let head = commit(&tree, "work").await.unwrap();
        assert_ne!(head, sha);

        assert!(origin_is(&repo, remote).await);
        assert!(!origin_is(&repo, "elsewhere").await);
        push(&repo, remote, &head, "goal/x").await.unwrap();
        assert_eq!(git(&bare, &["rev-parse", "goal/x"]).await.unwrap(), head);
        let failed = push(&repo, remote, "0000", "goal/y").await.unwrap_err();
        assert!(failed.starts_with("git push failed: "));
    }

    #[tokio::test]
    async fn an_origin_that_names_a_user_is_delivered_to_as_that_user() {
        let dir = tempfile::tempdir().unwrap();
        let (repo, bare) = (dir.path().join("repo"), dir.path().join("bare"));
        std::fs::create_dir(&repo).unwrap();
        let to = bare.to_str().unwrap();
        let named = "ssh://git:pw-leak@studio.invalid/o/r.git";
        let rewrite = format!("url.{to}.pushInsteadOf");
        // ssh never uses a password from the address, and would print it.
        let asked = "ssh://git@studio.invalid/o/r.git";
        for args in [
            &["init", "-q", "-b", "main"][..],
            &[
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
                "init",
            ],
            &["init", "-q", "--bare", to],
            &["remote", "add", "origin", named],
            &["config", &rewrite, asked],
        ] {
            git(&repo, args).await.unwrap();
        }
        let shown = "ssh://studio.invalid/o/r.git";
        assert_eq!(origin_behind(&repo, shown).await.as_deref(), Some(asked));
        push(&repo, shown, "HEAD", "goal/x").await.unwrap();
        assert!(git(&bare, &["rev-parse", "goal/x"]).await.is_ok());
    }

    #[tokio::test]
    async fn a_write_after_the_probe_keeps_the_lock() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        git(repo, &["init", "-q", "-b", "main"]).await.unwrap();
        std::fs::write(repo.join("file"), "base").unwrap();
        commit(repo, "start").await.unwrap();
        let tree = repo.join("tree");
        let at = tree.to_str().unwrap();
        add_worktree(repo, "goal/race", at, "main").await.unwrap();
        git(repo, &["worktree", "lock", "--reason", "initializing", at])
            .await
            .unwrap();
        assert!(
            git(&tree, &["status", "--porcelain"])
                .await
                .unwrap()
                .is_empty()
        );
        std::fs::write(tree.join("work"), "mine").unwrap();
        assert!(!remove_leftover(repo, at, true).await);
        assert_eq!(std::fs::read_to_string(tree.join("work")).unwrap(), "mine");
        assert!(
            git(repo, &["worktree", "list", "--porcelain"])
                .await
                .unwrap()
                .lines()
                .any(|l| l == "locked initializing")
        );
    }

    #[tokio::test]
    async fn a_timed_out_check_leaves_no_descendants() {
        let dir = tempfile::tempdir().unwrap();
        let command = "(touch ready; i=0; while [ ! -f release ] && [ $i -lt 300 ]; do i=$((i+1)); sleep 0.02; done; [ ! -f release ] || touch escaped) >/dev/null 2>&1 & wait";
        let other = "touch waiting; while [ ! -f release ]; do sleep 0.02; done; echo survived";
        let expire = async {
            let result = shell(command, dir.path(), 1).await;
            assert!(dir.path().join("waiting").exists());
            std::fs::write(dir.path().join("release"), "").unwrap();
            result
        };
        let ((ok, output), survivor) = tokio::join!(expire, shell(other, dir.path(), 5));
        assert_eq!(survivor, (true, "survived".to_owned()));
        assert!(!ok && output.contains("timed out"), "{output}");
        assert!(
            dir.path().join("ready").exists(),
            "the descendant never started"
        );
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert!(
            !dir.path().join("escaped").exists(),
            "a descendant survived the timeout"
        );
    }

    #[tokio::test]
    async fn a_completed_check_returns_even_if_a_descendant_inherits_its_output() {
        let dir = tempfile::tempdir().unwrap();
        let (ok, output) = shell("sleep 10 & echo done", dir.path(), 2).await;
        assert_eq!((ok, output.as_str()), (true, "done"));
    }

    #[tokio::test]
    async fn a_check_command_passes_or_fails_with_its_output() {
        let dir = tempfile::tempdir().unwrap();
        let ran = shell("echo ok", dir.path(), 5).await;
        assert_eq!(ran, (true, "ok".to_owned()));
        assert!(!shell("exit 1", dir.path(), 5).await.0);
    }
}
