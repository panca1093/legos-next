//! The proxy lives in the new crates; this finds the node for its command line and wires its socket.

use std::sync::Arc;
#[cfg(test)]
use std::time::Duration;

use application::connections::gateway::Gateway;
use infrastructure::connections::proxy::{self, HarnessSide, ProxyTarget};
use laravel::http::Response;
use laravel::prelude::*;
#[cfg(test)]
use serde_json::Value;

use crate::{Daemon, mcp};

pub async fn proxy_cli(server: &str) -> anyhow::Result<()> {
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
    proxy::run(server, target).await
}

pub async fn proxy_upgrade(
    daemon: Inject<Daemon>,
    gateway: Inject<Gateway<mcp::ToServers>>,
    Params((name, id)): Params<(String, String)>,
    upgrade: axum::extract::ws::WebSocketUpgrade,
    req: Request,
) -> Response {
    let data = daemon.config.data.clone();
    let side = HarnessSide {
        bearer: crate::mcp_oauth::cases_of(data.clone(), 0),
        data,
    };
    api::connections::proxy(gateway.into(), Arc::new(side), name, id, upgrade, req)
        .await
        .unwrap_or_else(IntoResponse::into_response)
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
