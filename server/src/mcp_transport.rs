use std::process::Stdio;

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

pub enum Upstream {
    Stdio {
        _child: Child,
        input: ChildStdin,
        output: Lines<BufReader<ChildStdout>>,
    },
    Http {
        client: reqwest::Client,
        endpoint: url::Url,
        session: Option<reqwest::header::HeaderValue>,
        protocol: Option<String>,
        events: Option<Box<Events>>,
    },
}

impl Upstream {
    pub fn stdio(command: &str, args: &[String], env: &[(String, String)]) -> Result<Self> {
        let mut cmd = Command::new(command);
        cmd.args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        for (key, _) in std::env::vars_os() {
            let name = key.to_string_lossy();
            if name.starts_with("STUDIO_")
                || matches!(
                    name.as_ref(),
                    "GH_TOKEN" | "GITHUB_TOKEN" | "GH_ENTERPRISE_TOKEN" | "GITHUB_ENTERPRISE_TOKEN"
                )
            {
                cmd.env_remove(key);
            }
        }
        cmd.envs(env.iter().map(|(key, value)| (key, value)));
        let mut child = cmd.spawn()?;
        let input = child.stdin.take().context("missing MCP stdin")?;
        let output = BufReader::new(child.stdout.take().context("missing MCP stdout")?).lines();
        Ok(Self::Stdio {
            _child: child,
            input,
            output,
        })
    }

    pub async fn http(
        endpoint: &str,
        legacy_sse: bool,
        authorization: Option<&str>,
        extra: &[(String, String)],
    ) -> Result<Self> {
        let mut headers = reqwest::header::HeaderMap::new();
        for (name, value) in extra {
            let mut value = reqwest::header::HeaderValue::from_str(value)?;
            value.set_sensitive(true);
            headers.insert(
                reqwest::header::HeaderName::from_bytes(name.as_bytes())?,
                value,
            );
        }
        if let Some(value) = authorization {
            let mut value = reqwest::header::HeaderValue::from_str(value)?;
            value.set_sensitive(true);
            headers.insert(reqwest::header::AUTHORIZATION, value);
        }
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .default_headers(headers)
            .build()?;
        let mut endpoint = url::Url::parse(endpoint)?;
        let mut events = None;
        if legacy_sse {
            let response = client
                .get(endpoint.clone())
                .header("Accept", "text/event-stream")
                .send()
                .await?;
            ensure!(
                response.status().is_success(),
                "MCP SSE HTTP {}",
                response.status()
            );
            let mut stream = Events::new(response);
            loop {
                let (event, target) = stream
                    .next_event()
                    .await?
                    .context("MCP SSE endpoint missing")?;
                if event == "endpoint" {
                    let target = endpoint.join(target.trim())?;
                    ensure!(
                        target.origin() == endpoint.origin()
                            && target.username().is_empty()
                            && target.password().is_none(),
                        "Invalid MCP SSE endpoint"
                    );
                    endpoint = target;
                    break;
                }
            }
            events = Some(Box::new(stream));
        }
        Ok(Self::Http {
            client,
            endpoint,
            session: None,
            protocol: None,
            events,
        })
    }

    pub async fn close(self) {
        if let Self::Http {
            client,
            endpoint,
            session: Some(session),
            protocol,
            events: None,
        } = self
        {
            let mut request = client.delete(endpoint).header("Mcp-Session-Id", session);
            if let Some(protocol) = protocol {
                request = request.header("MCP-Protocol-Version", protocol);
            }
            let _ = request
                .timeout(std::time::Duration::from_secs(1))
                .send()
                .await;
        }
    }

