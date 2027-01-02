//! Running git, gh, checks and other short programs.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use crate::process;
use tokio::io::AsyncReadExt;

pub struct Out {
    pub ok: bool,
    pub overflow: bool,
    pub stdout: Vec<u8>,
    pub stderr: String,
}

impl Out {
    pub fn text(&self) -> String {
        let all = format!("{}{}", String::from_utf8_lossy(&self.stdout), self.stderr);
        let keep = all.len().saturating_sub(4000);
        let start = (keep..all.len())
            .find(|at| all.is_char_boundary(*at))
            .unwrap_or(0);
        all[start..].trim().to_owned()
    }
}

/// The program behind a command, if it may be run: a full path, or a name on PATH.
pub fn executable(command: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let usable = |path: &Path| {
        path.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    if command.is_absolute() {
        return usable(command).then(|| command.to_path_buf());
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|p| p.join(command))
        .find(|p| p.is_absolute() && usable(p))
}

/// Legos never merges: no code path may run `git merge` or `gh pr merge`.
pub fn forbidden(program: &str, args: &[&str]) -> bool {
    matches!(program, "git" | "gh") && args.contains(&"merge")
}

/// One process wrapper for git, gh and check commands. `credentials` is true only for a push, PR calls and the check of a remote.
pub async fn run(program: &str, args: &[&str], cwd: &Path, seconds: u64, credentials: bool) -> Out {
    let cmd = if credentials && matches!(program, "git" | "gh") {
        process::with_tokens(program)
    } else {
        process::command(program)
    };
    run_child(cmd, program, args, cwd, seconds, None).await
}

/// Git that talks to no forge. It may run hooks of the repo, so it gets no tokens.
pub async fn git_local(args: &[&str], cwd: &Path, seconds: u64) -> Out {
    run_child(
        process::without_tokens("git"),
        "git",
        args,
        cwd,
        seconds,
        None,
    )
    .await
}

pub async fn run_bounded(
    program: &str,
    args: &[&str],
    cwd: &Path,
    seconds: u64,
    limit: usize,
) -> Out {
    let cmd = process::command(program);
    run_child(cmd, program, args, cwd, seconds, Some(limit)).await
}

async fn run_child(
    mut cmd: tokio::process::Command,
    program: &str,
    args: &[&str],
    cwd: &Path,
    seconds: u64,
    limit: Option<usize>,
) -> Out {
    let fail = |stderr: String| Out {
        ok: false,
        overflow: false,
        stdout: Vec::new(),
        stderr,
    };
    if forbidden(program, args) {
        return fail(format!("refused: Legos never runs {program} merge"));
    }
    cmd.args(args)
        .current_dir(cwd)
        .env("GIT_TERMINAL_PROMPT", "0")
        .kill_on_drop(true);
    let read = async {
        if let Some(limit) = limit {
            let mut child = cmd
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .stdin(Stdio::null())
                .spawn()?;
            let mut stdout = Vec::new();
            child
                .stdout
                .take()
                .expect("stdout is piped")
                .take(limit as u64 + 1)
                .read_to_end(&mut stdout)
                .await?;
            let overflow = stdout.len() > limit;
            return Ok(Out {
                ok: !overflow && child.wait().await?.success(),
                overflow,
                stdout,
                stderr: String::new(),
            });
        }
        let output = cmd.output().await?;
        Ok::<Out, std::io::Error>(Out {
            ok: output.status.success(),
            overflow: false,
            stdout: output.stdout,
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    };
    match tokio::time::timeout(Duration::from_secs(seconds), read).await {
        Ok(Ok(output)) => output,
        Ok(Err(error)) => fail(format!("could not run {program}: {error}")),
        Err(_) => fail(format!("{program} timed out after {seconds} s")),
    }
}

pub async fn check(command: &str, cwd: &Path, seconds: u64) -> (bool, String) {
    // The watchdog kills its private group when the server's pipe closes, even after SIGKILL.
    let wrapper = r#"exec 3<&0
        (IFS= read -r _ <&3; kill -KILL 0) </dev/null >/dev/null 2>&1 &
        exec 3<&-
        sh -c "$1" </dev/null"#;
    let read = async {
        let mut child = process::command("/bin/sh")
            .args(["-c", wrapper, "sh", command])
            .current_dir(cwd)
            .env("GIT_TERMINAL_PROMPT", "0")
            .process_group(0)
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let lifetime = child.stdin.take().expect("stdin is piped");
        let mut stdout = child.stdout.take().expect("stdout is piped");
        let mut stderr = child.stderr.take().expect("stderr is piped");
        let wait = async {
            let status = child.wait().await;
            drop(lifetime);
            status
        };
        let mut out = Vec::new();
        let mut err = Vec::new();
        let (status, _, _) = tokio::try_join!(
            wait,
            stdout.read_to_end(&mut out),
            stderr.read_to_end(&mut err),
        )?;
        Ok::<Out, std::io::Error>(Out {
            ok: status.success(),
            overflow: false,
            stdout: out,
            stderr: String::from_utf8_lossy(&err).into_owned(),
        })
    };
    match tokio::time::timeout(Duration::from_secs(seconds), read).await {
        Ok(Ok(out)) => (out.ok, out.text()),
        Ok(Err(error)) => (false, format!("could not run sh: {error}")),
        Err(_) => (false, format!("sh timed out after {seconds} s")),
    }
}

pub async fn text(
    program: &str,
    args: &[&str],
    cwd: &Path,
    seconds: u64,
    credentials: bool,
) -> (bool, String) {
    let out = run(program, args, cwd, seconds, credentials).await;
    (out.ok, out.text())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_timed_out_check_leaves_no_descendants() {
        let dir = tempfile::tempdir().unwrap();
        let command = "(touch ready; i=0; while [ ! -f release ] && [ $i -lt 300 ]; do i=$((i+1)); sleep 0.02; done; [ ! -f release ] || touch escaped) >/dev/null 2>&1 & wait";
        let (ok, output) = crate::work::git::shell(command, dir.path(), 1).await;
        assert!(!ok && output.contains("timed out"), "{output}");
        assert!(
            dir.path().join("ready").exists(),
            "the descendant never started"
        );
        std::fs::write(dir.path().join("release"), "").unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(
            !dir.path().join("escaped").exists(),
            "a descendant survived the timeout"
        );
    }

    #[tokio::test]
    async fn a_completed_check_returns_even_if_a_descendant_inherits_its_output() {
        let dir = tempfile::tempdir().unwrap();
        let (ok, output) = crate::work::git::shell("sleep 10 & echo done", dir.path(), 2).await;
        assert_eq!((ok, output.as_str()), (true, "done"));
    }

    #[tokio::test]
    async fn merge_is_refused_and_never_spawned() {
        let dir = tempfile::tempdir().unwrap();
        for (program, args) in [
            ("git", vec!["merge", "main"]),
            ("git", vec!["-C", ".", "merge", "--squash", "x"]),
            ("gh", vec!["pr", "merge", "1"]),
        ] {
            let out = run(program, &args, dir.path(), 5, true).await;
            assert!(
                !out.ok && out.stderr.starts_with("refused"),
                "{program} {args:?}"
            );
        }
        assert!(run("git", &["--version"], dir.path(), 5, true).await.ok);
    }
}
