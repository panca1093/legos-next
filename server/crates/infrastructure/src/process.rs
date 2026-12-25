//! The only place that starts a program. `scripts/check-layers.mjs` refuses it anywhere else.

use std::ffi::OsStr;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};

use tokio::process::Command;

const FORGE_TOKENS: [&str; 4] = [
    "GH_TOKEN",
    "GITHUB_TOKEN",
    "GH_ENTERPRISE_TOKEN",
    "GITHUB_ENTERPRISE_TOKEN",
];

/// A program without Studio's variables, forge tokens, `gh` sign-in or git credential helper.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    let mut cmd = Command::new(program);
    scrub(&mut cmd, &gh_disabled());
    cmd
}

/// A program without Studio's variables and forge tokens, otherwise as the server runs.
pub fn without_tokens(program: impl AsRef<OsStr>) -> Command {
    std_without_tokens(program).into()
}

/// `without_tokens` for code that cannot wait.
pub fn std_without_tokens(program: impl AsRef<OsStr>) -> std::process::Command {
    let mut cmd = std::process::Command::new(program);
    remove_tokens(&mut cmd);
    cmd
}

/// A program with everything the server has: only for `git` and `gh` that sign in to a forge.
/// `scripts/check-layers.mjs` holds the list of files that may use it.
pub fn with_tokens(program: impl AsRef<OsStr>) -> Command {
    Command::new(program)
}

fn remove_tokens(cmd: &mut std::process::Command) {
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("STUDIO_") {
            cmd.env_remove(key);
        }
    }
    for name in FORGE_TOKENS {
        cmd.env_remove(name);
    }
}

/// What `command` does. Call it again after setting variables that came from outside.
pub fn scrub(cmd: &mut Command, gh_config: &Path) {
    remove_tokens(cmd.as_std_mut());
    cmd.env("GH_CONFIG_DIR", gh_config);
    // An empty helper resets git's list, so checks cannot reach the keychain; an ssh agent is still reachable.
    cmd.env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "credential.helper")
        .env("GIT_CONFIG_VALUE_0", "");
}

pub fn gh_disabled() -> PathBuf {
    std::env::temp_dir().join("legos-gh-disabled")
}

pub fn parse_inet(text: &str) -> Vec<Ipv4Addr> {
    let virtual_iface = |name: &str| {
        ["docker", "br-", "veth", "virbr"]
            .iter()
            .any(|p| name.starts_with(p))
            || name == "lo"
            || name.starts_with("lo0")
    };
    let mut ifname = String::new();
    text.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let first = words.clone().next()?;
            if !line.starts_with(char::is_whitespace) {
                // `ip -o` lines are "2: eth0 inet ..."; ifconfig headers are "en0: flags=..."
                ifname = if first.ends_with(':')
                    && first[..first.len() - 1].bytes().all(|b| b.is_ascii_digit())
                {
                    words.clone().nth(1)?.to_owned()
                } else {
                    first.trim_end_matches(':').to_owned()
                };
                ifname = ifname.split('@').next()?.to_owned();
            }
            words.find(|w| *w == "inet")?;
            if virtual_iface(&ifname) {
                return None;
            }
            words.next()?.split('/').next()?.parse().ok()
        })
        .collect()
}

/// The IPv4 addresses of this machine that are not of a virtual interface.
pub fn local_addrs() -> Vec<Ipv4Addr> {
    for (cmd, args) in [("ip", &["-4", "-o", "addr"][..]), ("ifconfig", &[][..])] {
        if let Ok(out) = std_without_tokens(cmd).args(args).output() {
            let found = parse_inet(&String::from_utf8_lossy(&out.stdout));
            if !found.is_empty() {
                return found;
            }
        }
    }
    vec![]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_gets_no_token_unless_asked() {
        let removed = |cmd: &Command, name: &str| {
            cmd.as_std()
                .get_envs()
                .any(|(key, value)| key == name && value.is_none())
        };
        for name in FORGE_TOKENS {
            assert!(removed(&command("sh"), name), "{name}");
            assert!(removed(&without_tokens("sh"), name), "{name}");
            assert!(!removed(&with_tokens("sh"), name), "{name}");
        }
    }

    #[tokio::test]
    async fn a_token_set_before_the_scrub_does_not_reach_the_program() {
        let mut cmd = command("sh");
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
