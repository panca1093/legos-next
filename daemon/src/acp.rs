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
    pub fn read_only(&self) -> bool {
        self.read_only
            .unwrap_or(matches!(self.key.as_str(), "claude" | "codex"))
    }
    pub fn install_hint(&self) -> &'static str {
        match self.key.as_str() {
            "claude" => "npm i -g @agentclientprotocol/claude-agent-acp",
            "codex" => "npm i -g @agentclientprotocol/codex-acp",
            "antigravity" => "install the Antigravity CLI (agy)",
            "pi" => "npm i -g pi-acp",
            _ => "check the executable configured on the daemon host",
        }
    }
    pub fn probe_key(&self) -> String {
        crate::http::device::hash(&json!([self.key, self.command, self.args]).to_string())
    }
}

pub fn presets() -> Vec<Engine> {
    [
        ("claude", "Claude Code", "claude-agent-acp", &[][..]),
        ("codex", "Codex", "codex-acp", &[][..]),
        (
            "antigravity",
            "Antigravity",
            "agy",
            &["acp", "--process-per-session"][..],
        ),
        ("pi", "Pi", "pi-acp", &[][..]),
    ]
    .into_iter()
    .map(|(key, name, command, args)| Engine {
        key: key.into(),
        name: name.into(),
        command: command.into(),
        args: args.iter().map(|a| (*a).into()).collect(),
        read_only: None,
        custom: false,
    })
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
        if read_only && engine.key == "codex" {
            cmd.env("INITIAL_AGENT_MODE", "read-only");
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
        if engine.key == "claude" {
            let permissions = if read_only {
                json!({"deny":["Edit","Write","NotebookEdit","Bash","PowerShell"]})
            } else {
                json!({"ask":["Bash","PowerShell"]})
            };
            input["_meta"] = json!({"claudeCode":{"options":{"allowDangerouslySkipPermissions":false,"settings":{"permissions":permissions}}}});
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
