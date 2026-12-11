use std::collections::HashSet;
use std::future::Future;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

use crate::node::Config;

const DEFAULT_INSTALL_HINT: &str = "check the executable configured on the daemon host";

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    MacOs,
    Linux,
    Windows,
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallRecipe {
    Npm {
        packages: &'static [&'static str],
    },
    Tarball {
        url_template: &'static str,
        runtime_env: &'static [(&'static str, &'static str)],
    },
    Script {
        url: &'static str,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionMetaPolicy {
    None,
    ClaudePermissions {
        read_only_deny: &'static [&'static str],
        read_write_ask: &'static [&'static str],
    },
}

impl SessionMetaPolicy {
    pub fn build(&self, read_only: bool) -> Option<Value> {
        match self {
            Self::None => None,
            Self::ClaudePermissions {
                read_only_deny,
                read_write_ask,
            } => {
                let permissions = if read_only {
                    json!({"deny": read_only_deny})
                } else {
                    json!({"ask": read_write_ask})
                };
                Some(json!({
                    "claudeCode": {
                        "options": {
                            "allowDangerouslySkipPermissions": false,
                            "settings": {"permissions": permissions}
                        }
                    }
                }))
            }
        }
    }
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegistryEntry {
    pub key: &'static str,
    pub name: &'static str,
    pub icon: &'static str,
    pub command: &'static str,
    pub args: &'static [&'static str],
    pub read_only_enforced: bool,
    pub install_hint: &'static str,
    pub install: InstallRecipe,
    pub platforms: &'static [Platform],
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
        icon: "claude",
        command: "claude-agent-acp",
        args: &[],
        read_only_enforced: true,
        install_hint: "npm i -g @agentclientprotocol/claude-agent-acp",
        install: InstallRecipe::Npm {
            packages: &["@agentclientprotocol/claude-agent-acp"],
        },
        platforms: &[Platform::MacOs, Platform::Linux, Platform::Windows],
        read_only_env: &[],
        session_meta: SessionMetaPolicy::ClaudePermissions {
            read_only_deny: &["Edit", "Write", "NotebookEdit", "Bash", "PowerShell"],
            read_write_ask: &["Bash", "PowerShell"],
        },
    },
    RegistryEntry {
        key: "codex",
        name: "Codex",
        icon: "codex",
        command: "codex-acp",
        args: &[],
        read_only_enforced: true,
        install_hint: "npm i -g @agentclientprotocol/codex-acp",
        install: InstallRecipe::Npm {
            packages: &["@agentclientprotocol/codex-acp", "@openai/codex"],
        },
        platforms: &[Platform::MacOs, Platform::Linux, Platform::Windows],
        read_only_env: &[("INITIAL_AGENT_MODE", "read-only")],
        session_meta: SessionMetaPolicy::None,
    },
    RegistryEntry {
        key: "antigravity",
        name: "Antigravity",
        icon: "antigravity",
        command: "agy",
        args: &["acp", "--process-per-session"],
        read_only_enforced: false,
        install_hint: "install the Antigravity CLI (agy)",
        install: InstallRecipe::Tarball {
            url_template: "https://storage.googleapis.com/antigravity-public/antigravity-cli/{version}/{target}.tar.gz",
            runtime_env: &[("AGY_CLI_DISABLE_AUTO_UPDATE", "1")],
        },
        platforms: &[Platform::MacOs, Platform::Linux],
        read_only_env: &[],
        session_meta: SessionMetaPolicy::None,
    },
    RegistryEntry {
        key: "pi",
        name: "Pi",
        icon: "pi",
        command: "pi-acp",
        args: &[],
        read_only_enforced: false,
        install_hint: "npm i -g pi-acp",
        install: InstallRecipe::Npm {
            packages: &["pi-acp"],
        },
        platforms: &[Platform::MacOs, Platform::Linux, Platform::Windows],
        read_only_env: &[],
        session_meta: SessionMetaPolicy::None,
    },
];

pub fn registry_entry_in<'a>(entries: &'a [RegistryEntry], key: &str) -> Option<&'a RegistryEntry> {
    entries.iter().find(|entry| entry.key == key)
}

