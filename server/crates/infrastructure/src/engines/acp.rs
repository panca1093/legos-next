//! The Agent Client Protocol: starting an engine and talking to it.

use std::collections::{HashSet, VecDeque};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout};

use domain::engines::SessionMetaPolicy;
pub use domain::engines::{Engine, Install, presets};

pub use super::far::{Far, Heard, Hold};
pub use super::redact::redact_secrets;
use super::{install, models::Models};
use crate::process;
use crate::security::token_hash;

const STDERR_CAP: usize = 8 * 1024;

#[derive(Debug)]
pub struct AuthRequired(pub String);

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

/// How a session is told what it may do, for an engine that takes this in `_meta`.
pub fn session_meta(engine: &Engine, read_only: bool) -> Option<Value> {
    match engine.registry_entry()?.session_meta {
        SessionMetaPolicy::None => None,
        SessionMetaPolicy::ClaudePermissions {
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

/// Names an engine together with its command, so that a changed command is tested again.
pub fn probe_key(engine: &Engine) -> String {
    token_hash(&json!([engine.key, engine.command, engine.args]).to_string())
}

/// The engines of the registry, where they were found on this machine, and custom ones from a file.
pub fn engines(detected: &[(String, PathBuf)], custom: Option<&Path>) -> Result<Vec<Engine>> {
    let mut engines = presets();
    for engine in &mut engines {
        if let Some((_, path)) = detected
            .iter()
            .find(|(command, _)| *command == engine.command)
        {
            engine.command = path.to_string_lossy().into_owned();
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

struct Own {
    child: Child,
    pgid: Option<i32>,
    input: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
}

enum Ends {
    Own(Box<Own>),
    Far(Far),
}

struct Said {
    line: String,
    answered: bool,
    at: Option<i64>,
}

pub struct Peer {
    ends: Ends,
    /// The number of the last line that was read.
    heard: Arc<AtomicU64>,
    stderr: Arc<Mutex<VecDeque<u8>>>,
    next_id: u64,
    /// When the engine answered its request or ended, if the host tells.
    done_at: Option<i64>,
    pub native_id: String,
    pub models: Models,
    pub available_commands: Vec<String>,
    supports_skill_dirs: bool,
    /// Tools that worked when an earlier server stopped.
    active_tools: HashSet<String>,
}

impl Drop for Peer {
    fn drop(&mut self) {
        let (child, pgid) = match &mut self.ends {
            Ends::Own(own) => (&mut own.child, &own.pgid),
            Ends::Far(far) => return far.hold.let_go(),
        };
        if let Some(pgid) = *pgid
            && pgid > 0
            && matches!(child.try_wait(), Ok(None))
        {
            // Give the process group a brief chance to exit cleanly before SIGKILL
            // so subprocesses spawned by an engine are never orphaned.
            unsafe {
                libc::kill(-pgid, libc::SIGTERM);
            }
            for _ in 0..5 {
                std::thread::sleep(Duration::from_millis(20));
                if !matches!(child.try_wait(), Ok(None)) {
                    return;
                }
            }
            unsafe {
                libc::kill(-pgid, libc::SIGKILL);
            }
        }
    }
}

/// What starts an engine: its program, its folder and all that it may know.
pub fn command(
    engine: &Engine,
    cwd: &Path,
    read_only: bool,
    auth: Option<&EngineAuth>,
) -> tokio::process::Command {
    let program =
        install::resolve(&engine.command).unwrap_or_else(|| engine.command.clone().into());
    let mut cmd = process::command(program);
    cmd.args(&engine.args)
        .env("PATH", install::spawn_path())
        .envs(engine.env().iter().copied())
        .current_dir(cwd)
        .kill_on_drop(true)
        .process_group(0);
    process::scrub(&mut cmd, &process::gh_disabled());
    if read_only {
        for (k, v) in engine.read_only_env() {
            cmd.env(k, v);
        }
    }
    if let Some(EngineAuth::EnvVar { name, value }) = auth {
        cmd.env(name, value);
    }
    cmd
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
        let mut child = command(engine, cwd, read_only, auth)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("could not start {}", engine.name))?;
        let pgid = child.id().and_then(|id| i32::try_from(id).ok());
        let input = child.stdin.take().context("missing engine stdin")?;
        let lines = BufReader::new(child.stdout.take().context("missing engine stdout")?).lines();
        let err = child.stderr.take();
        let peer = Self::new(Ends::Own(Box::new(Own {
            child,
            pgid,
            input,
            lines,
        })));
        if let Some(err) = err {
            let buf = peer.stderr.clone();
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
                        Ok(_) => complain(&buf, &String::from_utf8_lossy(&line)),
                    }
                }
            });
        }
        Ok(peer)
    }

    pub fn far(far: Far) -> Self {
        Self::new(Ends::Far(far))
    }

    fn new(ends: Ends) -> Self {
        Self {
            ends,
            heard: Arc::default(),
            stderr: Arc::default(),
            next_id: 0,
            done_at: None,
            native_id: String::new(),
            models: Default::default(),
            available_commands: Vec::new(),
            supports_skill_dirs: false,
            active_tools: HashSet::new(),
        }
    }

    /// Outlives this server, when it does.
    pub fn hold(&self) -> Option<Arc<dyn Hold>> {
        match &self.ends {
            Ends::Own(_) => None,
            Ends::Far(far) => Some(far.hold.clone()),
        }
    }

    /// The turn is over and saved.
    pub fn rest(&self) {
        if let Ends::Far(far) = &self.ends {
            far.hold.rest();
            far.hold.saved(self.heard.load(Ordering::Relaxed));
        }
    }

    pub fn done_at(&self) -> Option<i64> {
        self.done_at
    }

    /// The number of the last line that was read, also while it is worked on.
    pub fn heard(&self) -> Arc<AtomicU64> {
        self.heard.clone()
    }

    async fn next_line(&mut self) -> Result<Option<Said>> {
        let far = match &mut self.ends {
            Ends::Own(own) => {
                self.heard.fetch_add(1, Ordering::Relaxed);
                return Ok(own.lines.next_line().await?.map(|line| Said {
                    line,
                    answered: false,
                    at: None,
                }));
            }
            Ends::Far(far) => far,
        };
        loop {
            match far.heard.recv().await {
                // An earlier server has saved it.
                Some(Heard::Line { number, .. })
                    if number <= self.heard.load(Ordering::Relaxed) => {}
                Some(Heard::Line {
                    number,
                    line,
                    answered,
                    at,
                }) => {
                    self.heard.store(number, Ordering::Relaxed);
                    return Ok(Some(Said { line, answered, at }));
                }
                Some(Heard::Complaint(text)) => complain(&self.stderr, &text),
                Some(Heard::Ended(at)) => self.done_at = at,
                // The next server tells how it went.
                None if far.hold.leaving() => std::future::pending().await,
                None if far.hold.lost() => {
                    bail!("the background host ended, and the engine with it")
                }
                None => return Ok(None),
            }
        }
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
        match &mut self.ends {
            Ends::Own(own) => matches!(own.child.try_wait(), Ok(None)),
            Ends::Far(far) => !far.heard.is_closed(),
        }
    }

    async fn write(&mut self, frame: Value) -> Result<()> {
        self.write_as(frame, None, None).await
    }

    async fn write_as(
        &mut self,
        mut frame: Value,
        answers: Option<u64>,
        note: Option<String>,
    ) -> Result<()> {
        frame["jsonrpc"] = json!("2.0");
        let mut line = serde_json::to_string(&frame)?;
        match &mut self.ends {
            Ends::Own(own) => {
                line.push('\n');
                own.input.write_all(line.as_bytes()).await?;
                own.input.flush().await?;
            }
            Ends::Far(far) => far.hold.say(line, answers, note),
        }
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
        incoming: F,
    ) -> Result<Value>
    where
        F: FnMut(Value) -> Fut,
        Fut: Future<Output = Result<IncomingReply>>,
    {
        let id = self.ask(method, params, None).await?;
        self.listen(&id, method, idle_timeout, incoming).await
    }

    /// Sends a request and returns its id. `turn` lets the engine go on without this server.
    pub async fn ask(&mut self, method: &str, params: Value, turn: Option<&str>) -> Result<String> {
        self.next_id += 1;
        let id = self.next_id.to_string();
        let frame = json!({"id":id,"method":method,"params":params});
        self.write_as(frame, None, turn.map(str::to_owned)).await?;
        Ok(id)
    }

    /// The id that the next request gets.
    pub fn next_request(&self) -> String {
        (self.next_id + 1).to_string()
    }

    /// Goes on after what an earlier server has saved.
    pub fn go_on(&mut self, heard: u64, active_tools: HashSet<String>) {
        self.heard.store(heard, Ordering::Relaxed);
        self.active_tools = active_tools;
    }

    /// Takes in what the engine does until it answers the request `id`.
    pub async fn listen<F, Fut>(
        &mut self,
        id: &str,
        method: &str,
        idle_timeout: Option<Duration>,
        mut incoming: F,
    ) -> Result<Value>
    where
        F: FnMut(Value) -> Fut,
        Fut: Future<Output = Result<IncomingReply>>,
    {
        let mut active_tools = std::mem::take(&mut self.active_tools);
        loop {
            let next = match idle_timeout.filter(|_| active_tools.is_empty()) {
                Some(limit) => tokio::time::timeout(limit, self.next_line())
                    .await
                    .map_err(|_| {
                        anyhow!("engine became inactive for {limit:?} during {method}")
                    })??,
                None => self.next_line().await?,
            };
            let Some(Said { line, answered, at }) = next else {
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
                if request_id.is_some() && answered {
                    continue;
                }
                let asked = self.heard.load(Ordering::Relaxed);
                let result = incoming(frame).await?;
                if let Some(request_id) = request_id {
                    let reply = match result {
                        IncomingReply::Result(result) => json!({"id":request_id,"result":result}),
                        IncomingReply::Error { code, message } => {
                            json!({"id":request_id,"error":{"code":code,"message":message}})
                        }
                        IncomingReply::None => {
                            json!({"id":request_id,"error":{"code":-32601,"message":"Request unsupported by this client"}})
                        }
                    };
                    self.write_as(reply, Some(asked), None).await?;
                }
            } else if frame["id"] == *id {
                self.done_at = at;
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
        // `{}` is what the protocol says; `true` was all that counted before.
        self.supports_skill_dirs = [&result["agentCapabilities"], &result]
            .map(|caps| &caps["sessionCapabilities"]["additionalDirectories"])
            .iter()
            .any(|dirs| dirs.is_object() || **dirs == true);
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
        while let Ok(Ok(Some(Said { line, .. }))) =
            tokio::time::timeout_at(deadline, self.next_line()).await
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
        if let Some(meta) = session_meta(engine, read_only) {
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

fn complain(ring: &Mutex<VecDeque<u8>>, text: &str) {
    if let Ok(mut ring) = ring.lock() {
        push_ring(&mut ring, redact_secrets(text).as_bytes(), STDERR_CAP);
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

pub async fn setup(frame: Value) -> Result<IncomingReply> {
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

/// Starts an engine, opens an empty session, and returns it with its capabilities and timings.
pub async fn probe(
    engine: &Engine,
    path: &Path,
    skill_dirs: &[PathBuf],
) -> Result<(Peer, Value, Value)> {
    probe_with_auth(engine, path, skill_dirs, None).await
}

pub async fn probe_with_auth(
    engine: &Engine,
    path: &Path,
    skill_dirs: &[PathBuf],
    auth: Option<&EngineAuth>,
) -> Result<(Peer, Value, Value)> {
    let at = Instant::now();
    let mut peer = Peer::spawn_with_auth(engine, path, false, auth)?;
    let spawn = at.elapsed().as_millis();
    let at = Instant::now();
    let caps = peer.initialize(path, false).await?;
    peer.authenticate(auth).await?;
    let timings = json!({"spawn": spawn, "initialize": at.elapsed().as_millis()});
    let dirs = if peer.supports_additional_directories() {
        skill_dirs
    } else {
        &[]
    };
    peer.session(engine, path, false, json!([]), dirs, None)
        .await?;
    Ok((peer, caps, timings))
}

#[cfg(test)]
mod tests {
    use domain::engines::{REGISTRY, registry_entry};

    use super::*;

    /// Runs a test body where background tasks may start.
    async fn in_app<F: Future<Output = ()>>(body: impl FnOnce() -> F) {
        let app = laravel::prelude::Application::configure()
            .try_create()
            .unwrap();
        app.boot().await.unwrap();
        app.scope(async || body().await).await;
    }

    #[test]
    fn claude_session_meta_and_codex_env_match_legacy_behavior() {
        let claude = registry_entry("claude").expect("claude entry");
        assert!(claude.read_only_env.is_empty());
        assert_eq!(
            session_meta(&claude.to_engine(), true),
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
            session_meta(&claude.to_engine(), false),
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
        assert_eq!(
            custom.install_hint(),
            "check the executable configured on the daemon host"
        );
        assert!(custom.read_only_env().is_empty());
        assert_eq!(session_meta(&custom, true), None);
        assert_eq!(session_meta(&custom, false), None);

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
        in_app(async || {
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
        in_app(async || {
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
        in_app(async || {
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
}
