use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::process::Command;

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

pub fn scrub(cmd: &mut Command, gh_config: &Path) {
    for (key, _) in std::env::vars_os() {
        let name = key.to_string_lossy();
        if name.starts_with("FACTORY_")
            || matches!(
                name.as_ref(),
                "GH_TOKEN" | "GITHUB_TOKEN" | "GH_ENTERPRISE_TOKEN" | "GITHUB_ENTERPRISE_TOKEN"
            )
        {
            cmd.env_remove(key);
        }
    }
    for name in [
        "GH_TOKEN",
        "GITHUB_TOKEN",
        "GH_ENTERPRISE_TOKEN",
        "GITHUB_ENTERPRISE_TOKEN",
    ] {
        cmd.env_remove(name);
    }
    cmd.env("GH_CONFIG_DIR", gh_config);
    // An empty helper resets git's list, so checks cannot reach the keychain; an ssh agent is still reachable.
    cmd.env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "credential.helper")
        .env("GIT_CONFIG_VALUE_0", "");
}

pub fn gh_disabled() -> std::path::PathBuf {
    std::env::temp_dir().join("legos-gh-disabled")
}

/// Legos never merges: no code path may run `git merge` or `gh pr merge`.
pub fn forbidden(program: &str, args: &[&str]) -> bool {
    matches!(program, "git" | "gh") && args.contains(&"merge")
}

/// One process wrapper for git, gh and check commands. `credentials` is true only for push and PR calls.
pub async fn run(program: &str, args: &[&str], cwd: &Path, seconds: u64, credentials: bool) -> Out {
    run_child(program, args, cwd, seconds, credentials, None).await
}

pub async fn run_bounded(
    program: &str,
    args: &[&str],
    cwd: &Path,
    seconds: u64,
    limit: usize,
) -> Out {
    run_child(program, args, cwd, seconds, false, Some(limit)).await
}

async fn run_child(
    program: &str,
    args: &[&str],
    cwd: &Path,
    seconds: u64,
    credentials: bool,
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
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(cwd)
        .env("GIT_TERMINAL_PROMPT", "0")
        .kill_on_drop(true);
    if !credentials {
        scrub(&mut cmd, &gh_disabled());
    }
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

    #[tokio::test]
    async fn check_commands_lose_forge_credentials() {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "echo \"[$GH_TOKEN][$GIT_CONFIG_KEY_0]\""])
            .env("GH_TOKEN", "secret");
        scrub(&mut cmd, &gh_disabled());
        let out = cmd.output().await.unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "[][credential.helper]"
        );
    }
}