    pub async fn call(&mut self, request: &Value) -> Result<Value> {
        let id = request.get("id");
        match self {
            Self::Stdio { input, output, .. } => {
                input.write_all(format!("{request}\n").as_bytes()).await?;
                input.flush().await?;
                let Some(id) = id else { return Ok(Value::Null) };
                while let Some(line) = output.next_line().await? {
                    if let Ok(reply) = serde_json::from_str::<Value>(&line)
                        && response_matches(&reply, id)
                    {
                        return Ok(reply);
                    }
                }
                bail!("MCP server closed stdout")
            }
            Self::Http {
                client,
                endpoint,
                session,
                protocol,
                events,
            } => {
                let mut post = client
                    .post(endpoint.clone())
                    .header("Accept", "application/json, text/event-stream")
                    .json(request);
                if let Some(session) = session.as_ref() {
                    post = post.header("Mcp-Session-Id", session);
                }
                if let Some(protocol) = protocol.as_ref() {
                    post = post.header("MCP-Protocol-Version", protocol);
                }
                let response = post.send().await?;
                ensure!(
                    response.status().is_success(),
                    "MCP server HTTP {}",
                    response.status()
                );
                if request["method"] == "initialize" {
                    *session = response.headers().get("Mcp-Session-Id").cloned();
                }
                let Some(id) = id else { return Ok(Value::Null) };
                let reply = if response
                    .headers()
                    .get("content-type")
                    .and_then(|v| v.to_str().ok())
                    .is_some_and(|content| content.starts_with("text/event-stream"))
                {
                    Events::new(response).response(id).await?
                } else {
                    let status = response.status();
                    let direct = if status == reqwest::StatusCode::NO_CONTENT {
                        None
                    } else {
                        let bytes = response.bytes().await?;
                        serde_json::from_slice::<Value>(&bytes).ok()
                    };
                    if let Some(mut frame) = direct.filter(|frame| {
                        response_matches(frame, id)
                            || (frame["id"].is_null() && frame.get("error").is_some())
                    }) {
                        frame["id"] = id.clone();
                        frame
                    } else if let Some(events) = events {
                        events.response(id).await?
                    } else {
                        bail!("Invalid MCP response");
                    }
                };
                if request["method"] == "initialize" {
                    *protocol = reply["result"]["protocolVersion"]
                        .as_str()
                        .map(str::to_owned);
                }
                Ok(reply)
            }
        }
    }
}

fn response_matches(frame: &Value, id: &Value) -> bool {
    frame.get("id") == Some(id) && (frame.get("result").is_some() || frame.get("error").is_some())
}

pub struct Events {
    response: reqwest::Response,
    pending: Vec<u8>,
    event: String,
    data: Vec<String>,
    size: usize,
}

impl Events {
    fn new(response: reqwest::Response) -> Self {
        Self {
            response,
            pending: vec![],
            event: String::new(),
            data: vec![],
            size: 0,
        }
    }

    async fn next_event(&mut self) -> Result<Option<(String, String)>> {
        const MAX_FRAME: usize = 8 * 1024 * 1024;
        loop {
            while let Some(end) = self.pending.iter().position(|b| *b == b'\n') {
                let bytes = self.pending.drain(..=end).collect::<Vec<_>>();
                let line = std::str::from_utf8(&bytes)?.trim_end_matches(['\r', '\n']);
                if line.is_empty() {
                    let event = std::mem::take(&mut self.event);
                    self.size = 0;
                    if !self.data.is_empty() {
                        return Ok(Some((event, std::mem::take(&mut self.data).join("\n"))));
                    }
                } else if let Some(event) = line.strip_prefix("event:") {
                    self.event = event.trim().into();
                } else if let Some(data) = line.strip_prefix("data:") {
                    self.size += data.len();
                    ensure!(self.size <= MAX_FRAME, "MCP event too large");
                    self.data
                        .push(data.strip_prefix(' ').unwrap_or(data).into());
                }
            }
            let Some(chunk) = self.response.chunk().await? else {
                return Ok(None);
            };
            ensure!(
                self.pending.len() + chunk.len() <= MAX_FRAME,
                "MCP event too large"
            );
            self.pending.extend_from_slice(&chunk);
        }
    }

    async fn response(&mut self, id: &Value) -> Result<Value> {
        while let Some((_, data)) = self.next_event().await? {
            if let Ok(frame) = serde_json::from_str::<Value>(&data)
                && response_matches(&frame, id)
            {
                return Ok(frame);
            }
        }
        bail!("MCP response stream closed")
    }
}
