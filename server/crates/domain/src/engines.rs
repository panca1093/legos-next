//! The engines that Studio knows, and how they differ. One table, so that a new engine is one entry.

use serde::{Deserialize, Serialize};

const DEFAULT_INSTALL_HINT: &str = "check the executable configured on the daemon host";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionMetaPolicy {
    None,
    ClaudePermissions {
        read_only_deny: &'static [&'static str],
        read_write_ask: &'static [&'static str],
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Install {
    Npm {
        packages: &'static [&'static str],
        node_min: (u32, u32),
    },
    Tarball {
        base: &'static str,
        version: &'static str,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegistryEntry {
    pub key: &'static str,
    pub name: &'static str,
    pub command: &'static str,
    pub args: &'static [&'static str],
    pub read_only_enforced: bool,
    pub install_hint: &'static str,
    pub install: Install,
    pub env: &'static [(&'static str, &'static str)],
    pub read_only_env: &'static [(&'static str, &'static str)],
    pub session_meta: SessionMetaPolicy,
}

impl RegistryEntry {
    pub fn to_engine(self) -> Engine {
        Engine {
            key: self.key.into(),
            name: self.name.into(),
            command: self.command.into(),
            args: self.args.iter().map(|a| (*a).into()).collect(),
            read_only: None,
            custom: false,
        }
    }
}

pub const REGISTRY: &[RegistryEntry] = &[
    RegistryEntry {
        key: "claude",
        name: "Claude Code",
        command: "claude-agent-acp",
        args: &[],
        read_only_enforced: true,
        install_hint: "npm i -g @agentclientprotocol/claude-agent-acp",
        install: Install::Npm {
            packages: &[
                "@agentclientprotocol/claude-agent-acp@0.117.1",
                "@anthropic-ai/claude-code@2.1.341",
            ],
            node_min: (22, 0),
        },
        env: &[],
        read_only_env: &[],
        session_meta: SessionMetaPolicy::ClaudePermissions {
            read_only_deny: &["Edit", "Write", "NotebookEdit", "Bash", "PowerShell"],
            read_write_ask: &["Bash", "PowerShell"],
        },
    },
    RegistryEntry {
        key: "codex",
        name: "Codex",
        command: "codex-acp",
        args: &[],
        read_only_enforced: true,
        install_hint: "npm i -g @agentclientprotocol/codex-acp",
        install: Install::Npm {
            packages: &[
                "@agentclientprotocol/codex-acp@2.14.0",
                "@openai/codex@0.176.1",
            ],
            node_min: (16, 0),
        },
        env: &[],
        read_only_env: &[("INITIAL_AGENT_MODE", "read-only")],
        session_meta: SessionMetaPolicy::None,
    },
    RegistryEntry {
        key: "antigravity",
        name: "Antigravity",
        command: "agy",
        args: &["acp", "--process-per-session"],
        read_only_enforced: false,
        install_hint: "install the Antigravity CLI (agy)",
        install: Install::Tarball {
            base: "https://storage.googleapis.com/antigravity-public/antigravity-cli",
            version: "1.5.30",
        },
        env: &[("AGY_CLI_DISABLE_AUTO_UPDATE", "1")],
        read_only_env: &[],
        session_meta: SessionMetaPolicy::None,
    },
    RegistryEntry {
        key: "pi",
        name: "Pi",
        command: "pi-acp",
        args: &[],
        read_only_enforced: false,
        install_hint: "npm i -g pi-acp",
        install: Install::Npm {
            packages: &["pi-acp@0.0.36", "@mariozechner/pi-coding-agent@0.73.1"],
            node_min: (20, 0),
        },
        env: &[],
        read_only_env: &[],
        session_meta: SessionMetaPolicy::None,
    },
    RegistryEntry {
        key: "gemini",
        name: "Gemini CLI",
        command: "gemini",
        args: &["--acp"],
        read_only_enforced: false,
        install_hint: "npm i -g @google/gemini-cli@0.73.0",
        install: Install::Npm {
            packages: &["@google/gemini-cli@0.73.0"],
            node_min: (20, 0),
        },
        env: &[],
        read_only_env: &[],
        session_meta: SessionMetaPolicy::None,
    },
    RegistryEntry {
        key: "kimi",
        name: "Kimi Code",
        command: "kimi",
        args: &["acp"],
        read_only_enforced: false,
        install_hint: "npm i -g @moonshot-ai/kimi-code@2.10.0",
        install: Install::Npm {
            packages: &["@moonshot-ai/kimi-code@2.10.0"],
            node_min: (24, 15),
        },
        env: &[],
        read_only_env: &[],
        session_meta: SessionMetaPolicy::None,
    },
    RegistryEntry {
        key: "copilot",
        name: "GitHub Copilot",
        command: "copilot",
        args: &["--acp", "--stdio"],
        read_only_enforced: false,
        install_hint: "npm i -g @github/copilot@1.0.125",
        install: Install::Npm {
            packages: &["@github/copilot@1.0.125"],
            node_min: (20, 0),
        },
        env: &[],
        read_only_env: &[],
        session_meta: SessionMetaPolicy::None,
    },
    RegistryEntry {
        key: "opencode",
        name: "OpenCode",
        command: "opencode",
        args: &["acp"],
        read_only_enforced: false,
        install_hint: "npm i -g @opencode/cli@2.4.3",
        install: Install::Npm {
            packages: &["@opencode/cli@2.4.3"],
            node_min: (20, 0),
        },
        env: &[],
        read_only_env: &[],
        session_meta: SessionMetaPolicy::None,
    },
];

