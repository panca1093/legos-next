//! What a session may ask of a server through Studio, checked again on every request.

use std::future::Future;

use domain::Result;
use domain::connections::delivery::{gateway_passes, logged_method};
use domain::connections::servers::Server;
use serde_json::{Value, json};

use super::leases::Grant;
use super::ports::Servers;
use crate::ports::{Database, Transaction};

/// The connections to the real servers, shared by all sessions.
pub trait Relay: Send + Sync {
    /// The answer of the server, or `None` when it cannot be asked.
    fn relay(&self, server: &Server, request: &Value)
    -> impl Future<Output = Option<Value>> + Send;
}

/// The activity log of calls. Never gets arguments, results or credentials.
pub trait CallLog: Send + Sync {
    fn call(
        &self,
        space: &str,
        actor: &str,
        action: &'static str,
        server: &str,
        data: &Value,
    ) -> impl Future<Output = Result<()>> + Send;
}

pub trait GatewayAdapters: Send + Sync + 'static {
    type Db: Database<Tx: Servers + Transaction>;
    type Relay: Relay;
    type Log: CallLog;
}

pub struct Gateway<G: GatewayAdapters> {
    pub db: G::Db,
    pub relay: G::Relay,
    pub log: G::Log,
}

pub fn unavailable(request: &Value) -> Value {
    rpc_error(request, -32000, "Studio MCP server unavailable")
}

fn rpc_error(request: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":request["id"],"error":{"code":code,"message":message}})
}

fn method_of(request: &Value) -> &str {
    request["method"].as_str().unwrap_or_default()
}

/// Policy is read from the freshly loaded server on every request, so a revoked tool takes effect on a live lease.
pub async fn guarded(
    relay: &impl Relay,
    server: &Server,
    grant: &Grant,
    request: &Value,
) -> (Value, &'static str) {
    let agent = &grant.agent;
    if !server.access(grant.harness.as_deref(), agent) {
        return (unavailable(request), "denied");
    }
    let method = method_of(request);
    match method {
        "ping" => {
            return (
                json!({"jsonrpc":"2.0","id":request["id"],"result":{}}),
                "allowed",
            );
        }
        "tools/call"
            if !server.permits(
                agent,
                request["params"]["name"].as_str().unwrap_or_default(),
            ) =>
        {
            return (
                rpc_error(request, -32602, "Tool is not allowed for this agent"),
                "denied",
            );
        }
        _ if gateway_passes(method) => {}
        _ => return (rpc_error(request, -32601, "Unknown method"), "denied"),
    }
    let Some(mut reply) = relay.relay(server, request).await else {
        return (unavailable(request), "unavailable");
    };
    if method == "tools/list"
        && let Some(allowed) = server.tools_of(agent)
        && let Some(tools) = reply
            .pointer_mut("/result/tools")
            .and_then(Value::as_array_mut)
    {
        tools.retain(|tool| {
            let name = tool["name"].as_str().unwrap_or_default();
            allowed.iter().any(|allowed| allowed == name)
        });
    }
    let outcome = if reply.get("error").is_some() {
        "error"
    } else {
        "allowed"
    };
    (reply, outcome)
}

fn audit_data(grant: &Grant, request: &Value, outcome: &str) -> Value {
    let mut data = json!({
        "agent": grant.agent,
        "server": grant.server,
        "method": method_of(request),
        "outcome": outcome,
    });
    if let Some(tool) = request["params"]["name"].as_str()
        && method_of(request) == "tools/call"
    {
        data["tool"] = json!(tool);
    }
    data
}

impl<G: GatewayAdapters> Gateway<G> {
    async fn server(&self, id: &str) -> Result<Server> {
        let mut tx = self.db.read().await?;
        Ok(tx.server(id).await?.0)
    }

    /// Answers one request of a session that holds the grant.
    pub async fn dispatch(&self, grant: &Grant, request: &Value) -> Value {
        let Ok(server) = self.server(&grant.server).await else {
            return unavailable(request);
        };
        let (reply, outcome) = guarded(&self.relay, &server, grant, request).await;
        // Only lists and calls of tools are worth a line.
        if matches!(method_of(request), "tools/list" | "tools/call") {
            let data = audit_data(grant, request, outcome);
            let _ = self
                .log
                .call(
                    &grant.space,
                    &grant.agent,
                    "mcp_server.gateway_call",
                    &grant.server,
                    &data,
                )
                .await;
        }
        reply
    }

    /// Whether a harness that was installed with `revision` may send this, and the server it goes to.
    pub async fn authorize_harness(
        &self,
        harness: &str,
        id: &str,
        request: &Value,
        revision: Option<&str>,
    ) -> Result<Option<Server>> {
        let server = self.server(id).await.ok();
        let method = method_of(request);
        let allowed = server
            .as_ref()
            .and_then(|server| server.revision(harness))
            .is_some_and(|current| method == "initialize" || revision == Some(current));
        self.log
            .call(
                "",
                harness,
                "mcp_server.proxy_call",
                id,
                &json!({"method":logged_method(method),"allowed":allowed}),
            )
            .await?;
        Ok(server.filter(|_| allowed))
    }
}

/// A server may not start requests to the harness.
pub fn strip_harness_capabilities(request: &mut Value) {
    if let Some(capabilities) = request
        .pointer_mut("/params/capabilities")
        .and_then(Value::as_object_mut)
    {
        for capability in ["sampling", "elicitation", "roots"] {
            capabilities.remove(capability);
        }
    }
}

/// Studio passes on no notifications, so a server must not promise any.
pub fn strip_server_capabilities(capabilities: &mut Value) {
    let Some(capabilities) = capabilities.as_object_mut() else {
        return;
    };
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

/// The other side of the socket of an installed harness: its proofs, and connections of its own.
pub trait ProxySide: Send + Sync + 'static {
    type Key: Send + Sync;
    type Upstream: Send;
    fn supports(&self, harness: &str) -> bool;
    fn key(&self) -> impl Future<Output = Result<Self::Key>> + Send;
    /// Bytes that nobody can guess, as text.
    fn nonce(&self) -> Result<String>;
    fn sign(&self, key: &Self::Key, role: &str, client: &str, server: &str) -> String;
    fn verify(&self, key: &Self::Key, role: &str, client: &str, server: &str, proof: &str) -> bool;
    fn dial(&self, server: &Server) -> impl Future<Output = Option<Self::Upstream>> + Send;
    fn call(
        &self,
        upstream: &mut Self::Upstream,
        request: &Value,
    ) -> impl Future<Output = Option<Value>> + Send;
    fn close(&self, upstream: Self::Upstream) -> impl Future<Output = ()> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audit_names_agent_server_tool_and_outcome_but_never_arguments() {
        let grant = Grant {
            agent: "ag".into(),
            space: "sp".into(),
            server: "mcs_audit".into(),
            harness: None,
        };
        let request =
            json!({"method":"tools/call","params":{"name":"a","arguments":{"token":"hunter2"}}});
        let data = audit_data(&grant, &request, "denied");
        assert_eq!(
            data,
            json!({"agent":"ag","server":"mcs_audit","method":"tools/call","outcome":"denied","tool":"a"})
        );
        assert!(!data.to_string().contains("hunter2"));
    }
}
