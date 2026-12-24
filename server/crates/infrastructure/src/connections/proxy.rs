//! The command line side of the proxy, and the proofs that both sides of its socket give each other.

use std::path::{Path, PathBuf};
use std::time::Duration;

use application::connections::delivery::Keys as _;
use application::connections::gateway::{ProxySide, unavailable};
use application::connections::ports::Bearer;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use domain::connections::servers::Server;
use domain::{Error, Result};
use ring::hmac;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use super::SessionKeys;
use super::harness;
use super::transport::Upstream;
use super::upstream::{call_timeout, connect};

/// The key both sides know: the proxy token file of the data folder.
pub async fn key(data: &Path) -> anyhow::Result<hmac::Key> {
    let token = tokio::fs::read(data.join("mcp-proxy.token")).await?;
    Ok(hmac::Key::new(hmac::HMAC_SHA256, &token))
}

pub fn sign_proof(key: &hmac::Key, role: &str, client: &str, server: &str) -> String {
    STANDARD.encode(hmac::sign(
        key,
        format!("{role}:{client}:{server}").as_bytes(),
    ))
}

pub fn verify_proof(key: &hmac::Key, role: &str, client: &str, server: &str, proof: &str) -> bool {
    STANDARD.decode(proof).is_ok_and(|tag| {
        hmac::verify(key, format!("{role}:{client}:{server}").as_bytes(), &tag).is_ok()
    })
}

/// The proxy that Studio's entry in a harness config starts.
pub struct ProxyTarget {
    pub data: PathBuf,
    pub port: u16,
    pub harness: String,
    pub server: String,
}

impl ProxyTarget {
    pub async fn connect(
        &self,
    ) -> anyhow::Result<
        tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
    > {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;
        anyhow::ensure!(harness::supported(&self.harness), "Unknown harness");
        anyhow::ensure!(
            !self.server.is_empty()
                && self
                    .server
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_'),
            "Invalid server"
        );
        let key = key(&self.data).await?;
        let (mut socket, _) = tokio_tungstenite::connect_async(format!(
            "ws://127.0.0.1:{}/mcp-proxy/{}/{}",
            self.port, self.harness, self.server
        ))
        .await?;
        let client = SessionKeys.token()?;
        socket.send(Message::Text(client.clone().into())).await?;
        let Some(Ok(Message::Text(frame))) = socket.next().await else {
            anyhow::bail!("Studio MCP authentication challenge unavailable");
        };
        let (server, proof): (String, String) = serde_json::from_str(&frame)?;
        anyhow::ensure!(
            verify_proof(&key, "server", &client, &server, &proof),
            "Invalid Studio MCP server proof"
        );
        socket
            .send(Message::Text(
                sign_proof(&key, "client", &client, &server).into(),
            ))
            .await?;
        Ok(socket)
    }
}

async fn lease_cli(server: &str, token: &str) -> anyhow::Result<()> {
    let port = std::env::var("STUDIO_MCP_PORT").unwrap_or_default();
    let url = format!("http://127.0.0.1:{port}/mcp/s/{server}");
    let client = reqwest::Client::new();
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut output = tokio::io::stdout();
    while let Some(line) = lines.next_line().await? {
        let Ok(request) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let reply = async {
            let response = client
                .post(&url)
                .bearer_auth(token)
                .timeout(call_timeout(&request) + Duration::from_secs(2))
                .json(&request)
                .send()
                .await
                .ok()?;
            response.json::<Value>().await.ok()
        }
        .await;
        if request.get("id").is_some() {
            let reply = reply.unwrap_or_else(|| unavailable(&request));
            output.write_all(format!("{reply}\n").as_bytes()).await?;
            output.flush().await?;
        }
    }
    Ok(())
}

/// `studio mcp-proxy <server>`: with a token it speaks HTTP, else it proves itself over a socket.
pub async fn run(server: &str, target: ProxyTarget) -> anyhow::Result<()> {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    if let Ok(token) = std::env::var("STUDIO_MCP_TOKEN") {
        return lease_cli(server, &token).await;
    }
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut output = tokio::io::stdout();
    let mut peer = None;
    while let Some(line) = lines.next_line().await? {
        let Ok(request) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if request["method"] == "initialize" && peer.is_none() {
            peer = tokio::time::timeout(Duration::from_secs(2), target.connect())
                .await
                .ok()
                .and_then(std::result::Result::ok);
        }
        let reply = if let Some(ws) = peer.as_mut() {
            tokio::time::timeout(call_timeout(&request) + Duration::from_secs(2), async {
                ws.send(Message::Text(line.into())).await.ok()?;
                while let Some(Ok(message)) = ws.next().await {
                    match message {
                        Message::Text(text) => return serde_json::from_str::<Value>(&text).ok(),
                        Message::Close(_) => break,
                        _ => {}
                    }
                }
                None
            })
            .await
            .ok()
            .flatten()
        } else {
            None
        };
        let reply = reply.unwrap_or_else(|| {
            peer = None;
            unavailable(&request)
        });
        if request.get("id").is_some() {
            output.write_all(format!("{reply}\n").as_bytes()).await?;
            output.flush().await?;
        }
    }
    Ok(())
}

/// The socket side of the proxy, for the server.
pub struct HarnessSide<B> {
    pub data: PathBuf,
    pub bearer: B,
}

impl<B: Bearer + 'static> ProxySide for HarnessSide<B> {
    type Key = hmac::Key;
    type Upstream = Upstream;

    fn supports(&self, name: &str) -> bool {
        harness::supported(name)
    }
    async fn key(&self) -> Result<hmac::Key> {
        key(&self.data).await.map_err(|_| Error::internal())
    }
    fn nonce(&self) -> Result<String> {
        SessionKeys.token()
    }
    fn sign(&self, key: &hmac::Key, role: &str, client: &str, server: &str) -> String {
        sign_proof(key, role, client, server)
    }
    fn verify(&self, key: &hmac::Key, role: &str, client: &str, server: &str, proof: &str) -> bool {
        verify_proof(key, role, client, server, proof)
    }
    async fn dial(&self, server: &Server) -> Option<Upstream> {
        connect(&self.data, server, &self.bearer).await.ok()
    }
    async fn call(&self, upstream: &mut Upstream, request: &Value) -> Option<Value> {
        upstream.call(request).await.ok()
    }
    async fn close(&self, upstream: Upstream) {
        upstream.close().await;
    }
}
