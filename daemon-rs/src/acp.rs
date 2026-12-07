use std::process::Stdio;
use std::sync::{Arc, Mutex};

use anyhow::{Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::mpsc;

#[derive(Serialize, Deserialize, Default, Debug, Clone)]
pub struct Message {
    #[serde(default)]
    pub jsonrpc: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub id: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub method: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub params: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub error: Option<RpcError>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
}

const STDERR_TAIL: usize = 2048;

pub struct Engine {
    pub command: String,
    pub args: Vec<String>,
}

pub struct Peer {
    child: Child,
    input: ChildStdin,
    replies: mpsc::Receiver<Message>,
    stderr: Arc<Mutex<Vec<u8>>>,
    next_id: u64,
    pub native_id: String,
}

impl Peer {
    pub fn spawn(e: &Engine, cwd: &str) -> Result<Peer> {
        let mut cmd = Command::new(&e.command);
        cmd.args(&e.args).current_dir(cwd).kill_on_drop(true);
        cmd.env_clear();
        for (k, v) in std::env::vars().filter(|(k, _)| !k.starts_with("FACTORY_")) {
            cmd.env(k, v);
        }
        let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        let input = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let mut stderr_pipe = child.stderr.take().unwrap();

        let stderr = Arc::new(Mutex::new(Vec::new()));
        let tail = stderr.clone();
        tokio::spawn(async move {
            let mut buf = [0u8; 1024];
            while let Ok(n) = stderr_pipe.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                let mut t = tail.lock().unwrap();
                t.extend_from_slice(&buf[..n]);
                if t.len() > STDERR_TAIL {
                    let cut = t.len() - STDERR_TAIL;
                    t.drain(..cut);
                }
            }
        });

        let (tx, replies) = mpsc::channel(32);
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                match serde_json::from_str::<Message>(&line) {
                    Ok(m) if m.jsonrpc == "2.0" => {
                        if tx.send(m).await.is_err() {
                            return;
                        }
                    }
                    _ => return,
                }
            }
        });
        Ok(Peer { child, input, replies, stderr, next_id: 0, native_id: String::new() })
    }

    pub fn stderr_tail(&self) -> String {
        String::from_utf8_lossy(&self.stderr.lock().unwrap()).into_owned()
    }

    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None)) && !self.replies.is_closed()
    }

    pub async fn write(&mut self, mut m: Message) -> Result<()> {
        m.jsonrpc = "2.0".into();
        let mut line = serde_json::to_vec(&m)?;
        line.push(b'\n');
        self.input.write_all(&line).await?;
        self.input.flush().await?;
        Ok(())
    }

    pub async fn call(&mut self, method: &str, params: Value, mut incoming: impl FnMut(&Message)) -> Result<Value> {
        self.next_id += 1;
        let id = json!(self.next_id.to_string());
        self.write(Message { id: Some(id.clone()), method: Some(method.into()), params: Some(params), ..Default::default() }).await?;
        loop {
            let Some(msg) = self.replies.recv().await else {
                bail!("engine closed stdout; stderr tail: {}", self.stderr_tail());
            };
            if let Some(m) = &msg.method {
                incoming(&msg);
                if let Some(rid) = &msg.id {
                    let reply = self.answer(m, msg.params.as_ref(), rid.clone());
                    self.write(reply).await?;
                }
            } else if msg.id.as_ref() == Some(&id) {
                if let Some(e) = msg.error {
                    bail!("{method} rejected by engine (ACP {}): {}", e.code, e.message);
                }
                return Ok(msg.result.unwrap_or(Value::Null));
            }
        }
    }

    // Spike policy: auto-approve the first allow_* option; the Go daemon routes this to a client instead.
    fn answer(&self, method: &str, params: Option<&Value>, id: Value) -> Message {
        if method == "session/request_permission" {
            let option = params
                .and_then(|p| p["options"].as_array())
                .and_then(|o| o.iter().find(|o| o["kind"].as_str().is_some_and(|k| k.starts_with("allow"))))
                .and_then(|o| o["optionId"].as_str());
            if let Some(option) = option {
                return Message { id: Some(id), result: Some(json!({"outcome": {"outcome": "selected", "optionId": option}})), ..Default::default() };
            }
        }
        Message { id: Some(id), error: Some(RpcError { code: -32601, message: "Request unsupported by this client".into() }), ..Default::default() }
    }

    pub async fn initialize(&mut self) -> Result<Value> {
        let params = json!({"protocolVersion": 1, "clientCapabilities": {}, "clientInfo": {"name": "legos", "version": "spike"}});
        let result = tokio::time::timeout(std::time::Duration::from_secs(12), self.call("initialize", params, |_| {}))
            .await
            .map_err(|_| anyhow!("initialize timed out"))??;
        if result["protocolVersion"] != json!(1) {
            bail!("engine did not negotiate ACP v1");
        }
        Ok(result)
    }

    pub async fn new_session(&mut self, cwd: &str) -> Result<()> {
        let r = self.call("session/new", json!({"cwd": cwd, "mcpServers": []}), |_| {}).await?;
        self.native_id = r["sessionId"].as_str().ok_or_else(|| anyhow!("session/new returned no sessionId"))?.into();
        Ok(())
    }
}
