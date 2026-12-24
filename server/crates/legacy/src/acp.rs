use infrastructure::process;
use std::collections::{HashSet, VecDeque};
use std::future::Future;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout};

use crate::node::Config;

const DEFAULT_INSTALL_HINT: &str = "check the executable configured on the daemon host";
const STDERR_CAP: usize = 8 * 1024;

#[derive(Debug)]
pub(crate) struct AuthRequired(pub String);

/// API key credentials for the target engine: an env var set on the engine process (and so
/// inherited by every command the agent runs) or an ACP `authenticate` request, which stays
/// inside the ACP connection. Debug formatting is always redacted so secrets can never appear in logs.
#[derive(Clone)]
pub enum EngineAuth {
    EnvVar {
        name: &'static str,
        value: String,
    },
    AcpAuthenticate {
        method_id: &'static str,
        api_key: String,
    },
}

impl std::fmt::Debug for EngineAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("EngineAuth([REDACTED])")
    }
}

impl std::fmt::Display for AuthRequired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Authentication required")?;
        if self.0.is_empty() {
            return Ok(());
        }
        write!(f, ": {}", self.0)
    }
}

impl std::error::Error for AuthRequired {}

pub enum IncomingReply {
    None,
    Result(Value),
    Error { code: i32, message: String },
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
    pub fn session_meta(&self, read_only: bool) -> Option<Value> {
        self.registry_entry()
            .and_then(|e| e.session_meta.build(read_only))
    }
    pub fn probe_key(&self) -> String {
        crate::http::device::hash(&json!([self.key, self.command, self.args]).to_string())
    }
}

pub fn presets() -> Vec<Engine> {
    REGISTRY
        .iter()
        .copied()
        .map(RegistryEntry::to_engine)
        .collect()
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
    #[cfg(unix)]
    pgid: Option<i32>,
    input: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
    stderr: Arc<Mutex<VecDeque<u8>>>,
    next_id: u64,
    pub native_id: String,
    pub models: crate::model::Models,
    pub available_commands: Vec<String>,
    supports_skill_dirs: bool,
}

#[cfg(unix)]
impl Drop for Peer {
    fn drop(&mut self) {
        if let Some(pgid) = self.pgid
            && pgid > 0
            && matches!(self.child.try_wait(), Ok(None))
        {
            // Give the process group a brief chance to exit cleanly before SIGKILL
            // so subprocesses spawned by an engine are never orphaned.
            unsafe {
                libc::kill(-pgid, libc::SIGTERM);
            }
            for _ in 0..5 {
                std::thread::sleep(Duration::from_millis(20));
                if !matches!(self.child.try_wait(), Ok(None)) {
                    return;
                }
            }
            unsafe {
                libc::kill(-pgid, libc::SIGKILL);
            }
        }
    }
}

impl Peer {
    pub fn spawn(engine: &Engine, cwd: &Path, read_only: bool) -> Result<Self> {
        Self::spawn_with_auth(engine, cwd, read_only, None)
    }

