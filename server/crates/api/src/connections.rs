//! The routes of MCP servers.

use std::collections::BTreeMap;

use application::connections::ports::{Adapters, HarnessFiles};
use application::connections::{Change, Connections, Given};
use axum::http::StatusCode;
use domain::connections::servers::{Allow, ToolPolicy, check_policy};
use domain::connections::{Harnesses, Scope, bad_scope};
use domain::{Error, Kind, Result};
use laravel::http::{IntoResponse, Response};
use laravel::prelude::{Inject, Params, Request, Router};
use serde_json::{Value, json};

use crate::error::ApiError;
use crate::http::{body, etag, if_match, json_response, put_header, required, snapshot};

type Answer = std::result::Result<Response, ApiError>;

/// A scope as sent. Refuses what the rules of a scope do not allow.
pub fn scope(value: &Value) -> Result<Scope> {
    let harnesses = match &value["harnesses"] {
        Value::String(all) if all == "all" => Harnesses::All,
        Value::Array(list) => Harnesses::Only(
            list.iter()
                .map(|item| item.as_str().map(Into::into).ok_or_else(bad_scope))
                .collect::<Result<_>>()?,
        ),
        _ => return Err(bad_scope()),
    };
    let mut scope = Scope {
        harnesses,
        agents: BTreeMap::new(),
    };
    scope.check()?;
    let agents = value["agents"].as_object().ok_or_else(bad_scope)?;
    scope.agents = agents
        .iter()
        .map(|(id, mode)| (id.clone(), mode.as_str().unwrap_or_default().to_owned()))
        .collect();
    scope.check_agents()?;
    Ok(scope)
}

fn policy(value: &Value) -> Result<ToolPolicy> {
    let map = value
        .as_object()
        .ok_or_else(domain::connections::servers::bad_policy)?;
    let policy: ToolPolicy = map
        .iter()
        .map(|(agent, tools)| {
            let allow = match tools {
                Value::String(all) if all == "all" => Allow::All,
                Value::Array(list) if list.iter().all(Value::is_string) => Allow::Only(
                    list.iter()
                        .filter_map(|name| name.as_str().map(Into::into))
                        .collect(),
                ),
                _ => Allow::Unknown,
            };
            (agent.clone(), allow)
        })
        .collect();
    check_policy(&policy)?;
    Ok(policy)
}

fn texts(value: Option<&Value>) -> Given<BTreeMap<String, Option<String>>> {
    match value {
        None => Given::Nothing,
        Some(Value::Null) => Given::Cleared,
        Some(Value::Object(map)) => Given::Set(
            map.iter()
                .map(|(key, value)| (key.clone(), value.as_str().map(Into::into)))
                .collect(),
        ),
        Some(_) => Given::Wrong,
    }
}

/// The fields of a server that a request names.
pub fn change(input: &Value) -> Change {
    let text = |key: &str| {
        input
            .get(key)
            .map(|value| value.as_str().unwrap_or_default().to_owned())
    };
    Change {
        name: text("name"),
        transport: text("transport"),
        endpoint: text("endpoint"),
        description: input
            .get("description")
            .map(|value| value.as_str().map(Into::into).ok_or(())),
        enabled: input.get("enabled").map(|value| value.as_bool().ok_or(())),
        scope: input.get("scope").map(scope),
        tools_allowed: input.get("tools_allowed").map(policy),
        authorization: match input.get("authorization") {
            None => Given::Nothing,
            Some(Value::Null) => Given::Cleared,
            Some(Value::String(value)) => Given::Set(value.clone()),
            Some(_) => Given::Wrong,
        },
        headers: texts(input.get("headers")),
        env: texts(input.get("env")),
    }
}

pub fn routes<A: Adapters>(route: &mut Router) {
    route.get("/mcp-servers", servers::<A>);
    route.get("/mcp-servers/{id}", server::<A>);
    route.patch("/mcp-servers/{id}", update::<A>);
    route.delete("/mcp-servers/{id}", delete::<A>);
    route.post("/mcp-servers/{id}/confirm", confirm::<A>);
    route.post("/mcp-servers/{id}/test", test::<A>);
    route.put("/mcp-servers/{id}/install/{harness}", install::<A>);
    route.put("/mcp-servers/{id}/sync/{harness}", install::<A>);
}

async fn servers<A: Adapters>(connections: Inject<Connections<A>>, _req: Request) -> Answer {
    let (views, head) = connections.all().await?;
    Ok(snapshot(
        json!({"items":views,"next_cursor":null}),
        head,
        None,
    ))
}

async fn server<A: Adapters>(
    connections: Inject<Connections<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    let (view, version, head) = connections.one(&id).await?;
    Ok(snapshot(json!(view), head, Some(version)))
}

async fn update<A: Adapters>(
    connections: Inject<Connections<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let input = body(&req)?;
    let (view, head, version) = connections
        .update(&id, if_match(&req), change(&input))
        .await?;
    Ok(snapshot(json!(view), head, Some(version)))
}

async fn confirm<A: Adapters>(
    connections: Inject<Connections<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let input = body(&req)?;
    let endpoint = required(&input, "endpoint", 4096)?;
    let (view, head, version) = connections
        .confirm(&id, if_match(&req), endpoint, input["transport"].as_str())
        .await?;
    Ok(snapshot(json!(view), head, Some(version)))
}

async fn test<A: Adapters>(
    connections: Inject<Connections<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    let tested = connections.test(&id).await?;
    let mut reply = json!({
        "ok": tested.ok,
        "status": tested.status,
        "latency_ms": tested.latency_ms,
        "tools": tested.tools,
    });
    if let Some(error) = tested.error {
        reply["error"] = json!(error);
    }
    Ok(json_response(StatusCode::OK, reply))
}

async fn delete<A: Adapters>(
    connections: Inject<Connections<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    connections.delete(&id).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn install<A: Adapters>(
    connections: Inject<Connections<A>>,
    Params((id, harness)): Params<(String, String)>,
    req: Request,
) -> Answer {
    if !connections.harness.supports(&harness) {
        return Err(
            Error::new(Kind::InvalidTransition, "This harness is not supported yet").into(),
        );
    }
    let enabled = body(&req)?["enabled"]
        .as_bool()
        .ok_or_else(|| Error::new(Kind::Validation, "enabled must be a boolean"))?;
    connections.install(&id, &harness, enabled).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// A new server as an answer, with the version it starts with.
pub fn created(view: &domain::connections::servers::View) -> Response {
    let mut response = json_response(StatusCode::CREATED, json!(view));
    put_header(&mut response, "etag", etag(1));
    response
}