pub fn registry_entry(key: &str) -> Option<&'static RegistryEntry> {
    REGISTRY.iter().find(|entry| entry.key == key)
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Engine {
    pub key: String,
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub read_only: Option<bool>,
    #[serde(skip)]
    pub custom: bool,
}

impl Engine {
    pub fn id(&self) -> String {
        format!("eng_{}", self.key)
    }
    pub fn registry_entry(&self) -> Option<&'static RegistryEntry> {
        registry_entry(&self.key)
    }
    pub fn read_only(&self) -> bool {
        self.read_only
            .unwrap_or_else(|| self.registry_entry().is_some_and(|e| e.read_only_enforced))
    }
    pub fn install_hint(&self) -> &'static str {
        self.registry_entry()
            .map_or(DEFAULT_INSTALL_HINT, |e| e.install_hint)
    }
    pub fn env(&self) -> &'static [(&'static str, &'static str)] {
        self.registry_entry().map_or(&[], |e| e.env)
    }
    pub fn read_only_env(&self) -> &'static [(&'static str, &'static str)] {
        self.registry_entry().map_or(&[], |e| e.read_only_env)
    }
}

pub fn presets() -> Vec<Engine> {
    REGISTRY
        .iter()
        .copied()
        .map(RegistryEntry::to_engine)
        .collect()
}

/// How the command line tool of an engine signs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recipe {
    pub bin: &'static str,
    pub status: &'static [&'static str],
    pub login: &'static [&'static str],
    pub headless: &'static [&'static str],
    pub kind: &'static str,
    pub headless_kind: &'static str,
    pub hosts: &'static [&'static str],
}

impl Recipe {
    pub fn native_browser(&self) -> bool {
        matches!(self.bin, "claude" | "codex" | "agy")
    }

    pub fn uses_acp_status(&self) -> bool {
        self.status.is_empty()
    }
}

pub fn recipe(key: &str) -> Option<Recipe> {
    const OPENCODE_LOGIN: &[&str] = &[
        "auth",
        "login",
        "openai",
        "--method",
        "chatgpt-headless",
        "--standalone",
    ];
    Some(match key {
        "claude" => Recipe {
            bin: "claude",
            status: &["auth", "status"],
            login: &["auth", "login", "--claudeai"],
            headless: &["auth", "login", "--claudeai"],
            kind: "browser_only",
            headless_kind: "browser_code",
            hosts: &[
                "https://claude.ai/",
                "https://claude.com/",
                "https://platform.claude.com/",
            ],
        },
        "codex" => Recipe {
            bin: "codex",
            status: &["login", "status"],
            login: &["login"],
            headless: &["login", "--device-auth"],
            kind: "browser_only",
            headless_kind: "device_code",
            hosts: &["https://auth.openai.com/"],
        },
        "antigravity" => Recipe {
            bin: "agy",
            status: &["login", "--status"],
            login: &["login"],
            headless: &["login", "--no-browser"],
            kind: "browser_only",
            headless_kind: "browser_code",
            hosts: &["https://accounts.google.com/"],
        },
        "gemini" => Recipe {
            bin: "gemini",
            status: &[],
            login: &["--skip-trust"],
            headless: &["--skip-trust"],
            kind: "browser_code",
            headless_kind: "browser_code",
            hosts: &["https://accounts.google.com/"],
        },
        "kimi" => Recipe {
            bin: "kimi",
            status: &[],
            login: &["login", "--region", "global"],
            headless: &["login", "--region", "global"],
            kind: "device_code",
            headless_kind: "device_code",
            hosts: &["https://www.kimi.ai/"],
        },
        "copilot" => Recipe {
            bin: "copilot",
            status: &[],
            login: &["login", "--device-code"],
            headless: &["login", "--device-code"],
            kind: "device_code",
            headless_kind: "device_code",
            hosts: &["https://github.com/"],
        },
        "opencode" => Recipe {
            bin: "opencode",
            status: &["auth", "list", "--format", "json", "--standalone"],
            login: OPENCODE_LOGIN,
            headless: OPENCODE_LOGIN,
            kind: "device_code",
            headless_kind: "device_code",
            hosts: &["https://auth.openai.com/"],
        },
        _ => return None,
    })
}