    pub fn spawn_with_auth(
        engine: &Engine,
        cwd: &Path,
        read_only: bool,
        auth: Option<&EngineAuth>,
    ) -> Result<Self> {
        let program = crate::install::resolve(&engine.command)
            .unwrap_or_else(|| engine.command.clone().into());
        let mut cmd = process::command(program);
        cmd.args(&engine.args)
            .env("PATH", crate::install::spawn_path())
            .envs(engine.env().iter().copied())
            .current_dir(cwd)
            .kill_on_drop(true);
        #[cfg(unix)]
        cmd.process_group(0);
        crate::exec::scrub(&mut cmd, &crate::exec::gh_disabled());
        if read_only {
            for (k, v) in engine.read_only_env() {
                cmd.env(k, v);
            }
        }
        if let Some(EngineAuth::EnvVar { name, value }) = auth {
            cmd.env(name, value);
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("could not start {}", engine.name))?;
        #[cfg(unix)]
        let pgid = child.id().and_then(|id| i32::try_from(id).ok());
        let input = child.stdin.take().context("missing engine stdin")?;
        let lines = BufReader::new(child.stdout.take().context("missing engine stdout")?).lines();
        let stderr = Arc::new(Mutex::new(VecDeque::new()));
        if let Some(err) = child.stderr.take() {
            let buf = stderr.clone();
            laravel::task::spawn(async move {
                let mut reader = BufReader::new(err);
                let mut line = Vec::new();
                loop {
                    line.clear();
                    match (&mut reader)
                        .take(64 * 1024)
                        .read_until(b'\n', &mut line)
                        .await
                    {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            let redacted = redact_secrets(&String::from_utf8_lossy(&line));
                            if let Ok(mut guard) = buf.lock() {
                                push_ring(&mut guard, redacted.as_bytes(), STDERR_CAP);
                            }
                        }
                    }
                }
            });
        }
        Ok(Self {
            child,
            #[cfg(unix)]
            pgid,
            input,
            lines,
            stderr,
            next_id: 0,
            native_id: String::new(),
            models: Default::default(),
            available_commands: Vec::new(),
            supports_skill_dirs: false,
        })
    }

    pub fn stderr_tail(&self) -> Option<String> {
        let bytes: Vec<u8> = {
            let guard = self.stderr.lock().ok()?;
            if guard.is_empty() {
                return None;
            }
            guard.iter().copied().collect()
        };
        let raw = String::from_utf8_lossy(&bytes);
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let redacted = redact_secrets(trimmed);
        if redacted.len() <= STDERR_CAP {
            return Some(redacted);
        }
        let mut start = redacted.len() - STDERR_CAP;
        while !redacted.is_char_boundary(start) {
            start += 1;
        }
        Some(redacted[start..].to_owned())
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

    pub async fn call<F, Fut>(&mut self, method: &str, params: Value, incoming: F) -> Result<Value>
    where
        F: FnMut(Value) -> Fut,
        Fut: Future<Output = Result<IncomingReply>>,
    {
        self.call_with_idle_timeout(method, params, None, incoming)
            .await
    }

    pub async fn call_with_idle_timeout<F, Fut>(
        &mut self,
        method: &str,
        params: Value,
        idle_timeout: Option<Duration>,
        mut incoming: F,
    ) -> Result<Value>
    where
        F: FnMut(Value) -> Fut,
        Fut: Future<Output = Result<IncomingReply>>,
    {
        self.next_id += 1;
        let id = json!(self.next_id.to_string());
        self.write(json!({"id":id,"method":method,"params":params}))
            .await?;
        let mut active_tools: HashSet<String> = HashSet::new();
        loop {
            let next = match idle_timeout.filter(|_| active_tools.is_empty()) {
                Some(limit) => tokio::time::timeout(limit, self.lines.next_line())
                    .await
                    .map_err(|_| {
                        anyhow!("engine became inactive for {limit:?} during {method}")
                    })??,
                None => self.lines.next_line().await?,
            };
            let Some(line) = next else {
                break;
            };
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
                if matches!(
                    update["sessionUpdate"].as_str(),
                    Some("tool_call" | "tool_call_update")
                ) && let Some(tool_id) = update["toolCallId"].as_str()
                    && !tool_id.is_empty()
                {
                    if matches!(
                        update["status"].as_str(),
                        Some("completed" | "failed" | "cancelled" | "error")
                    ) {
                        active_tools.remove(tool_id);
                    } else {
                        active_tools.insert(tool_id.to_owned());
                    }
                }
            }
            if frame["method"].is_string() {
                let request_id = frame.get("id").cloned();
                let result = incoming(frame).await?;
                if let Some(request_id) = request_id {
                    self.write(match result {
                        IncomingReply::Result(result) => json!({"id":request_id,"result":result}),
                        IncomingReply::Error { code, message } => {
                            json!({"id":request_id,"error":{"code":code,"message":message}})
                        }
                        IncomingReply::None => json!({"id":request_id,"error":{"code":-32601,"message":"Request unsupported by this client"}}),
                    }).await?;
                }
            } else if frame["id"] == id {
                if let Some(error) = frame.get("error") {
                    if method == "session/new" && error["code"] == -32000 {
                        return Err(AuthRequired(redact_secrets(
                            error["message"].as_str().unwrap_or_default(),
                        ))
                        .into());
                    }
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

    pub async fn authenticate(&mut self, auth: Option<&EngineAuth>) -> Result<()> {
        let Some(EngineAuth::AcpAuthenticate { method_id, api_key }) = auth else {
            return Ok(());
        };
        let params = json!({
            "methodId": method_id,
            "_meta": { "apiKey": api_key }
        });
        tokio::time::timeout(
            Duration::from_secs(12),
            self.call("authenticate", params, setup),
        )
        .await
        .map_err(|_| anyhow!("engine authentication timed out"))?
        .map_err(|err| anyhow!("{}", redact_secrets(&err.to_string())))?;
        Ok(())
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

fn push_ring(ring: &mut VecDeque<u8>, data: &[u8], cap: usize) {
    if data.len() >= cap {
        ring.clear();
        ring.extend(&data[data.len() - cap..]);
        return;
    }
    let overflow = ring.len().saturating_add(data.len()).saturating_sub(cap);
    if overflow > 0 {
        ring.drain(..overflow);
    }
    ring.extend(data);
}

fn is_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'+' | b'/' | b'=' | b'~')
}

fn is_env_value_byte(b: u8) -> bool {
    !b.is_ascii_whitespace() && !matches!(b, b'"' | b'\'' | b',' | b';' | b')' | b']' | b'}')
}

pub(crate) fn redact_secrets(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        let rest = &input[i..];
        let at_word_start =
            i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');

        if at_word_start && rest.len() > 7 && bytes[i..i + 7].eq_ignore_ascii_case(b"bearer ") {
            let mut j = i + 7;
            while j < bytes.len() && bytes[j] == b' ' {
                j += 1;
            }
            let start = j;
            while j < bytes.len() && is_token_byte(bytes[j]) {
                j += 1;
            }
            if j > start {
                out.push_str(&input[i..start]);
                out.push_str("[REDACTED]");
                i = j;
                continue;
            }
        }

        if rest.starts_with("://") {
            let mut j = i + 3;
            while j < bytes.len()
                && !bytes[j].is_ascii_whitespace()
                && !matches!(
                    bytes[j],
                    b'/' | b'?' | b'#' | b'"' | b'\'' | b'@' | b'<' | b'>'
                )
            {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'@' && bytes[i + 3..j].contains(&b':') {
                out.push_str("://[redacted]@");
                i = j + 1;
                continue;
            }
        }

        let at_flag_start = i == 0
            || !(bytes[i - 1].is_ascii_alphanumeric()
                || bytes[i - 1] == b'_'
                || bytes[i - 1] == b'-');
        if at_flag_start
            && let Some(flag) = ["--api-key", "--token"].iter().find(|f| {
                rest.len() > f.len() && bytes[i..i + f.len()].eq_ignore_ascii_case(f.as_bytes())
            })
        {
            let k = i + flag.len();
            if bytes[k] == b'=' || bytes[k] == b' ' || bytes[k] == b'\t' {
                let mut v = k + 1;
                if bytes[k] != b'=' {
                    while v < bytes.len() && (bytes[v] == b' ' || bytes[v] == b'\t') {
                        v += 1;
                    }
                }
                let sep_end = v;
                let quote = if v < bytes.len() && matches!(bytes[v], b'"' | b'\'') {
                    let q = bytes[v];
                    v += 1;
                    Some(q)
                } else {
                    None
                };
                let val_start = v;
                if let Some(q) = quote {
                    while v < bytes.len() && bytes[v] != q && bytes[v] != b'\n' {
                        v += 1;
                    }
                    if v < bytes.len() && bytes[v] == q {
                        v += 1;
                    }
                } else if !input[v..].starts_with("--") {
                    while v < bytes.len() && is_env_value_byte(bytes[v]) {
                        v += 1;
                    }
                }
                if v > val_start {
                    out.push_str(&input[i..sep_end]);
                    out.push_str("[REDACTED]");
                    i = v;
                    continue;
                }
            }
        }

        if at_word_start
            && rest.len() >= 20
            && rest.starts_with("AKIA")
            && bytes[i + 4..i + 20]
                .iter()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            && (i + 20 == bytes.len()
                || !(bytes[i + 20].is_ascii_alphanumeric() || bytes[i + 20] == b'_'))
        {
            out.push_str("[REDACTED]");
            i += 20;
            continue;
        }

        if at_word_start
            && let Some(prefix) = ["sk-", "ghp_", "gho_", "xoxb-", "AIza"]
                .iter()
                .find(|p| rest.starts_with(**p))
        {
            let mut j = i + prefix.len();
            while j < bytes.len() && is_token_byte(bytes[j]) {
                j += 1;
            }
            if j > i + prefix.len() {
                out.push_str("[REDACTED]");
                i = j;
                continue;
            }
        }

        if at_word_start && (bytes[i].is_ascii_uppercase() || bytes[i] == b'_') {
            let mut k = i;
            while k < bytes.len()
                && (bytes[k].is_ascii_uppercase() || bytes[k].is_ascii_digit() || bytes[k] == b'_')
            {
                k += 1;
            }
            let key = &input[i..k];
            if k < bytes.len()
                && bytes[k] == b'='
                && (key.ends_with("_API_KEY")
                    || key.ends_with("_TOKEN")
                    || key.ends_with("_SECRET")
                    || key.ends_with("_PASSWORD")
                    || key == "API_KEY"
                    || key == "TOKEN"
                    || key == "SECRET"
                    || key == "PASSWORD")
            {
                let mut v = k + 1;
                let quote = if v < bytes.len() && matches!(bytes[v], b'"' | b'\'') {
                    let q = bytes[v];
                    v += 1;
                    Some(q)
                } else {
                    None
                };
                let val_start = v;
                if let Some(q) = quote {
                    while v < bytes.len() && bytes[v] != q && bytes[v] != b'\n' {
                        v += 1;
                    }
                    if v < bytes.len() && bytes[v] == q {
                        v += 1;
                    }
                } else {
                    while v < bytes.len() && is_env_value_byte(bytes[v]) {
                        v += 1;
                    }
                }
                if v > val_start {
                    out.push_str(&input[i..=k]);
                    out.push_str("[REDACTED]");
                    i = v;
                    continue;
                }
            }
        }

        let ch = rest.chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub(crate) async fn setup(frame: Value) -> Result<IncomingReply> {
    Ok(if frame["method"] == "session/request_permission" {
        IncomingReply::Result(reject(&frame["params"]))
    } else {
        IncomingReply::None
    })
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
    fn claude_session_meta_and_codex_env_match_legacy_behavior() {
        let claude = registry_entry("claude").expect("claude entry");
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
        assert_eq!(codex.read_only_env, &[("INITIAL_AGENT_MODE", "read-only")]);
        assert_eq!(codex.session_meta, SessionMetaPolicy::None);
        assert!(registry_entry("nonexistent").is_none());
    }

    #[test]
    fn presets_preserve_builtin_engines_from_registry() {
        let list = presets();
        assert_eq!(list.len(), REGISTRY.len());
        assert_eq!(list[0].id(), "eng_claude");
        assert!(list[0].read_only());
        assert_eq!(
            list[0].install_hint(),
            "npm i -g @agentclientprotocol/claude-agent-acp"
        );
        assert_eq!(list[1].id(), "eng_codex");
        assert!(list[1].read_only());
        assert_eq!(
            list[1].read_only_env(),
            &[("INITIAL_AGENT_MODE", "read-only")]
        );
        assert_eq!(list[2].id(), "eng_antigravity");
        assert!(!list[2].read_only());
        assert_eq!(list[2].args, vec!["acp", "--process-per-session"]);
        assert_eq!(list[3].id(), "eng_pi");
        assert!(!list[3].read_only());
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

    #[test]
    fn redact_secrets_scrubs_tokens_and_preserves_normal_text() {
        let input = "Authorization: Bearer eyJhbGci.payload-123_45\n\
                     openai sk-proj-abc123XYZ\n\
                     gh ghp_0123456789abcdef and gho_fedcba9876543210\n\
                     slack xoxb-1234-5678-abcd\n\
                     OPENAI_API_KEY=secret_val_1 ANTHROPIC_API_KEY=\"quoted-secret\"\n\
                     GH_TOKEN=ghp_inline_tok\n\
                     task-manager disk-usage /tmp/foo/bar";
        let out = redact_secrets(input);
        assert!(out.contains("Authorization: Bearer [REDACTED]"), "{out}");
        assert!(out.contains("openai [REDACTED]"), "{out}");
        assert!(out.contains("gh [REDACTED] and [REDACTED]"), "{out}");
        assert!(out.contains("slack [REDACTED]"), "{out}");
        assert!(out.contains("OPENAI_API_KEY=[REDACTED]"), "{out}");
        assert!(out.contains("ANTHROPIC_API_KEY=[REDACTED]"), "{out}");
        assert!(out.contains("GH_TOKEN=[REDACTED]"), "{out}");
        assert!(
            out.contains("task-manager disk-usage /tmp/foo/bar"),
            "{out}"
        );
        for leaked in [
            "eyJhbGci",
            "sk-proj-abc123XYZ",
            "ghp_0123456789abcdef",
            "gho_fedcba9876543210",
            "xoxb-1234-5678-abcd",
            "secret_val_1",
            "quoted-secret",
            "ghp_inline_tok",
        ] {
            assert!(!out.contains(leaked), "leaked {leaked} in {out}");
        }
    }

    #[test]
    fn redact_secrets_scrubs_aws_url_cli_flags_and_secret_env_vars() {
        let input = "aws AKIAIOSFODNN7EXAMPLE\n\
                     url https://alice:s3cr3tpw@git.example.com/org/repo.git\n\
                     cli --api-key my_secret_key --token=tok_xyz_99 --api-key=\"quoted_key\"\n\
                     env DB_PASSWORD=pg_pass_1 APP_SECRET='top_secret' PASSWORD=rawpass\n\
                     safe https://git.example.com/org/repo.git AKIA_SHORT";
        let out = redact_secrets(input);
        assert!(out.contains("aws [REDACTED]"), "{out}");
        assert!(
            out.contains("url https://[redacted]@git.example.com/org/repo.git"),
            "{out}"
        );
        assert!(
            out.contains("cli --api-key [REDACTED] --token=[REDACTED] --api-key=[REDACTED]"),
            "{out}"
        );
        assert!(
            out.contains("env DB_PASSWORD=[REDACTED] APP_SECRET=[REDACTED] PASSWORD=[REDACTED]"),
            "{out}"
        );
        assert!(
            out.contains("safe https://git.example.com/org/repo.git AKIA_SHORT"),
            "{out}"
        );
        for leaked in [
            "AKIAIOSFODNN7EXAMPLE",
            "alice:s3cr3tpw",
            "my_secret_key",
            "tok_xyz_99",
            "quoted_key",
            "pg_pass_1",
            "top_secret",
            "rawpass",
        ] {
            assert!(!out.contains(leaked), "leaked {leaked} in {out}");
        }
    }

    #[cfg(unix)]
    fn sh_engine(script: &str) -> Engine {
        Engine {
            key: "sh_test".into(),
            name: "ShTest".into(),
            command: "/bin/sh".into(),
            args: vec!["-c".into(), script.into()],
            read_only: None,
            custom: true,
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn peer_stderr_ring_buffer_caps_at_8kib_and_redacts_secrets() {
        crate::store::in_app(async || {
            let tmp = tempfile::tempdir().unwrap();
            // Write > 10 KiB to stderr: a marker prefix, 9 KiB of padding, and secret-bearing tail.
            let script = "printf 'OLDEST_MARKER ' >&2; \
                          head -c 9216 /dev/zero | tr '\\0' 'x' >&2; \
                          printf '\\nERR Bearer tok_abc123 sk-live-9999 OPENAI_API_KEY=s3cr3t\\n' >&2";
            let peer = Peer::spawn(&sh_engine(script), tmp.path(), false).unwrap();
            let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
            let tail = loop {
                if let Some(t) = peer.stderr_tail()
                    && t.contains("ERR Bearer [REDACTED]")
                {
                    break t;
                }
                assert!(
                    tokio::time::Instant::now() < deadline,
                    "timed out waiting for stderr tail: {:?}",
                    peer.stderr_tail()
                );
                tokio::time::sleep(Duration::from_millis(20)).await;
            };
            assert!(
                tail.len() <= STDERR_CAP,
                "tail exceeded 8 KiB: {}",
                tail.len()
            );
            assert!(
                !tail.contains("OLDEST_MARKER"),
                "oldest bytes should be evicted"
            );
            assert!(tail.contains("ERR Bearer [REDACTED] [REDACTED] OPENAI_API_KEY=[REDACTED]"));
            assert!(!tail.contains("tok_abc123"));
            assert!(!tail.contains("sk-live-9999"));
            assert!(!tail.contains("s3cr3t"));
        })
        .await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn peer_call_inactivity_timeout_fires_and_resets_on_frames() {
        crate::store::in_app(async || {
            let tmp = tempfile::tempdir().unwrap();

            // 1. Silent peer triggers inactivity timeout promptly.
            let mut silent =
                Peer::spawn(&sh_engine("read line; sleep 5"), tmp.path(), false).unwrap();
            let started = std::time::Instant::now();
            let err = silent
                .call_with_idle_timeout(
                    "session/prompt",
                    json!({}),
                    Some(Duration::from_millis(120)),
                    setup,
                )
                .await
                .unwrap_err();
            assert!(
                err.to_string().contains("inactive"),
                "expected inactivity error, got: {err}"
            );
            assert!(
                started.elapsed() < Duration::from_secs(2),
                "inactivity timeout took too long: {:?}",
                started.elapsed()
            );

            // 2. Peer emitting periodic frames resets the idle timer and succeeds even when total > idle.
            let chatty_script = r#"read line
sleep 0.2
printf '{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk"}}}\n'
sleep 0.2
printf '{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk"}}}\n'
sleep 0.2
printf '{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk"}}}\n'
sleep 0.2
printf '{"jsonrpc":"2.0","id":"1","result":{"stopReason":"end_turn"}}\n'
"#;
            let mut chatty = Peer::spawn(&sh_engine(chatty_script), tmp.path(), false).unwrap();
            let res = chatty
                .call_with_idle_timeout(
                    "session/prompt",
                    json!({}),
                    Some(Duration::from_millis(500)),
                    setup,
                )
                .await
                .expect("frames should reset inactivity timer");
            assert_eq!(res["stopReason"], "end_turn");
        })
        .await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn peer_call_pauses_idle_timeout_during_active_tool_call() {
        crate::store::in_app(async || {
            let tmp = tempfile::tempdir().unwrap();

            // 1. Silent period during an active tool_call longer than idle_timeout succeeds.
            let tool_script = r#"read line
printf '{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"tc_1","status":"in_progress"}}}\n'
sleep 0.25
printf '{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":"tc_1","status":"completed"}}}\n'
printf '{"jsonrpc":"2.0","id":"1","result":{"stopReason":"end_turn"}}\n'
"#;
            let mut active = Peer::spawn(&sh_engine(tool_script), tmp.path(), false).unwrap();
            let res = active
                .call_with_idle_timeout(
                    "session/prompt",
                    json!({}),
                    Some(Duration::from_millis(100)),
                    setup,
                )
                .await
                .expect("active tool_call should pause idle timeout");
            assert_eq!(res["stopReason"], "end_turn");

            // 2. After tool_call completes, hanging silently still trips the idle timeout.
            let hang_after_tool = r#"read line
printf '{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"tc_2","status":"in_progress"}}}\n'
printf '{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":"tc_2","status":"completed"}}}\n'
sleep 5
"#;
            let mut hung = Peer::spawn(&sh_engine(hang_after_tool), tmp.path(), false).unwrap();
            let started = std::time::Instant::now();
            let err = hung
                .call_with_idle_timeout(
                    "session/prompt",
                    json!({}),
                    Some(Duration::from_millis(100)),
                    setup,
                )
                .await
                .unwrap_err();
            assert!(
                err.to_string().contains("inactive"),
                "expected inactivity error after tool completion, got: {err}"
            );
            assert!(
                started.elapsed() < Duration::from_secs(2),
                "inactivity timeout took too long: {:?}",
                started.elapsed()
            );
        })
        .await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn peer_sends_real_jsonrpc_error_for_denied_fs_requests() {
        crate::store::in_app(async || {
            let tmp = tempfile::tempdir().unwrap();
            let script = r#"read req
printf '{"jsonrpc":"2.0","id":"fs1","method":"fs/read_text_file","params":{"path":"/etc/passwd"}}\n'
read reply1
printf '{"jsonrpc":"2.0","id":"fs2","method":"fs/write_text_file","params":{"path":"out.txt","content":"hi"}}\n'
read reply2
printf '{"jsonrpc":"2.0","id":"1","result":{"r1":%s,"r2":%s}}\n' "$reply1" "$reply2"
"#;
            let mut peer = Peer::spawn(&sh_engine(script), tmp.path(), true).unwrap();
            let cwd = tmp.path().to_path_buf();
            let res = peer
                .call("session/prompt", json!({}), move |frame| {
                    let cwd = cwd.clone();
                    async move {
                        let method = frame["method"].as_str().unwrap_or("");
                        if matches!(method, "fs/read_text_file" | "fs/write_text_file") {
                            return Ok(
                                match crate::turn::file_request(&cwd, method, &frame["params"], true)
                                    .await
                                {
                                    Ok(v) => IncomingReply::Result(v),
                                    Err(e) => IncomingReply::Error {
                                        code: -32000,
                                        message: e.to_string(),
                                    },
                                },
                            );
                        }
                        Ok(IncomingReply::None)
                    }
                })
                .await
                .unwrap();

            assert_eq!(res["r1"]["error"]["code"], -32000, "r1: {res}");
            assert!(
                res["r1"]["error"]["message"]
                    .as_str()
                    .unwrap_or("")
                    .contains("path outside workspace"),
                "r1: {res}"
            );
            assert_eq!(res["r2"]["error"]["code"], -32000, "r2: {res}");
            assert!(
                res["r2"]["error"]["message"]
                    .as_str()
                    .unwrap_or("")
                    .contains("write not allowed"),
                "r2: {res}"
            );
        })
        .await;
    }
}