pub fn registry_entry(key: &str) -> Option<&'static RegistryEntry> {
    registry_entry_in(REGISTRY, key)
}

pub fn presets_from(entries: &[RegistryEntry]) -> Vec<Engine> {
    entries
        .iter()
        .copied()
        .map(RegistryEntry::to_engine)
        .collect()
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
    pub fn read_only_env(&self) -> &'static [(&'static str, &'static str)] {
        self.registry_entry().map_or(&[], |e| e.read_only_env)
    }
    pub fn session_meta(&self, read_only: bool) -> Option<Value> {
        self.registry_entry()
            .and_then(|e| e.session_meta.build(read_only))
    }
    pub fn probe_key(&self) -> String {
        crate::http::device::hash(&json!([self.key, self.command, self.args]).to_string())
    }
}

pub fn presets() -> Vec<Engine> {
    presets_from(REGISTRY)
}

pub fn engines(config: &Config, custom: Option<&Path>) -> Result<Vec<Engine>> {
    let mut engines = presets();
    for engine in &mut engines {
        if let Some(detected) = config
            .detected
            .iter()
            .find(|found| found.command == engine.command)
        {
            engine.command = detected.path.to_string_lossy().into_owned();
        }
    }
    if let Some(custom) = custom {
        let entries: Vec<Engine> =
            serde_json::from_slice(&std::fs::read(custom)?).context("invalid engines JSON")?;
        let mut used = engines
            .iter()
            .map(|engine| engine.key.clone())
            .collect::<HashSet<_>>();
        for mut engine in entries {
            let mut key = engine.key.bytes();
            if engine.key.len() > 48
                || !key.next().is_some_and(|c| c.is_ascii_lowercase())
                || !key
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-')
                || !used.insert(engine.key.clone())
                || engine.name.trim().is_empty()
                || !Path::new(&engine.command).is_absolute()
                || engine.command.contains('\0')
                || engine.args.iter().any(|arg| arg.contains('\0'))
            {
                bail!("invalid custom engine definition: {}", engine.key);
            }
            engine.custom = true;
            engines.push(engine);
        }
    }
    Ok(engines)
}

pub struct Peer {
    child: Child,
    input: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
    next_id: u64,
    pub native_id: String,
    pub models: crate::model::Models,
    pub available_commands: Vec<String>,
    supports_skill_dirs: bool,
}

impl Peer {
    pub fn spawn(engine: &Engine, cwd: &Path, read_only: bool) -> Result<Self> {
        let mut cmd = Command::new(&engine.command);
        cmd.args(&engine.args).current_dir(cwd).kill_on_drop(true);
        crate::exec::scrub(&mut cmd, &crate::exec::gh_disabled());
        if read_only {
            for (k, v) in engine.read_only_env() {
                cmd.env(k, v);
            }
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("could not start {}", engine.name))?;
        let input = child.stdin.take().context("missing engine stdin")?;
        let lines = BufReader::new(child.stdout.take().context("missing engine stdout")?).lines();
        Ok(Self {
            child,
            input,
            lines,
            next_id: 0,
            native_id: String::new(),
            models: Default::default(),
            available_commands: Vec::new(),
            supports_skill_dirs: false,
        })
    }

    pub fn supports_additional_directories(&self) -> bool {
        self.supports_skill_dirs
    }

    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    async fn write(&mut self, mut frame: Value) -> Result<()> {
        frame["jsonrpc"] = json!("2.0");
        let mut line = serde_json::to_vec(&frame)?;
        line.push(b'\n');
        self.input.write_all(&line).await?;
        self.input.flush().await?;
        Ok(())
    }

    pub async fn cancel(&mut self) -> Result<()> {
        self.write(json!({"method":"session/cancel","params":{"sessionId":&self.native_id}}))
            .await
    }

