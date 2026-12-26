//! Reaching a real MCP server with its credentials, and the connections shared by all sessions.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use application::connections::gateway::Relay;
use application::connections::ports::Bearer;
use domain::connections::delivery::call_seconds;
use domain::connections::servers::{Server, split_command};
use serde_json::{Value, json};

use super::secrets;
use super::transport::Upstream;
use crate::security::token_hash;

/// How long a request of this kind may take.
pub fn call_timeout(request: &Value) -> Duration {
    Duration::from_secs(call_seconds(request["method"].as_str().unwrap_or_default()))
}

struct Credentials {
    authorization: Option<String>,
    headers: Vec<(String, String)>,
    env: Vec<(String, String)>,
}

fn sealed_pairs(
    data: &Path,
    server: &Server,
    kind: &str,
    sealed: Option<&str>,
) -> anyhow::Result<Vec<(String, String)>> {
    let Some(sealed) = sealed else {
        return Ok(vec![]);
    };
    let plain = secrets::open(data, &format!("{kind}:{}", server.id), sealed)
        .map_err(|_| anyhow::anyhow!("Sealed {kind} cannot be opened"))?;
    Ok(serde_json::from_str::<BTreeMap<String, String>>(&plain)?
        .into_iter()
        .collect())
}

/// The one place upstream credentials are resolved: the OAuth bearer wins over a sealed authorization.
async fn credentials(
    data: &Path,
    server: &Server,
    bearer: &impl Bearer,
) -> anyhow::Result<Credentials> {
    let authorization = if server.sign_in.is_some() {
        bearer
            .bearer(&server.id)
            .await
            .map(|token| format!("Bearer {token}"))
    } else {
        server
            .sealed
            .authorization
            .as_deref()
            .map(|sealed| secrets::open(data, &server.id, sealed))
            .transpose()
            .map_err(|_| anyhow::anyhow!("Sealed authorization cannot be opened"))?
    };
    let sealed = &server.sealed;
    Ok(Credentials {
        authorization,
        headers: sealed_pairs(data, server, "headers", sealed.headers.as_deref())?,
        env: sealed_pairs(data, server, "env", sealed.env.as_deref())?,
    })
}

pub async fn connect(
    data: &Path,
    server: &Server,
    bearer: &impl Bearer,
) -> anyhow::Result<Upstream> {
    let mut credentials = credentials(data, server, bearer).await?;
    let composio_url;
    let mut endpoint = server.endpoint.as_str();
    if server.catalog_id.as_deref() == Some("composio") {
        let (url, headers) = super::composio::session_upstream(data)
            .await
            .ok_or_else(|| anyhow::anyhow!("Composio is not connected"))?;
        composio_url = url;
        credentials.headers.extend(headers);
        endpoint = &composio_url;
    }
    match server.transport.as_str() {
        "stdio" => {
            let (program, args) = split_command(endpoint)?;
            Upstream::stdio(&program, &args, &credentials.env)
        }
        transport => {
            Upstream::http(
                endpoint,
                transport == "sse",
                credentials.authorization.as_deref(),
                &credentials.headers,
            )
            .await
        }
    }
}

fn initialize(server: &Server, id: u64) -> Value {
    let protocol = if server.transport == "sse" {
        "2024-11-05"
    } else {
        "2025-03-26"
    };
    json!({"jsonrpc":"2.0","id":id,"method":"initialize","params":{
        "protocolVersion":protocol,"capabilities":{},
        "clientInfo":{"name":"studio","version":env!("CARGO_PKG_VERSION")}
    }})
}

fn initialized() -> Value {
    json!({"jsonrpc":"2.0","method":"notifications/initialized"})
}