/// Plain data: answered and announced as it is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UsageWindow {
    pub window: String,
    pub percent: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<String>,
}

/// Plain data: answered and announced as it is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UsageItem {
    pub engine_id: String,
    pub plan: Option<String>,
    pub state: String,
    pub percent: Option<f64>,
    pub resets_at: Option<String>,
    pub windows: Vec<UsageWindow>,
    pub fetched_at: String,
}

impl UsageItem {
    pub fn same_data(&self, other: &Self) -> bool {
        self.engine_id == other.engine_id
            && self.plan == other.plan
            && self.state == other.state
            && self.percent == other.percent
            && self.resets_at == other.resets_at
            && self.windows == other.windows
    }
}

#[derive(Debug, PartialEq)]
pub enum PollResult {
    Ok {
        plan: Option<String>,
        windows: Vec<UsageWindow>,
    },
    Unavailable,
    Failed,
}

/// What is shown after asking an engine again; the last good answer stays when asking failed.
pub fn apply_poll(
    prev: Option<&UsageItem>,
    engine_id: &str,
    poll: PollResult,
    now: String,
) -> UsageItem {
    match poll {
        PollResult::Ok { plan, windows } => {
            let top = windows.iter().max_by(|a, b| {
                a.percent
                    .partial_cmp(&b.percent)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            UsageItem {
                engine_id: engine_id.to_owned(),
                plan,
                state: "ok".into(),
                percent: top.map(|w| w.percent),
                resets_at: top.and_then(|w| w.resets_at.clone()),
                windows,
                fetched_at: now,
            }
        }
        PollResult::Unavailable => UsageItem {
            engine_id: engine_id.to_owned(),
            plan: None,
            state: "unavailable".into(),
            percent: None,
            resets_at: None,
            windows: vec![],
            fetched_at: now,
        },
        PollResult::Failed => {
            if let Some(prev) = prev
                && matches!(prev.state.as_str(), "ok" | "stale")
            {
                let mut stale = prev.clone();
                stale.state = "stale".into();
                stale
            } else {
                UsageItem {
                    engine_id: engine_id.to_owned(),
                    plan: None,
                    state: "unavailable".into(),
                    percent: None,
                    resets_at: None,
                    windows: vec![],
                    fetched_at: now,
                }
            }
        }
    }
}

/// Whether an engine is signed in, and how.
#[derive(Debug, PartialEq)]
pub enum Status {
    In(Option<String>),
    ApiKey,
    Out,
    Unknown,
}

impl Status {
    pub fn is_in(&self) -> bool {
        matches!(self, Self::In(_) | Self::ApiKey)
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::In(_) | Self::ApiKey => "signed_in",
            Self::Out => "signed_out",
            Self::Unknown => "unknown",
        }
    }
}

/// How a sign-in stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// The tool ended: without an error or not, and after a code was sent or not.
    Exited {
        clean: bool,
        submitted: bool,
    },
    Cancelled,
    TimedOut,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The engine says so itself, perhaps with the name of the account.
    Verified(Option<String>),
    /// The tool ended well, but the engine could not be asked.
    Assumed,
    Cancelled,
    Failed(&'static str),
}

/// What came of a sign-in, given what the engine says after it.
pub fn outcome(recipe: &Recipe, ending: Ending, status: Status) -> Outcome {
    let (clean, submitted) = match ending {
        Ending::Exited { clean, submitted } => (clean, submitted),
        Ending::Cancelled => return Outcome::Cancelled,
        Ending::TimedOut => return Outcome::Failed("timeout"),
    };
    // Tools without a browser of their own may stay open after the sign-in, so they are not judged by how they end.
    let native = recipe.native_browser();
    match status {
        Status::In(account) if clean || !native => Outcome::Verified(account),
        Status::Unknown
            if clean && !native && !recipe.uses_acp_status() && recipe.bin != "opencode" =>
        {
            Outcome::Assumed
        }
        _ if submitted => Outcome::Failed("code_rejected"),
        _ => Outcome::Failed("exited"),
    }
}

/// Plain data: announced as it is. It never holds the page or the code of a sign-in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SignInStep {
    pub engine_id: String,
    pub state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth_method: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cause: Option<&'static str>,
}

