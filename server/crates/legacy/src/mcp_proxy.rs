use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use laravel::context::Context;
use laravel::http::Response;
use laravel::prelude::*;
use ring::hmac;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::{
    Daemon, harness,
    http::{Error, Result},
    mcp::{gateway_revision, upstream},
    mcp_transport::Upstream,
    security,
    store::{self, field},
};

struct ProxyTarget {
    data: std::path::PathBuf,
    port: u16,
    harness: String,
    server: String,
}

impl ProxyTarget {
    async fn connect(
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
        let key = proxy_key(&self.data).await?;
        let (mut socket, _) = tokio_tungstenite::connect_async(format!(
            "ws://127.0.0.1:{}/mcp-proxy/{}/{}",
            self.port, self.harness, self.server
        ))
        .await?;
        let client = security::token()?;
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

pub(crate) fn call_timeout(request: &Value) -> Duration {
    Duration::from_secs(if field(request, "method") == "tools/call" {
        300
    } else {
        30
    })
}

pub(crate) fn unavailable_rpc(request: &Value) -> Value {
    json!({"jsonrpc":"2.0","id":request["id"],"error":{"code":-32000,"message":"Studio MCP server unavailable"}})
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
            let reply = reply.unwrap_or_else(|| unavailable_rpc(&request));
            output.write_all(format!("{reply}\n").as_bytes()).await?;
            output.flush().await?;
        }
    }
    Ok(())
}

pub async fn proxy_cli(server: &str) -> anyhow::Result<()> {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    if let Ok(token) = std::env::var("STUDIO_MCP_TOKEN") {
        return lease_cli(server, &token).await;
    }
    let data = std::env::var_os("STUDIO_MCP_DATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".legos")
        });
    let port = std::env::var("STUDIO_MCP_PORT")
        .ok()
        .and_then(|port| port.parse().ok())
        .or_else(|| {
            std::fs::read_to_string(data.join("config.toml"))
                .ok()
                .and_then(|s| toml::from_str::<crate::node::Config>(&s).ok())
                .map(|config| config.port)
        })
        .unwrap_or(7420);
    let target = ProxyTarget {
        data,
        port,
        harness: std::env::var("STUDIO_MCP_HARNESS").unwrap_or_default(),
        server: server.into(),
    };
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut output = tokio::io::stdout();
    let mut peer = None;
    while let Some(line) = lines.next_line().await? {
        let Ok(request) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if field(&request, "method") == "initialize" && peer.is_none() {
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
            unavailable_rpc(&request)
        });
        if request.get("id").is_some() {
            output.write_all(format!("{reply}\n").as_bytes()).await?;
            output.flush().await?;
        }
    }
    Ok(())
}

pub async fn proxy_upgrade(
    daemon: Inject<Daemon>,
    Params((name, id)): Params<(String, String)>,
    upgrade: axum::extract::ws::WebSocketUpgrade,
    req: Request,
) -> Result<Response> {
    if req.headers().contains_key("origin")
        || !security::is_local_peer(req.ip())
        || !harness::supported(&name)
    {
        return Err(Error::new(
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
            "A valid local MCP proxy is required",
        ));
    }
    let key = proxy_key(&daemon.config.data).await?;
    let context = Context::current().ok_or_else(Error::internal)?;
    let daemon = Arc::from(daemon);
    Ok(Response::from_http(
        upgrade
            .max_message_size(8 * 1024 * 1024)
            .on_upgrade(move |mut socket| async move {
                if tokio::time::timeout(
                    Duration::from_secs(2),
                    authenticate_proxy(&mut socket, &key),
                )
                .await
                .is_ok_and(|valid| valid)
                {
                    context.scope(proxy_socket(daemon, socket, name, id)).await;
                }
            }),
    ))
}

async fn proxy_key(data: &std::path::Path) -> Result<hmac::Key> {
    let token = tokio::fs::read(data.join("mcp-proxy.token")).await?;
    Ok(hmac::Key::new(hmac::HMAC_SHA256, &token))
}

fn sign_proof(key: &hmac::Key, role: &str, client: &str, server: &str) -> String {
    STANDARD.encode(hmac::sign(
        key,
        format!("{role}:{client}:{server}").as_bytes(),
    ))
}

fn verify_proof(key: &hmac::Key, role: &str, client: &str, server: &str, proof: &str) -> bool {
    STANDARD.decode(proof).is_ok_and(|tag| {
        hmac::verify(key, format!("{role}:{client}:{server}").as_bytes(), &tag).is_ok()
    })
}

async fn authenticate_proxy(socket: &mut axum::extract::ws::WebSocket, key: &hmac::Key) -> bool {
    use axum::extract::ws::Message;
    let (Some(Ok(Message::Text(client))), Ok(server)) = (socket.recv().await, security::token())
    else {
        return false;
    };
    if client.len() != 64 || !client.bytes().all(|c| c.is_ascii_hexdigit()) {
        return false;
    }
    let proof = sign_proof(key, "server", &client, &server);
    if socket
        .send(Message::Text(json!([server, proof]).to_string().into()))
        .await
        .is_err()
    {
        return false;
    }
    let Some(Ok(Message::Text(proof))) = socket.recv().await else {
        return false;
    };
    verify_proof(key, "client", &client, &server, &proof)
}