/// The names of the tools of a server.
pub async fn probe(
    data: &Path,
    server: &Server,
    bearer: &impl Bearer,
) -> anyhow::Result<Vec<String>> {
    let mut peer = connect(data, server, bearer).await?;
    let init = peer.call(&initialize(server, 1)).await?;
    answered(server, &init)?;
    peer.call(&initialized()).await?;
    let response = peer
        .call(&json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}))
        .await?;
    peer.close().await;
    answered(server, &response)?;
    Ok(response["result"]["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect())
}

fn answered(server: &Server, reply: &Value) -> anyhow::Result<()> {
    if reply.get("result").is_some() {
        return Ok(());
    }
    // An upstream may echo anything it was given.
    let holds_secrets = server.sealed != Default::default()
        || server.sign_in.is_some()
        || server.catalog_id.as_deref() == Some("composio");
    let message = if holds_secrets {
        "Upstream request failed"
    } else {
        reply["error"]["message"]
            .as_str()
            .unwrap_or("Upstream request failed")
    };
    anyhow::bail!("MCP error: {message}")
}

struct Shared {
    key: String,
    peer: Upstream,
    init: Value,
}

type Slot = Arc<tokio::sync::Mutex<Option<Shared>>>;

/// One upstream per server shared by every session; a command server runs once. Calls serialise on the slot.
pub struct Pool<B> {
    data: PathBuf,
    bearer: B,
    peers: Mutex<HashMap<String, Slot>>,
}

impl<B: Bearer> Pool<B> {
    pub fn new(data: PathBuf, bearer: B) -> Self {
        Self {
            data,
            bearer,
            peers: Mutex::default(),
        }
    }

    /// Live credentials that can change without the stored server changing: the OAuth bearer and the Composio key.
    async fn config_key(&self, server: &Server) -> String {
        let credential = if server.sign_in.is_some() {
            self.bearer.bearer(&server.id).await.unwrap_or_default()
        } else if server.catalog_id.as_deref() == Some("composio") {
            super::composio::read_key(&self.data).unwrap_or_default()
        } else {
            String::new()
        };
        token_hash(&format!(
            "{:?}",
            (
                &server.transport,
                &server.endpoint,
                &server.sealed,
                credential
            )
        ))
    }

    async fn open(&self, server: &Server) -> anyhow::Result<Shared> {
        let mut peer = connect(&self.data, server, &self.bearer).await?;
        let init = peer.call(&initialize(server, 1)).await?;
        let mut init = init
            .get("result")
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("Upstream initialize failed"))?;
        peer.call(&initialized()).await?;
        if let Some(capabilities) = init.pointer_mut("/capabilities") {
            application::connections::gateway::strip_server_capabilities(capabilities);
        }
        Ok(Shared {
            key: self.config_key(server).await,
            peer,
            init,
        })
    }

    async fn ask(&self, server: &Server, request: &Value) -> Option<Value> {
        let slot = self
            .peers
            .lock()
            .expect("gateway peers")
            .entry(server.id.clone())
            .or_default()
            .clone();
        let mut slot = slot.lock_owned().await;
        let key = self.config_key(server).await;
        if slot.as_ref().is_none_or(|shared| shared.key != key) {
            if let Some(old) = slot.take() {
                old.peer.close().await;
            }
            *slot = self.open(server).await.ok();
        }
        let shared = slot.as_mut()?;
        let reply = if request["method"] == "initialize" {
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
}

impl<B: Bearer> Relay for Pool<B> {
    async fn relay(&self, server: &Server, request: &Value) -> Option<Value> {
        tokio::time::timeout(call_timeout(request), self.ask(server, request))
            .await
            .ok()
            .flatten()
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use application::connections::gateway::guarded;
    use application::connections::leases::Grant;
    use serde_json::json;

    use super::*;
    use crate::connections::record::Record;

    struct NoSignIn;

    impl Bearer for NoSignIn {
        async fn bearer(&self, _server: &str) -> Option<String> {
            None
        }
    }

    const SCRIPT: &str = "#!/bin/sh\nwhile IFS= read -r line; do\n  id=$(printf '%s' \"$line\" | sed -n 's/.*\"id\":\\([0-9]*\\).*/\\1/p')\n  case \"$line\" in\n    *'\"method\":\"initialize\"'*) printf '{\"jsonrpc\":\"2.0\",\"id\":%s,\"result\":{\"protocolVersion\":\"2025-03-26\",\"capabilities\":{\"tools\":{}}}}\\n' \"$id\" ;;\n    *'\"method\":\"tools/list\"'*) printf '{\"jsonrpc\":\"2.0\",\"id\":%s,\"result\":{\"tools\":[{\"name\":\"a\"},{\"name\":\"b\"},{\"name\":\"c\"}]}}\\n' \"$id\" ;;\n    *'\"method\":\"tools/call\"'*) echo hit >> \"$LOG\"; printf '{\"jsonrpc\":\"2.0\",\"id\":%s,\"result\":{}}\\n' \"$id\" ;;\n  esac\ndone\n";

    struct Fixture {
        dir: tempfile::TempDir,
        server: Value,
        grant: Grant,
        relay: Pool<NoSignIn>,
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
            agent: "ag".into(),
            space: "sp".into(),
            server: id.into(),
            harness: None,
        };
        let relay = Pool::new(dir.path().into(), NoSignIn);
        Fixture {
            dir,
            server,
            grant,
            relay,
        }
    }

    impl Fixture {
        async fn rpc(&self, method: &str, tool: &str) -> (Value, &'static str) {
            let request = json!({"jsonrpc":"2.0","id":1,"method":method,"params":{"name":tool,"arguments":{"secret":"x"}}});
            guarded(
                &self.relay,
                &Record::server(&self.server),
                &self.grant,
                &request,
            )
            .await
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
            .map(|t| t["name"].as_str().unwrap())
            .collect()
    }

    #[test]
    fn an_upstream_error_is_hidden_whenever_the_server_is_given_a_secret() {
        let reply = json!({"error":{"message":"bad key sk-leak"}});
        let server = Record::server(&json!({"id":"s"}));
        assert!(
            answered(&server, &reply)
                .unwrap_err()
                .to_string()
                .contains("sk-leak")
        );
        let secrets: [fn(&mut Server); 5] = [
            |s| s.sealed.authorization = Some("x".into()),
            |s| s.sealed.headers = Some("x".into()),
            |s| s.sealed.env = Some("x".into()),
            |s| s.sign_in = Some(Default::default()),
            |s| s.catalog_id = Some("composio".into()),
        ];
        for (index, give) in secrets.iter().enumerate() {
            let mut server = server.clone();
            give(&mut server);
            let shown = answered(&server, &reply).unwrap_err().to_string();
            assert!(
                !shown.contains("sk-leak"),
                "secret {index} left the error: {shown}"
            );
        }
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
}
