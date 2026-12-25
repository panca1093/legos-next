//! What engines talk to: Studio's own tools, the gateway to other servers, and the proxy of harnesses.

use std::sync::Arc;
use std::time::Duration;

use application::connections::delivery::Keys;
use application::connections::gateway::{
    Gateway, GatewayAdapters, ProxySide, strip_harness_capabilities, strip_server_capabilities,
    unavailable,
};
use application::connections::leases::{Leases, Session};
use application::connections::report::Report;
use application::connections::trial::{TrialAdapters, Trials, TryIt};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::StatusCode;
use domain::connections::delivery::call_seconds;
use domain::connections::servers::Server;
use domain::{Error, Kind};
use laravel::context::Context;
use laravel::http::{IntoResponse, Response};
use laravel::prelude::{Inject, Params, Request, Router};
use serde_json::{Value, json};

use crate::error::{ApiError, problem};
use crate::http::{body, json_response};
use crate::security::{bearer, is_local_peer};

type Answer = std::result::Result<Response, ApiError>;

/// Studio's own tools, which belong to the areas of chats and work.
pub trait StudioTools: Send + Sync {
    type Chat: Clone + Send + Sync;
    fn leases(&self) -> &Leases<Self::Chat>;
    fn keys(&self) -> &impl Keys;
    /// The tools of a session, with those of its memory.
    fn list(
        &self,
        session: &Session<Self::Chat>,
    ) -> impl Future<Output = Result<Vec<Value>, ApiError>> + Send;
    /// Calls one tool. A refusal is `{code, detail}`, which the agent gets to read.
    fn call(
        &self,
        session: &Session<Self::Chat>,
        name: &str,
        args: &Value,
    ) -> impl Future<Output = Result<Result<Value, Value>, ApiError>> + Send;
}

fn no_token() -> ApiError {
    ApiError(Error::new(
        Kind::Unauthenticated,
        "A valid ACP session token is required",
    ))
}

/// The `chat_kind` of `GET /agents/{id}/capabilities`.
pub fn chat_kind(query: Option<String>) -> domain::Result<String> {
    let kind = query.unwrap_or_else(|| "agent_chat".into());
    if matches!(kind.as_str(), "agent_chat" | "home" | "session" | "issue") {
        return Ok(kind);
    }
    Err(domain::Error::new(
        domain::Kind::Validation,
        "chat_kind must be agent_chat, home, session or issue",
    ))
}

/// The answer of `GET /agents/{id}/capabilities`.
pub fn capabilities(agent_id: &str, engine_id: String, chat_kind: &str, report: Report) -> Value {
    let mut out = json!({
        "agent_id": agent_id, "engine_id": engine_id, "chat_kind": chat_kind,
        "items": report.items,
    });
    if let Some(harness) = report.harness {
        out["harness"] = json!(harness);
    }
    if let Some(observation) = report.observation {
        out["native_observation"] = observation;
    }
    out
}