    pub async fn call<F, Fut>(
        &mut self,
        method: &str,
        params: Value,
        mut incoming: F,
    ) -> Result<Value>
    where
        F: FnMut(Value) -> Fut,
        Fut: Future<Output = Result<Option<Value>>>,
    {
        self.next_id += 1;
        let id = json!(self.next_id.to_string());
        self.write(json!({"id":id,"method":method,"params":params}))
            .await?;
        while let Some(line) = self.lines.next_line().await? {
            if line.len() > 8 * 1024 * 1024 {
                bail!("engine ACP frame is too large");
            }
            let frame: Value = serde_json::from_str(&line).context("invalid engine ACP frame")?;
            if frame["jsonrpc"] != "2.0" {
                bail!("engine sent an invalid ACP version");
            }
            if frame["method"] == "session/update" {
                let update = &frame["params"]["update"];
                self.models.observe(update);
                self.observe_commands(update);
            }
            if frame["method"].is_string() {
                let request_id = frame.get("id").cloned();
                let result = incoming(frame).await?;
                if let Some(request_id) = request_id {
                    self.write(match result {
                        Some(result) => json!({"id":request_id,"result":result}),
                        None => json!({"id":request_id,"error":{"code":-32601,"message":"Request unsupported by this client"}}),
                    }).await?;
                }
            } else if frame["id"] == id {
                if let Some(error) = frame.get("error") {
                    bail!(
                        "{method} rejected by engine (ACP {}): {}",
                        error["code"],
                        error["message"].as_str().unwrap_or("unknown error")
                    );
                }
                self.models.observe(&frame["result"]);
                return Ok(frame["result"].clone());
            }
        }
        Err(anyhow!("engine closed stdout"))
    }

    pub async fn initialize(&mut self, _cwd: &Path, read_only: bool) -> Result<Value> {
        let params = json!({"protocolVersion":1,"clientCapabilities":{"fs":{"readTextFile":true,"writeTextFile":!read_only},"terminal":false},
            "clientInfo":{"name":"legos","version":env!("CARGO_PKG_VERSION")}});
        let result = tokio::time::timeout(
            Duration::from_secs(12),
            self.call("initialize", params, setup),
        )
        .await
        .context("initialize timed out")??;
        if result["protocolVersion"] != 1 {
            bail!("engine did not negotiate ACP v1");
        }
        self.supports_skill_dirs = result["agentCapabilities"]["sessionCapabilities"]["additionalDirectories"]
            == true
            || result["sessionCapabilities"]["additionalDirectories"] == true;
        Ok(result)
    }

    fn observe_commands(&mut self, update: &Value) {
        if update["sessionUpdate"] == "available_commands_update"
            && let Some(cmds) = update["availableCommands"].as_array()
        {
            self.available_commands = cmds
                .iter()
                .filter_map(|c| c["name"].as_str().map(ToOwned::to_owned))
                .collect();
        }
    }

    pub async fn collect_available_commands(&mut self, wait: Duration) -> Vec<String> {
        if !self.available_commands.is_empty() {
            return self.available_commands.clone();
        }
        let deadline = tokio::time::Instant::now() + wait;
        while let Ok(Ok(Some(line))) =
            tokio::time::timeout_at(deadline, self.lines.next_line()).await
        {
            if let Ok(frame) = serde_json::from_str::<Value>(&line)
                && frame["method"] == "session/update"
            {
                let update = &frame["params"]["update"];
                self.models.observe(update);
                self.observe_commands(update);
                if !self.available_commands.is_empty() {
                    break;
                }
            }
        }
        self.available_commands.clone()
    }

    pub async fn session(
        &mut self,
        engine: &Engine,
        cwd: &Path,
        read_only: bool,
        mcp: Value,
        additional_dirs: &[std::path::PathBuf],
        resume: Option<&str>,
    ) -> Result<()> {
        let mut input = json!({"cwd":cwd,"mcpServers":mcp});
        if self.supports_skill_dirs && !additional_dirs.is_empty() {
            input["additionalDirectories"] = json!(additional_dirs);
        }
        if let Some(meta) = engine.session_meta(read_only) {
            input["_meta"] = meta;
        }
        if let Some(id) = resume {
            let mut load = input.clone();
            load["sessionId"] = json!(id);
            if tokio::time::timeout(
                Duration::from_secs(12),
                self.call("session/load", load, setup),
            )
            .await
            .is_ok_and(|result| result.is_ok())
            {
                self.native_id = id.into();
                return Ok(());
            }
        }
        let result = tokio::time::timeout(
            Duration::from_secs(25),
            self.call("session/new", input, setup),
        )
        .await
        .context("session/new timed out")??;
        self.native_id = result["sessionId"]
            .as_str()
            .context("session/new returned no sessionId")?
            .into();
        Ok(())
    }
}

