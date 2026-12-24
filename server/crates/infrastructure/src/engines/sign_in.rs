//! Whether an engine is signed in, and reading what its sign-in prints.

use std::process::Stdio;
use std::time::Duration;

use domain::engines::{Engine, Recipe};
use serde_json::Value;

use super::keys::ApiKeys;
use super::{acp, install};
use crate::process;

const STATUS_TIMEOUT: Duration = Duration::from_secs(10);
const NETWORK_MARKERS: &[&str] = &[
    "network",
    "timeout",
    "timed out",
    "connection",
    "dial ",
    "lookup",
    "dns",
    "unreachable",
    "googleapis.com",
];

pub fn has_gui() -> bool {
    cfg!(target_os = "macos")
        || ["DISPLAY", "WAYLAND_DISPLAY"]
            .iter()
            .any(|name| std::env::var_os(name).is_some_and(|v| !v.is_empty()))
}

#[derive(Debug, PartialEq)]
pub enum Status {
    In(Option<String>),
    ApiKey,
    Out,
    Unknown,
}

pub async fn status(engine: &Engine, recipe: &Recipe) -> Status {
    status_with_keys(None, engine, recipe).await
}

pub async fn status_with_keys(
    apikeys: Option<&ApiKeys>,
    engine: &Engine,
    recipe: &Recipe,
) -> Status {
    if let Some(keys) = apikeys {
        match keys.has(&engine.key) {
            Ok(true) => return Status::ApiKey,
            Ok(false) => {}
            Err(_) => return Status::Unknown,
        }
    }
    if recipe.uses_acp_status() {
        let Ok(dir) = tempfile::tempdir() else {
            return Status::Unknown;
        };
        let probe = acp::probe(engine, dir.path(), &[]);
        return match tokio::time::timeout(STATUS_TIMEOUT, probe).await {
            Ok(Ok(_)) => Status::In(None),
            Ok(Err(err)) if err.is::<acp::AuthRequired>() => Status::Out,
            _ => Status::Unknown,
        };
    }
    let mut cmd = process::command(install::resolve_binary(engine, recipe.bin));
    cmd.args(recipe.status)
        .current_dir(std::env::temp_dir())
        .env("PATH", install::spawn_path())
        .envs(engine.env().iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    process::scrub(&mut cmd, &process::gh_disabled());
    let Ok(Ok(out)) = tokio::time::timeout(STATUS_TIMEOUT, cmd.output()).await else {
        return Status::Unknown;
    };
    if recipe.bin == "opencode" {
        return opencode_status(out.status.success(), &out.stdout);
    }
    classify(
        out.status.code(),
        &String::from_utf8_lossy(&out.stdout),
        &String::from_utf8_lossy(&out.stderr),
    )
}

fn opencode_status(success: bool, stdout: &[u8]) -> Status {
    let Ok(providers) = serde_json::from_slice::<Vec<Value>>(stdout) else {
        return Status::Unknown;
    };
    if !success {
        return Status::Unknown;
    }
    if providers
        .iter()
        .any(|p| p["connections"].as_array().is_some_and(|c| !c.is_empty()))
    {
        Status::In(None)
    } else {
        Status::Out
    }
}

fn classify(code: Option<i32>, stdout: &str, stderr: &str) -> Status {
    match code {
        Some(0) => Status::In(account(stdout)),
        Some(1) => {
            let all = format!("{stdout}\n{stderr}").to_lowercase();
            if NETWORK_MARKERS.iter().any(|m| all.contains(m)) {
                Status::Unknown
            } else {
                Status::Out
            }
        }
        _ => Status::Unknown,
    }
}

fn account(stdout: &str) -> Option<String> {
    if let Ok(json) = serde_json::from_str::<Value>(stdout.trim()) {
        return json["email"].as_str().map(str::to_owned);
    }
    let rest = stdout.split("Signed in as ").nth(1)?;
    let name = rest.split([' ', '\n']).next()?.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

pub fn strip_ansi(raw: &[u8]) -> String {
    let text = String::from_utf8_lossy(raw);
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => match chars.next() {
                Some('[') => {
                    for c in chars.by_ref() {
                        if ('\x40'..='\x7e').contains(&c) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    while let Some(c) = chars.next() {
                        if c == '\x07' || (c == '\x1b' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\r' => out.push('\n'),
            c if c.is_control() && c != '\n' && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

pub fn find_url(text: &str, hosts: &[&str]) -> Option<String> {
    text.match_indices("https://").find_map(|(at, _)| {
        let url: String = text[at..]
            .chars()
            .take_while(|c| !c.is_whitespace() && !"\"'<>`".contains(*c))
            .collect();
        let url = url.trim_end_matches(['.', ',', ')', ';']);
        hosts
            .iter()
            .any(|h| url.starts_with(h))
            .then(|| url.to_owned())
    })
}

pub fn find_code(text: &str) -> Option<String> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .find_map(|word| {
            let (left, right) = word.split_once('-')?;
            let upper = |s: &str| {
                s.chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            };
            (left.len() == 4 && (4..=5).contains(&right.len()) && upper(left) && upper(right))
                .then(|| word.to_owned())
        })
}

pub async fn open_browser(url: &str) {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = tokio::time::timeout(
        Duration::from_secs(5),
        process::without_tokens(opener)
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status(),
    )
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opencode_checks_connections_instead_of_exit_code() {
        assert_eq!(opencode_status(true, b"[]"), Status::Out);
        assert_eq!(
            opencode_status(true, br#"[{"connections":[{"type":"oauth"}]}]"#),
            Status::In(None)
        );
        assert_eq!(opencode_status(false, b"[]"), Status::Unknown);
        assert_eq!(opencode_status(true, b"invalid"), Status::Unknown);
    }

    #[test]
    fn parses_url_and_code_through_ansi() {
        let raw = b"\x1b[1mVisit\x1b[0m https://auth.openai.com/codex/device now\r\nEnter \x1b[32mABCD-1234E\x1b[0m\r\n";
        let text = strip_ansi(raw);
        assert_eq!(
            find_url(&text, &["https://auth.openai.com/"]).as_deref(),
            Some("https://auth.openai.com/codex/device")
        );
        assert_eq!(find_code(&text).as_deref(), Some("ABCD-1234E"));
        assert_eq!(
            find_url("https://evil.test/x", &["https://auth.openai.com/"]),
            None
        );
        assert_eq!(find_code("no-code here abcd-efgh"), None);
    }

    #[test]
    fn classifies_status_outcomes() {
        assert_eq!(
            classify(Some(0), r#"{"loggedIn":true,"email":"a@b.c"}"#, ""),
            Status::In(Some("a@b.c".into()))
        );
        assert_eq!(
            classify(Some(0), "Signed in as me@x.dev (Google OAuth).", ""),
            Status::In(Some("me@x.dev".into()))
        );
        assert_eq!(classify(Some(1), "Not signed in", ""), Status::Out);
        assert_eq!(
            classify(
                Some(1),
                "",
                "Post oauth2.googleapis.com/token: dial tcp: no such host"
            ),
            Status::Unknown
        );
        assert_eq!(classify(Some(2), "", ""), Status::Unknown);
        assert_eq!(classify(None, "", ""), Status::Unknown);
    }
}
