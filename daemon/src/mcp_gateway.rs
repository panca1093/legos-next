use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use laravel::http::{IntoResponse, Response};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::{
    Daemon,
    http::{self, Error, Result, device},
    mcp::{self, Scope},
    mcp_proxy::{call_timeout, unavailable_rpc},
    mcp_transport::Upstream,
    store::{self, field},
};

#[derive(Clone)]
pub(crate) struct Grant {
    pub scope: Scope,
    pub server: String,
    pub harness: Option<String>,
}

// Process-wide like mcp::NEGOTIATED: token digests are unique, so daemons in one process never collide.
static GRANTS: Mutex<Option<HashMap<String, Grant>>> = Mutex::new(None);

struct Shared {
    key: String,
    peer: Upstream,
    init: Value,
}

type Slot = Arc<tokio::sync::Mutex<Option<Shared>>>;

static PEERS: Mutex<Option<HashMap<String, Slot>>> = Mutex::new(None);

pub(crate) fn register(digest: String, grant: Grant) {
    if let Ok(mut grants) = GRANTS.lock() {
        grants.get_or_insert_default().insert(digest, grant);
    }
}

pub(crate) fn revoke(digests: &[String]) {
    if let Ok(mut grants) = GRANTS.lock()
        && let Some(grants) = grants.as_mut()
    {
        for digest in digests {
            grants.remove(digest);
        }
    }
}

fn lease(req: &Request, server: &str) -> Result<Grant> {
    let grant = device::bearer(req.headers())
        .and_then(|token| {
            GRANTS
                .lock()
                .ok()?
                .as_ref()?
                .get(&device::hash(token))
                .cloned()
        })
        .ok_or_else(|| {
            Error::new(
                StatusCode::UNAUTHORIZED,
                "unauthenticated",
                "A valid ACP session token is required",
            )
        })?;
    if grant.server != server {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "This session token is not valid for this server",
        ));
    }
    Ok(grant)
}

fn config_key(server: &Value) -> String {
    device::hash(
        &json!([
            server["transport"],
            server["endpoint"],
            server["sealed_authorization"],
            server["sealed_headers"],
            server["sealed_env"]
        ])
        .to_string(),
    )
}

fn slot(id: &str) -> Slot {
    PEERS
        .lock()
        .expect("gateway peers")
        .get_or_insert_default()
        .entry(id.into())
        .or_default()
        .clone()
}

async fn connect(data: &std::path::Path, server: &Value) -> anyhow::Result<Shared> {
    let mut peer = mcp::upstream(data, server).await?;
    let protocol = if server["transport"] == "sse" {
        "2024-11-05"
    } else {
        "2025-03-26"
    };
    let init = peer
        .call(
            &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
                "protocolVersion":protocol,"capabilities":{},
                "clientInfo":{"name":"studio","version":env!("CARGO_PKG_VERSION")}
            }}),
        )
        .await?;
    let mut init = init
        .get("result")
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Upstream initialize failed"))?;
    peer.call(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
        .await?;
    if let Some(capabilities) = init
        .pointer_mut("/capabilities")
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
    Ok(Shared {
        key: config_key(server),
        peer,
        init,
    })
}

/// One upstream per server shared by every session; a command server runs once. Calls serialise on the slot.
async fn relay(data: &std::path::Path, server: &Value, request: &Value) -> Option<Value> {
    let mut slot = slot(field(server, "id")).lock_owned().await;
    if slot
        .as_ref()
        .is_none_or(|shared| shared.key != config_key(server))
    {
        if let Some(old) = slot.take() {
            old.peer.close().await;
        }
        *slot = connect(data, server).await.ok();
    }
    let shared = slot.as_mut()?;
    let reply = if field(request, "method") == "initialize" {
        Some(json!({"jsonrpc":"2.0","id":request["id"],"result":shared.init}))
    } else {
        shared.peer.call(request).await.ok()
    };
    if reply.is_none()
        && let Some(old) = slot.take()
    {
        old.peer.close().await;
    }
    reply
}

fn rpc_error(request: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":request["id"],"error":{"code":code,"message":message}})
}

/// Fail closed until per-tool enforcement and audit land: an agent with any tool subset sees and calls nothing.
fn tools_restricted(server: &Value, agent: &str) -> bool {
    mcp::tool_policy(server, agent).is_some()
}

async fn dispatch(daemon: &Daemon, grant: &Grant, request: &Value) -> Value {
    let server = {
        let Ok(mut db) = store::connection().await else {
            return unavailable_rpc(request);
        };
        match store::get(&mut db, "mcp_server", &grant.server).await {
            Ok((server, _)) => server,
            Err(_) => return rpc_error(request, -32000, "Studio MCP server unavailable"),
        }
    };
    if !mcp::server_access(&server, grant.harness.as_deref(), &grant.scope.agent) {
        return rpc_error(request, -32000, "Studio MCP server unavailable");
    }
    let method = field(request, "method");
    let restricted = tools_restricted(&server, &grant.scope.agent);
    match method {
        "ping" => return json!({"jsonrpc":"2.0","id":request["id"],"result":{}}),
        "tools/list" if restricted => {
            return json!({"jsonrpc":"2.0","id":request["id"],"result":{"tools":[]}});
        }
        "tools/call" if restricted => {
            return rpc_error(request, -32602, "Tool is not allowed for this agent");
        }
        "initialize"
        | "tools/list"
        | "tools/call"
        | "resources/list"
        | "resources/templates/list"
        | "resources/read"
        | "prompts/list"
        | "prompts/get"
        | "completion/complete" => {}
        _ => return rpc_error(request, -32601, "Unknown method"),
    }
    tokio::time::timeout(
        call_timeout(request),
        relay(&daemon.config.data, &server, request),
    )
    .await
    .ok()
    .flatten()
    .unwrap_or_else(|| unavailable_rpc(request))
}

pub async fn handle(
    daemon: Inject<Daemon>,
    Params(server): Params<String>,
    req: Request,
) -> Result<Response> {
    let grant = lease(&req, &server)?;
    let request = http::body(&req)?;
    if request.get("id").is_none() {
        return Ok(StatusCode::ACCEPTED.into_response());
    }
    Ok(http::json_response(
        StatusCode::OK,
        dispatch(&daemon, &grant, &request).await,
    ))
}