async fn authorized_call(
    name: &str,
    id: &str,
    request: &Value,
    revision: Option<&str>,
) -> Result<Option<Value>> {
    let mut db = store::connection().await?;
    let server = store::get(&mut db, "mcp_server", id)
        .await
        .ok()
        .map(|(server, _)| server);
    let allowed = server
        .as_ref()
        .and_then(|server| gateway_revision(server, name))
        .is_some_and(|current| {
            field(request, "method") == "initialize" || revision == Some(current)
        });
    let method = match field(request, "method") {
        method @ ("initialize"
        | "notifications/initialized"
        | "ping"
        | "tools/list"
        | "tools/call"
        | "resources/list"
        | "resources/templates/list"
        | "resources/read"
        | "resources/subscribe"
        | "resources/unsubscribe"
        | "prompts/list"
        | "prompts/get"
        | "completion/complete"
        | "logging/setLevel"
        | "notifications/cancelled") => method,
        _ => "other",
    };
    store::record_activity(
        &mut db,
        "",
        name,
        "mcp_server.proxy_call",
        "mcp_server",
        id,
        Some(&json!({"method":method,"allowed":allowed})),
    )
    .await?;
    Ok(server.filter(|_| allowed))
}

async fn proxy_socket(
    daemon: Arc<Daemon>,
    mut socket: axum::extract::ws::WebSocket,
    name: String,
    id: String,
) {
    use axum::extract::ws::Message;
    let mut session: Option<(String, Upstream)> = None;
    while let Some(Ok(message)) = socket.recv().await {
        let Message::Text(text) = message else {
            if matches!(message, Message::Close(_)) {
                break;
            }
            continue;
        };
        let Ok(mut request) = serde_json::from_str::<Value>(&text) else {
            break;
        };
        let initialize = field(&request, "method") == "initialize";
        if initialize
            && let Some(capabilities) = request
                .pointer_mut("/params/capabilities")
                .and_then(Value::as_object_mut)
        {
            for capability in ["sampling", "elicitation", "roots"] {
                capabilities.remove(capability);
            }
        }
        let outcome = tokio::time::timeout(call_timeout(&request), async {
            let previous = session.as_ref().map(|(revision, _)| revision.as_str());
            let server = authorized_call(&name, &id, &request, previous)
                .await
                .ok()
                .flatten()?;
            let revision = gateway_revision(&server, &name)?;
            if initialize {
                if let Some((_, previous)) = session.take() {
                    previous.close().await;
                }
                let connection = upstream(&daemon.config.data, &server).await.ok()?;
                session = Some((revision.to_owned(), connection));
            }
            let (_, connection) = session.as_mut()?;
            connection.call(&request).await.ok()
        })
        .await
        .ok()
        .flatten();
        let mut reply = if let Some(reply) = outcome {
            reply
        } else {
            if let Some((_, connection)) = session.take() {
                connection.close().await;
            }
            unavailable_rpc(&request)
        };
        if initialize
            && let Some(capabilities) = reply
                .pointer_mut("/result/capabilities")
                .and_then(Value::as_object_mut)
        {
            for capability in ["tools", "prompts", "resources"] {
                if let Some(options) = capabilities
                    .get_mut(capability)
                    .and_then(Value::as_object_mut)
                {
                    options.remove("listChanged");
                    options.remove("subscribe");
                }
            }
        }
        if socket
            .send(Message::Text(reply.to_string().into()))
            .await
            .is_err()
        {
            break;
        }
    }
    if let Some((_, connection)) = session {
        connection.close().await;
    }
}

#[cfg(test)]
pub(crate) struct FixtureProxy(
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
);

#[cfg(test)]
pub(crate) async fn fixture_connect(
    daemon: &Daemon,
    harness: &str,
    server: &str,
) -> anyhow::Result<FixtureProxy> {
    crate::node::ensure_proxy_token(&daemon.config.data)?;
    let target = ProxyTarget {
        data: daemon.config.data.clone(),
        port: daemon.config.port,
        harness: harness.to_owned(),
        server: server.to_owned(),
    };
    Ok(FixtureProxy(target.connect().await?))
}

#[cfg(test)]
impl FixtureProxy {
    pub(crate) async fn rpc(&mut self, request: Value) -> Value {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;
        self.0
            .send(Message::Text(request.to_string().into()))
            .await
            .expect("send proxy request");
        let Some(Ok(Message::Text(reply))) =
            tokio::time::timeout(Duration::from_secs(5), self.0.next())
                .await
                .expect("proxy reply timeout")
        else {
            panic!("expected proxy text reply");
        };
        serde_json::from_str(&reply).expect("proxy JSON-RPC reply")
    }
}
