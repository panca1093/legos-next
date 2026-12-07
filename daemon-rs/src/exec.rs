use std::path::Path;
use std::time::Duration;

use tokio::process::Command;

pub struct Out {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
}

impl Out {
    pub fn text(&self) -> String {
        let all = format!("{}{}", self.stdout, self.stderr);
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
    cmd.env("GH_CONFIG_DIR", gh_config);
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
    let fail = |stderr: String| Out {
        ok: false,
        stdout: String::new(),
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
    match tokio::time::timeout(Duration::from_secs(seconds), cmd.output()).await {
        Ok(Ok(output)) => Out {
            ok: output.status.success(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        },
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
        let dir = tempfile::tempdir().unwrap();
        // SAFETY: only this test touches these variables.
        unsafe { std::env::set_var("GH_TOKEN", "secret") };
        let out = run(
            "sh",
            &["-c", "echo \"[$GH_TOKEN][$GH_CONFIG_DIR]\""],
            dir.path(),
            5,
            false,
        )
        .await;
        assert!(out.stdout.starts_with("[]["), "{}", out.stdout);
        let kept = run("sh", &["-c", "echo $GH_TOKEN"], dir.path(), 5, true).await;
        assert_eq!(kept.stdout.trim(), "secret");
    }
}
