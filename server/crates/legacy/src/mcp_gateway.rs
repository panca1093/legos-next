use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use laravel::http::{IntoResponse, Response};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::{
    Daemon,
    http::{self, Error, Result},
    mcp::{self, Scope},
    mcp_oauth,
    mcp_proxy::{call_timeout, unavailable_rpc},
    mcp_transport::Upstream,
    security,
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
    let grant = security::bearer(req.headers())
        .and_then(|token| {
            GRANTS
                .lock()
                .ok()?
                .as_ref()?
                .get(&security::hash(token))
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

/// Live credentials that can change without the stored server changing: the OAuth bearer and the Composio key.
async fn credential_rev(data: &std::path::Path, server: &Value) -> String {
    if server["oauth"].is_object() {
        mcp_oauth::bearer(data, field(server, "id"))
            .await
            .unwrap_or_default()
    } else if server["catalog_id"] == "composio" {
        infrastructure::connections::composio::read_key(data).unwrap_or_default()
    } else {
        String::new()
    }
}

async fn config_key(data: &std::path::Path, server: &Value) -> String {
    security::hash(
        &json!([
            server["transport"],
            server["endpoint"],
            server["sealed_authorization"],
            server["sealed_headers"],
            server["sealed_env"],
            credential_rev(data, server).await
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
        key: config_key(data, server).await,
        peer,
        init,
    })
}

/// One upstream per server shared by every session; a command server runs once. Calls serialise on the slot.
async fn relay(data: &std::path::Path, server: &Value, request: &Value) -> Option<Value> {
    let mut slot = slot(field(server, "id")).lock_owned().await;
    let key = config_key(data, server).await;
    if slot.as_ref().is_none_or(|shared| shared.key != key) {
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

/// Policy is read from the freshly loaded server on every request, so a revoked tool takes effect on a live lease.
async fn guarded(
    data: &std::path::Path,
    server: &Value,
    grant: &Grant,
    request: &Value,
) -> (Value, &'static str) {
    let agent = &grant.scope.agent;
    if !mcp::server_access(server, grant.harness.as_deref(), agent) {
        return (
            rpc_error(request, -32000, "Studio MCP server unavailable"),
            "denied",
        );
    }
    let method = field(request, "method");
    match method {
        "ping" => {
            return (
                json!({"jsonrpc":"2.0","id":request["id"],"result":{}}),
                "allowed",
            );
        }
        "tools/call"
            if !mcp::tool_permitted(
                server,
                agent,
                request["params"]["name"].as_str().unwrap_or(""),
            ) =>
        {
            return (
                rpc_error(request, -32602, "Tool is not allowed for this agent"),
                "denied",
            );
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
        _ => return (rpc_error(request, -32601, "Unknown method"), "denied"),
    }
    let reply = tokio::time::timeout(call_timeout(request), relay(data, server, request))
        .await
        .ok()
        .flatten();
    let Some(mut reply) = reply else {
        return (unavailable_rpc(request), "unavailable");
    };
    if method == "tools/list"
        && let Some(allowed) = mcp::tool_policy(server, agent)
        && let Some(tools) = reply
            .pointer_mut("/result/tools")
            .and_then(Value::as_array_mut)
    {
        tools.retain(|tool| allowed.iter().any(|name| name == field(tool, "name")));
    }
    let outcome = if reply.get("error").is_some() {
        "error"
    } else {
        "allowed"
    };
    (reply, outcome)
}

/// Never carries arguments, results or credentials.
fn audit_data(grant: &Grant, request: &Value, outcome: &str) -> Value {
    let mut data = json!({
        "agent": grant.scope.agent,
        "server": grant.server,
        "method": field(request, "method"),
        "outcome": outcome,
    });
    if let Some(tool) = request["params"]["name"].as_str()
        && field(request, "method") == "tools/call"
    {
        data["tool"] = json!(tool);
    }
    data
}

async fn dispatch(daemon: &Daemon, grant: &Grant, request: &Value) -> Value {
    let Ok(mut db) = store::connection().await else {
        return unavailable_rpc(request);
    };
    let Ok((server, _)) = store::get(&mut db, "mcp_server", &grant.server).await else {
        return rpc_error(request, -32000, "Studio MCP server unavailable");
    };
    drop(db);
    let (reply, outcome) = guarded(&daemon.config.data, &server, grant, request).await;
    if matches!(field(request, "method"), "tools/list" | "tools/call")
        && let Ok(mut db) = store::connection().await
    {
        let _ = store::record_activity(
            &mut db,
            grant.scope.chat.space(),
            &grant.scope.agent,
            "mcp_server.gateway_call",
            "mcp_server",
            &grant.server,
            Some(&audit_data(grant, request, outcome)),
        )
        .await;
    }
    reply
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

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::chat::{Chat, Kind};

    const SCRIPT: &str = "#!/bin/sh\nwhile IFS= read -r line; do\n  id=$(printf '%s' \"$line\" | sed -n 's/.*\"id\":\\([0-9]*\\).*/\\1/p')\n  case \"$line\" in\n    *'\"method\":\"initialize\"'*) printf '{\"jsonrpc\":\"2.0\",\"id\":%s,\"result\":{\"protocolVersion\":\"2025-03-26\",\"capabilities\":{\"tools\":{}}}}\\n' \"$id\" ;;\n    *'\"method\":\"tools/list\"'*) printf '{\"jsonrpc\":\"2.0\",\"id\":%s,\"result\":{\"tools\":[{\"name\":\"a\"},{\"name\":\"b\"},{\"name\":\"c\"}]}}\\n' \"$id\" ;;\n    *'\"method\":\"tools/call\"'*) echo hit >> \"$LOG\"; printf '{\"jsonrpc\":\"2.0\",\"id\":%s,\"result\":{}}\\n' \"$id\" ;;\n  esac\ndone\n";

    struct Fixture {
        dir: tempfile::TempDir,
        server: Value,
        grant: Grant,
    }

    fn fixture(id: &str) -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("calls");
        let script = dir.path().join("mcp.sh");
        std::fs::write(&script, SCRIPT.replace("$LOG", &log.to_string_lossy())).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let server = json!({"id":id,"transport":"stdio","endpoint":script.to_string_lossy(),
            "enabled":true,"confirmed":true,"scope":{"harnesses":"all","agents":{}},"tools_allowed":{}});
        let grant = Grant {
            scope: Scope {
                chat: Chat {
                    kind: Kind::Issue,
                    data: json!({"id":"chat","space_id":"sp"}),
                },
                agent: "ag".into(),
            },
            server: id.into(),
            harness: None,
        };
        Fixture { dir, server, grant }
    }

    impl Fixture {
        async fn rpc(&self, method: &str, tool: &str) -> (Value, &'static str) {
            let request = json!({"jsonrpc":"2.0","id":1,"method":method,"params":{"name":tool,"arguments":{"secret":"x"}}});
            guarded(self.dir.path(), &self.server, &self.grant, &request).await
        }
        fn upstream_calls(&self) -> usize {
            std::fs::read_to_string(self.dir.path().join("calls"))
                .map_or(0, |log| log.lines().count())
        }
        fn policy(&mut self, tools: Value) {
            self.server["tools_allowed"] = json!({"ag": tools});
        }
    }

    fn names(reply: &Value) -> Vec<&str> {
        reply["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| field(t, "name"))
            .collect()
    }

    #[tokio::test]
    async fn all_empty_and_subset_policies_filter_list_and_block_calls_upstream() {
        let mut fx = fixture("mcs_policy_matrix");
        assert_eq!(names(&fx.rpc("tools/list", "").await.0), ["a", "b", "c"]);
        assert_eq!(fx.rpc("tools/call", "c").await.1, "allowed");
        assert_eq!(fx.upstream_calls(), 1);

        fx.policy(json!([]));
        assert!(names(&fx.rpc("tools/list", "").await.0).is_empty());
        assert_eq!(fx.rpc("tools/call", "a").await.1, "denied");

        fx.policy(json!(["a"]));
        assert_eq!(names(&fx.rpc("tools/list", "").await.0), ["a"]);
        assert_eq!(fx.rpc("tools/call", "a").await.1, "allowed");
        let (denied, outcome) = fx.rpc("tools/call", "b").await;
        assert_eq!(
            (outcome, denied["error"]["code"].as_i64()),
            ("denied", Some(-32602))
        );
        assert_eq!(fx.rpc("tools/call", "").await.1, "denied");
        assert_eq!(fx.upstream_calls(), 2);
    }

    #[tokio::test]
    async fn revoking_a_tool_or_access_applies_to_the_next_request() {
        let mut fx = fixture("mcs_policy_revoke");
        fx.policy(json!(["a", "b"]));
        assert_eq!(fx.rpc("tools/call", "b").await.1, "allowed");
        fx.policy(json!(["a"]));
        assert_eq!(fx.rpc("tools/call", "b").await.1, "denied");
        fx.server["scope"] = json!({"harnesses":"all","agents":{"ag":"exclude"}});
        assert_eq!(fx.rpc("tools/call", "a").await.1, "denied");
        assert_eq!(fx.rpc("tools/list", "").await.1, "denied");
        assert_eq!(fx.upstream_calls(), 1);
    }

    #[test]
    fn audit_names_agent_server_tool_and_outcome_but_never_arguments() {
        let fx = fixture("mcs_audit");
        let request =
            json!({"method":"tools/call","params":{"name":"a","arguments":{"token":"hunter2"}}});
        let data = audit_data(&fx.grant, &request, "denied");
        assert_eq!(
            data,
            json!({"agent":"ag","server":"mcs_audit","method":"tools/call","outcome":"denied","tool":"a"})
        );
        assert!(!data.to_string().contains("hunter2"));
    }
}