/// Why an engine could not be prepared: a cause for clients, and a detail for our own log only.
#[derive(Debug)]
pub struct Failure(pub &'static str, pub String);

/// Plain data: how far the preparation of an engine is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Prepared {
    pub state: &'static str,
    pub cause: Option<&'static str>,
}

/// What the last test of an engine found. Nothing is known before the first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Probe {
    pub ok: Option<bool>,
    pub detail: Option<String>,
    pub mcp_http: Option<bool>,
    pub load_session: Option<bool>,
}

/// What changed, for the event log.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Prepare {
        engine_id: String,
        prepared: Prepared,
    },
    SignIn(SignInStep),
    Usage(UsageItem),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_in_is_judged_by_the_engine_and_not_by_the_tool_alone() {
        let ended = |clean, submitted| Ending::Exited { clean, submitted };
        let account = || Status::In(Some("a@b.c".into()));
        let verified = Outcome::Verified(Some("a@b.c".into()));
        for (key, ending, status, want) in [
            ("claude", ended(true, true), account(), verified.clone()),
            (
                "claude",
                ended(false, true),
                account(),
                Outcome::Failed("code_rejected"),
            ),
            ("gemini", ended(false, true), account(), verified),
            (
                "codex",
                ended(true, false),
                Status::Unknown,
                Outcome::Failed("exited"),
            ),
            (
                "kimi",
                ended(true, false),
                Status::Unknown,
                Outcome::Failed("exited"),
            ),
            ("claude", Ending::Cancelled, account(), Outcome::Cancelled),
            (
                "claude",
                Ending::TimedOut,
                account(),
                Outcome::Failed("timeout"),
            ),
        ] {
            let recipe = recipe(key).unwrap();
            assert_eq!(outcome(&recipe, ending, status), want, "{key} {ending:?}");
        }
    }

    fn sample_windows() -> Vec<UsageWindow> {
        vec![
            UsageWindow {
                window: "5h".into(),
                percent: 54.0,
                resets_at: Some("2026-12-07T15:00:00Z".into()),
            },
            UsageWindow {
                window: "weekly".into(),
                percent: 39.0,
                resets_at: Some("2026-12-12T10:00:00Z".into()),
            },
        ]
    }

    #[test]
    fn ok_picks_most_used_window_and_transitions_ok_stale_ok() {
        let ok1 = apply_poll(
            None,
            "eng_codex",
            PollResult::Ok {
                plan: Some("Plus".into()),
                windows: sample_windows(),
            },
            "2026-12-07T12:00:00.000Z".into(),
        );
        assert_eq!(ok1.state, "ok");
        assert_eq!(ok1.plan.as_deref(), Some("Plus"));
        assert_eq!(ok1.percent, Some(54.0));
        assert_eq!(ok1.resets_at.as_deref(), Some("2026-12-07T15:00:00Z"));
        assert_eq!(ok1.windows.len(), 2);

        let stale = apply_poll(
            Some(&ok1),
            "eng_codex",
            PollResult::Failed,
            "2026-12-07T12:01:00.000Z".into(),
        );
        assert_eq!(stale.state, "stale");
        assert_eq!(stale.percent, Some(54.0));
        assert_eq!(stale.windows, ok1.windows);
        assert_eq!(stale.fetched_at, "2026-12-07T12:00:00.000Z");
        assert!(!ok1.same_data(&stale));

        let ok2 = apply_poll(
            Some(&stale),
            "eng_codex",
            PollResult::Ok {
                plan: Some("Plus".into()),
                windows: vec![
                    UsageWindow {
                        window: "5h".into(),
                        percent: 20.0,
                        resets_at: Some("2026-12-07T16:00:00Z".into()),
                    },
                    UsageWindow {
                        window: "weekly".into(),
                        percent: 61.0,
                        resets_at: Some("2026-12-12T10:00:00Z".into()),
                    },
                ],
            },
            "2026-12-07T12:02:00.000Z".into(),
        );
        assert_eq!(ok2.state, "ok");
        assert_eq!(ok2.percent, Some(61.0));
        assert_eq!(ok2.resets_at.as_deref(), Some("2026-12-12T10:00:00Z"));
    }

    #[test]
    fn failed_without_prior_ok_is_unavailable() {
        let item = apply_poll(
            None,
            "eng_codex",
            PollResult::Failed,
            "2026-12-07T12:00:00.000Z".into(),
        );
        assert_eq!(item.state, "unavailable");
        assert_eq!(item.plan, None);
        assert_eq!(item.percent, None);
        assert_eq!(item.resets_at, None);
        assert!(item.windows.is_empty());
    }
}