/// `POST /mcp`: Studio as an MCP server, with the token of one session.
pub async fn studio<T: StudioTools>(tools: &T, req: Request) -> Answer {
    let session = bearer(req.headers())
        .and_then(|token| tools.leases().session(&tools.keys().hash(token)))
        .ok_or_else(no_token)?;
    let request = body(&req)?;
    let id = request.get("id");
    if id.is_none() {
        return Ok(StatusCode::ACCEPTED.into_response());
    }
    let result = match request["method"].as_str().unwrap_or_default() {
        "initialize" => {
            let asked = &request["params"]["protocolVersion"];
            let version = if asked == "2024-11-05" {
                "2024-11-05"
            } else {
                "2025-03-26"
            };
            json!({"protocolVersion":version,"capabilities":{"tools":{}},
                "serverInfo":{"name":"legos","version":env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools":tools.list(&session).await?}),
        "tools/call" => {
            let name = request["params"]["name"].as_str().unwrap_or_default();
            match tools
                .call(&session, name, &request["params"]["arguments"])
                .await?
            {
                Ok(result) => json!({"content":[{"type":"text","text":result.to_string()}]}),
                Err(refusal) => {
                    json!({"isError":true,"content":[{"type":"text","text":refusal.to_string()}]})
                }
            }
        }
        _ => {
            return Ok(json_response(
                StatusCode::OK,
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Unknown method"}}),
            ));
        }
    };
    Ok(json_response(
        StatusCode::OK,
        json!({"jsonrpc":"2.0","id":id,"result":result}),
    ))
}

/// `POST /mcp/s/{id}`: one server through Studio, with the token of one session for it.
pub async fn gateway<G: GatewayAdapters>(
    gateway: &Gateway<G>,
    leases: &Leases<impl Clone>,
    keys: &impl Keys,
    server: &str,
    req: Request,
) -> Response {
    let Some(grant) = bearer(req.headers()).and_then(|token| leases.grant(&keys.hash(token)))
    else {
        return no_token().into_response();
    };
    if grant.server != server {
        return problem(
            StatusCode::FORBIDDEN,
            "forbidden",
            "This session token is not valid for this server",
            None,
        );
    }
    let request = match body(&req) {
        Ok(request) => request,
        Err(error) => return ApiError(error).into_response(),
    };
    if request.get("id").is_none() {
        return StatusCode::ACCEPTED.into_response();
    }
    json_response(StatusCode::OK, gateway.dispatch(&grant, &request).await)
}

/// `GET /mcp-proxy/{harness}/{id}`: an installed harness, which proves on the socket that it may.
pub async fn proxy<G: GatewayAdapters, P: ProxySide>(
    gateway: Arc<Gateway<G>>,
    side: Arc<P>,
    harness: String,
    id: String,
    upgrade: WebSocketUpgrade,
    req: Request,
) -> Answer {
    if req.headers().contains_key("origin") || !is_local_peer(req.ip()) || !side.supports(&harness)
    {
        return Err(ApiError(Error::new(
            Kind::Unauthenticated,
            "A valid local MCP proxy is required",
        )));
    }
    let key = side.key().await?;
    let context = Context::current().ok_or_else(Error::internal)?;
    Ok(Response::from_http(
        upgrade
            .max_message_size(8 * 1024 * 1024)
            .on_upgrade(move |mut socket| async move {
                let proven = tokio::time::timeout(
                    Duration::from_secs(2),
                    authenticate(&*side, &mut socket, &key),
                )
                .await;
                if proven.is_ok_and(|valid| valid) {
                    context
                        .scope(relay(gateway, side, socket, harness, id))
                        .await;
                }
            }),
    ))
}

async fn authenticate<P: ProxySide>(side: &P, socket: &mut WebSocket, key: &P::Key) -> bool {
    let (Some(Ok(Message::Text(client))), Ok(server)) = (socket.recv().await, side.nonce()) else {
        return false;
    };
    if client.len() != 64 || !client.bytes().all(|c| c.is_ascii_hexdigit()) {
        return false;
    }
    let proof = side.sign(key, "server", &client, &server);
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
    side.verify(key, "client", &client, &server, &proof)
}

/// One connection to the server for one socket, opened by `initialize` and kept while its grant lasts.
async fn relay<G: GatewayAdapters, P: ProxySide>(
    gateway: Arc<Gateway<G>>,
    side: Arc<P>,
    mut socket: WebSocket,
    harness: String,
    id: String,
) {
    let mut session: Option<(String, P::Upstream)> = None;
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
        let initialize = request["method"] == "initialize";
        if initialize {
            strip_harness_capabilities(&mut request);
        }
        let seconds = call_seconds(request["method"].as_str().unwrap_or_default());
        let outcome = tokio::time::timeout(Duration::from_secs(seconds), async {
            let previous = session.as_ref().map(|(revision, _)| revision.as_str());
            let server: Server = gateway
                .authorize_harness(&harness, &id, &request, previous)
                .await
                .ok()
                .flatten()?;
            let revision = server.revision(&harness)?.to_owned();
            if initialize {
                if let Some((_, previous)) = session.take() {
                    side.close(previous).await;
                }
                session = Some((revision, side.dial(&server).await?));
            }
            let (_, upstream) = session.as_mut()?;
            side.call(upstream, &request).await
        })
        .await
        .ok()
        .flatten();
        let mut reply = match outcome {
            Some(reply) => reply,
            None => {
                if let Some((_, upstream)) = session.take() {
                    side.close(upstream).await;
                }
                unavailable(&request)
            }
        };
        if initialize && let Some(capabilities) = reply.pointer_mut("/result/capabilities") {
            strip_server_capabilities(capabilities);
        }
        if socket
            .send(Message::Text(reply.to_string().into()))
            .await
            .is_err()
        {
            break;
        }
    }
    if let Some((_, upstream)) = session {
        side.close(upstream).await;
    }
}

/// The fields of a request that tries a skill.
fn asked(input: &Value) -> TryIt<'_> {
    let text = |key: &str| input[key].as_str().unwrap_or_default();
    TryIt {
        agent: text("agent_id"),
        text: text("text"),
        input_id: text("input_id"),
    }
}

pub fn trial_routes<A: TrialAdapters>(route: &mut Router) {
    route.post("/skills/{slug}/test", test_skill::<A>);
    route.post("/skills/{slug}/compare", compare_skill::<A>);
}

async fn test_skill<A: TrialAdapters>(
    trials: Inject<Trials<A>>,
    Params(slug): Params<String>,
    req: Request,
) -> Answer {
    let input = body(&req)?;
    let ready = trials.prepare(&slug, asked(&input)).await?;
    let hash = input["hash"].as_str().unwrap_or_default();
    let skill = trials.version(&ready, &slug, hash).await?;
    let outcome = trials.run(&ready, &skill).await?;
    Ok(json_response(StatusCode::OK, outcome.answer()))
}

async fn compare_skill<A: TrialAdapters>(
    trials: Inject<Trials<A>>,
    Params(slug): Params<String>,
    req: Request,
) -> Answer {
    let input = body(&req)?;
    let ready = trials.prepare(&slug, asked(&input)).await?;
    let a = input["a"].as_str().unwrap_or_default();
    let b = input["b"].as_str().unwrap_or_default();
    if a.is_empty() || b.is_empty() {
        return Err(ApiError(Error::new(
            Kind::Validation,
            "Expected version hashes a and b",
        )));
    }
    let first = trials.version(&ready, &slug, a).await?;
    let second = trials.version(&ready, &slug, b).await?;
    let first = trials.run(&ready, &first).await?;
    let second = trials.run(&ready, &second).await?;
    Ok(json_response(
        StatusCode::OK,
        json!({"a": first.answer(), "b": second.answer()}),
    ))
}