pub(crate) async fn setup(frame: Value) -> Result<Option<Value>> {
    Ok((frame["method"] == "session/request_permission").then(|| reject(&frame["params"])))
}

pub fn reject(params: &Value) -> Value {
    let option = params["options"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|option| {
            option["kind"]
                .as_str()
                .is_some_and(|kind| kind.starts_with("reject_"))
        });
    outcome(option.and_then(|o| o["optionId"].as_str()))
}

pub fn outcome(option: Option<&str>) -> Value {
    match option {
        Some(id) => json!({"outcome":{"outcome":"selected","optionId":id}}),
        None => json!({"outcome":{"outcome":"cancelled"}}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_lookup_returns_expected_metadata() {
        let claude = registry_entry("claude").expect("claude entry");
        assert_eq!(claude.name, "Claude Code");
        assert_eq!(claude.icon, "claude");
        assert_eq!(claude.command, "claude-agent-acp");
        assert!(claude.args.is_empty());
        assert!(claude.read_only_enforced);
        assert_eq!(
            claude.install_hint,
            "npm i -g @agentclientprotocol/claude-agent-acp"
        );
        assert_eq!(
            claude.install,
            InstallRecipe::Npm {
                packages: &["@agentclientprotocol/claude-agent-acp"],
            }
        );
        assert!(claude.read_only_env.is_empty());
        assert_eq!(
            claude.session_meta.build(true),
            Some(json!({
                "claudeCode": {
                    "options": {
                        "allowDangerouslySkipPermissions": false,
                        "settings": {
                            "permissions": {
                                "deny": ["Edit", "Write", "NotebookEdit", "Bash", "PowerShell"]
                            }
                        }
                    }
                }
            }))
        );
        assert_eq!(
            claude.session_meta.build(false),
            Some(json!({
                "claudeCode": {
                    "options": {
                        "allowDangerouslySkipPermissions": false,
                        "settings": {
                            "permissions": {
                                "ask": ["Bash", "PowerShell"]
                            }
                        }
                    }
                }
            }))
        );

        let codex = registry_entry("codex").expect("codex entry");
        assert_eq!(codex.name, "Codex");
        assert_eq!(codex.icon, "codex");
        assert_eq!(codex.command, "codex-acp");
        assert!(codex.args.is_empty());
        assert!(codex.read_only_enforced);
        assert_eq!(
            codex.install_hint,
            "npm i -g @agentclientprotocol/codex-acp"
        );
        assert_eq!(codex.read_only_env, &[("INITIAL_AGENT_MODE", "read-only")]);
        assert_eq!(codex.session_meta, SessionMetaPolicy::None);

        let agy = registry_entry("antigravity").expect("antigravity entry");
        assert_eq!(agy.name, "Antigravity");
        assert_eq!(agy.icon, "antigravity");
        assert_eq!(agy.command, "agy");
        assert_eq!(agy.args, &["acp", "--process-per-session"]);
        assert!(!agy.read_only_enforced);
        assert_eq!(agy.install_hint, "install the Antigravity CLI (agy)");
        assert!(matches!(agy.install, InstallRecipe::Tarball { .. }));
        assert_eq!(agy.platforms, &[Platform::MacOs, Platform::Linux]);

        let pi = registry_entry("pi").expect("pi entry");
        assert_eq!(pi.name, "Pi");
        assert_eq!(pi.icon, "pi");
        assert_eq!(pi.command, "pi-acp");
        assert!(pi.args.is_empty());
        assert!(!pi.read_only_enforced);
        assert_eq!(pi.install_hint, "npm i -g pi-acp");

        assert!(registry_entry("nonexistent").is_none());
    }

    #[test]
    fn presets_preserve_builtin_engines_from_registry() {
        let list = presets();
        assert_eq!(list.len(), REGISTRY.len());

        let summary: Vec<_> = list
            .iter()
            .map(|e| {
                (
                    e.id(),
                    e.key.as_str(),
                    e.name.as_str(),
                    e.command.as_str(),
                    e.args.clone(),
                    e.read_only(),
                    e.install_hint(),
                    e.custom,
                )
            })
            .collect();

        assert_eq!(
            summary,
            vec![
                (
                    "eng_claude".into(),
                    "claude",
                    "Claude Code",
                    "claude-agent-acp",
                    vec![],
                    true,
                    "npm i -g @agentclientprotocol/claude-agent-acp",
                    false,
                ),
                (
                    "eng_codex".into(),
                    "codex",
                    "Codex",
                    "codex-acp",
                    vec![],
                    true,
                    "npm i -g @agentclientprotocol/codex-acp",
                    false,
                ),
                (
                    "eng_antigravity".into(),
                    "antigravity",
                    "Antigravity",
                    "agy",
                    vec!["acp".into(), "--process-per-session".into()],
                    false,
                    "install the Antigravity CLI (agy)",
                    false,
                ),
                (
                    "eng_pi".into(),
                    "pi",
                    "Pi",
                    "pi-acp",
                    vec![],
                    false,
                    "npm i -g pi-acp",
                    false,
                ),
            ]
        );

        assert_eq!(
            list[1].read_only_env(),
            &[("INITIAL_AGENT_MODE", "read-only")]
        );
        assert!(list[0].session_meta(true).is_some());
        assert!(list[1].session_meta(true).is_none());
    }

    #[test]
    fn adding_registry_entry_requires_only_one_data_entry() {
        let test_entry = RegistryEntry {
            key: "gemini",
            name: "Gemini CLI",
            icon: "gemini",
            command: "gemini-acp",
            args: &["--acp"],
            read_only_enforced: true,
            install_hint: "npm i -g @google/gemini-cli",
            install: InstallRecipe::Script {
                url: "https://example.invalid/install.sh",
            },
            platforms: &[Platform::MacOs, Platform::Linux],
            read_only_env: &[("GEMINI_READ_ONLY", "1")],
            session_meta: SessionMetaPolicy::None,
        };
        let mut extended = REGISTRY.to_vec();
        extended.push(test_entry);

        let built = presets_from(&extended);
        assert_eq!(built.len(), REGISTRY.len() + 1);
        let gemini = built.last().expect("new engine");
        assert_eq!(gemini.id(), "eng_gemini");
        assert_eq!(gemini.command, "gemini-acp");
        assert_eq!(gemini.args, vec!["--acp"]);

        let looked_up = registry_entry_in(&extended, "gemini").expect("lookup new entry");
        assert_eq!(looked_up, &test_entry);
        assert_eq!(looked_up.read_only_env, &[("GEMINI_READ_ONLY", "1")]);
        assert_eq!(looked_up.session_meta.build(true), None);
    }

    #[test]
    fn custom_engine_defaults_and_unknown_fields_rejection() {
        let custom = Engine {
            key: "custom_eng".into(),
            name: "Custom".into(),
            command: "/usr/local/bin/custom-acp".into(),
            args: vec![],
            read_only: None,
            custom: true,
        };
        assert!(!custom.read_only());
        assert_eq!(custom.install_hint(), DEFAULT_INSTALL_HINT);
        assert!(custom.read_only_env().is_empty());
        assert_eq!(custom.session_meta(true), None);
        assert_eq!(custom.session_meta(false), None);

        let bad_json = r#"[{"key":"x","name":"X","command":"/bin/true","unknown_field":1}]"#;
        let parsed: Result<Vec<Engine>, _> = serde_json::from_str(bad_json);
        assert!(parsed.is_err());
    }
}
