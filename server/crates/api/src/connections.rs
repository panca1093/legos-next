//! The routes of MCP servers.

mod delivery;
mod takeover;
pub use delivery::{StudioTools, capabilities, chat_kind, gateway, proxy, studio, trial_routes};
pub use takeover::takeover_routes;

use std::collections::BTreeMap;

use application::connections::ports::SignInAdapters;
use application::connections::ports::{Adapters, Composio, HarnessFiles, Node};
use application::connections::{
    Access, Add, Change, Connections, Files, Given, Import, New, SignIns,
};
use application::ports::Changes;
use axum::http::StatusCode;
use domain::connections::servers::{Allow, ToolPolicy, check_policy};
use domain::connections::skills::Version;
use domain::connections::{Harnesses, Scope, bad_scope};
use domain::{Error, Kind, Result};
use laravel::http::{IntoResponse, Response};
use laravel::prelude::{Inject, Params, Request, Router};
use serde_json::{Value, json};

use crate::error::ApiError;
use crate::http::{body, etag, if_match, json_response, put_header, query, required, snapshot};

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
    route.post("/mcp-servers", create::<A>);
    route.get("/connectors/catalog", catalog::<A>);
    route.put("/composio/key", save_key::<A>);
    route.delete("/composio/key", delete_key::<A>);
    route.get("/composio/apps", apps::<A>);
    route.post("/composio/apps/{slug}/connect", connect::<A>);
    route.get("/mcp-servers/{id}", server::<A>);
    route.patch("/mcp-servers/{id}", update::<A>);
    route.delete("/mcp-servers/{id}", delete::<A>);
    route.post("/mcp-servers/{id}/confirm", confirm::<A>);
    route.post("/mcp-servers/{id}/test", test::<A>);
    route.put("/mcp-servers/{id}/install/{harness}", install::<A>);
    route.put("/mcp-servers/{id}/sync/{harness}", install::<A>);
    route.put("/skills/{slug}/install/{harness}", install_skill::<A>);
    route.put("/skills/{slug}/sync/{harness}", install_skill::<A>);
    route.get("/gateway", gateway_state::<A>);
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

/// Whether an install is asked for, of a harness that Studio can write to.
fn wanted<A: Adapters>(
    connections: &Connections<A>,
    harness: &str,
    req: &Request,
) -> std::result::Result<bool, ApiError> {
    if !connections.harness.supports(harness) {
        return Err(
            Error::new(Kind::InvalidTransition, "This harness is not supported yet").into(),
        );
    }
    Ok(body(req)?["enabled"]
        .as_bool()
        .ok_or_else(|| Error::new(Kind::Validation, "enabled must be a boolean"))?)
}

async fn install<A: Adapters>(
    connections: Inject<Connections<A>>,
    Params((id, harness)): Params<(String, String)>,
    req: Request,
) -> Answer {
    let enabled = wanted(&connections, &harness, &req)?;
    connections.install(&id, &harness, enabled).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn install_skill<A: Adapters>(
    connections: Inject<Connections<A>>,
    Params((slug, harness)): Params<(String, String)>,
    req: Request,
) -> Answer {
    let enabled = wanted(&connections, &harness, &req)?;
    connections.install_skill(&slug, &harness, enabled).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn gateway_state<A: Adapters>(connections: Inject<Connections<A>>, _req: Request) -> Answer {
    let (gateway, head) = connections.gateway().await?;
    Ok(snapshot(json!(gateway), head, None))
}

async fn create<A: Adapters>(connections: Inject<Connections<A>>, req: Request) -> Answer {
    let input = body(&req)?;
    let allow_agent = input["allow_agent"].as_str();
    let view = match input["catalog_id"].as_str() {
        Some(catalog_id) => {
            connections
                .add_from_catalog(Add {
                    catalog_id,
                    url_variable: input["url_variable"].as_str(),
                    allow_agent,
                    enabled: input["enabled"].as_bool(),
                })
                .await?
        }
        None => {
            let agent = allow_agent.filter(|agent| !agent.is_empty());
            connections
                .create(New {
                    change: change(&input),
                    scope: agent.map(|agent| Scope::of_agent(Some(agent))),
                    ..New::default()
                })
                .await?
        }
    };
    let mut response = json_response(StatusCode::CREATED, json!(view));
    put_header(&mut response, "etag", etag(1));
    Ok(response)
}

async fn catalog<A: Adapters>(connections: Inject<Connections<A>>, req: Request) -> Answer {
    let category = query(&req, "category");
    let agent = query(&req, "agent_id");
    let (entries, head) = connections
        .catalog(category.as_deref(), agent.as_deref())
        .await?;
    Ok(snapshot(
        json!({"items":entries,"next_cursor":null}),
        head,
        None,
    ))
}

async fn save_key<A: Adapters>(connections: Inject<Connections<A>>, req: Request) -> Answer {
    let input = body(&req)?;
    connections
        .save_composio_key(input["key"].as_str().unwrap_or_default())
        .await?;
    Ok(json_response(StatusCode::OK, json!({"has_key":true})))
}

async fn delete_key<A: Adapters>(connections: Inject<Connections<A>>, _req: Request) -> Answer {
    connections.composio.delete_key()?;
    Ok(json_response(StatusCode::OK, json!({"has_key":false})))
}

async fn apps<A: Adapters>(connections: Inject<Connections<A>>, req: Request) -> Answer {
    let limit = query(&req, "limit")
        .and_then(|value| value.parse().ok())
        .map_or(30, |value: usize| value.clamp(1, 100));
    let apps = connections
        .composio
        .apps(
            &query(&req, "query").unwrap_or_default(),
            &query(&req, "cursor").unwrap_or_default(),
            limit,
        )
        .await?;
    Ok(json_response(StatusCode::OK, json!(apps)))
}

async fn connect<A: Adapters>(
    connections: Inject<Connections<A>>,
    Params(slug): Params<String>,
    _req: Request,
) -> Answer {
    let url = connections.connect_composio_app(&slug).await?;
    Ok(json_response(StatusCode::OK, json!({"url":url})))
}

/// How long a sign-in waits for the browser.
const PENDING_SECONDS: i64 = 600;

pub fn sign_in_routes<A: Adapters, S: SignInAdapters>(route: &mut Router) {
    route.post("/mcp-servers/{id}/sign-in", start::<A, S>);
    route.delete("/mcp-servers/{id}/sign-in", sign_out::<A, S>);
    route.post("/mcp-servers/{id}/sign-in/finish", finish::<A, S>);
}

/// Running engines read the new sign-in, and clients hear of it.
fn signed<A: Adapters>(connections: &Connections<A>) {
    connections.node.restart_engines();
    connections.node.notify();
}

async fn start<A: Adapters, S: SignInAdapters>(
    connections: Inject<Connections<A>>,
    sign_ins: Inject<SignIns<S>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    let started = sign_ins.start(&id, &sign_ins.redirect).await?;
    connections.node.notify();
    let expires_at = (chrono::Utc::now() + chrono::Duration::seconds(PENDING_SECONDS))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    Ok(json_response(
        StatusCode::OK,
        json!({"authorization_url":started.authorization_url,"expires_at":expires_at}),
    ))
}

async fn finish<A: Adapters, S: SignInAdapters>(
    connections: Inject<Connections<A>>,
    sign_ins: Inject<SignIns<S>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let input = body(&req)?;
    let pasted = url::Url::parse(required(&input, "callback_url", 4096)?)
        .map_err(|_| Error::new(Kind::Validation, "callback_url is not a valid URL"))?;
    let param = |key: &str| {
        pasted
            .query_pairs()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
    };
    let invalid = |detail: &str| ApiError(Error::new(Kind::Validation, detail));
    let state = param("state").ok_or_else(|| invalid("The pasted URL has no state"))?;
    if server_of(&state) != Some(id.as_str()) {
        return Err(invalid("Unknown sign-in state"));
    }
    if param("error").is_some() {
        let _ = sign_ins.take_pending(&id, &state).await;
        return Err(invalid("The sign-in was declined"));
    }
    let code = param("code").ok_or_else(|| invalid("The pasted URL has no code"))?;
    let (view, head, version) = sign_ins.complete(&id, &state, &code).await?;
    signed(&connections);
    Ok(snapshot(json!(view), head, Some(version)))
}

async fn sign_out<A: Adapters, S: SignInAdapters>(
    connections: Inject<Connections<A>>,
    sign_ins: Inject<SignIns<S>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    let (view, head, version) = sign_ins.sign_out(&id).await?;
    signed(&connections);
    Ok(snapshot(json!(view), head, Some(version)))
}

/// The state names its server before the dot.
fn server_of(state: &str) -> Option<&str> {
    state.rsplit_once('.').map(|(id, _)| id)
}

fn page(status: StatusCode, message: &str) -> Response {
    let html = format!(
        "<!doctype html><meta charset=utf-8><title>Legos Studio</title><body style=\"font:16px system-ui;margin:4rem auto;max-width:28rem\"><h1>Legos Studio</h1><p>{message}</p>"
    );
    let mut res = (status, html).into_response();
    for (name, value) in [
        ("content-type", "text/html; charset=utf-8"),
        ("cache-control", "no-store"),
        ("referrer-policy", "no-referrer"),
    ] {
        put_header(&mut res, name, value.into());
    }
    res
}

/// Where the browser returns from a sign-in. No login: the one-time state is the proof.
pub async fn callback<A: Adapters, S: SignInAdapters>(
    connections: Inject<Connections<A>>,
    sign_ins: Inject<SignIns<S>>,
    req: Request,
) -> Response {
    let invalid = || page(StatusCode::BAD_REQUEST, "This sign-in link is not valid.");
    let Some(state) = query(&req, "state") else {
        return invalid();
    };
    let Some(id) = server_of(&state).map(str::to_owned) else {
        return invalid();
    };
    if query(&req, "error").is_some() {
        let _ = sign_ins.take_pending(&id, &state).await;
        return page(
            StatusCode::BAD_REQUEST,
            "The sign-in was declined. You can close this tab.",
        );
    }
    let Some(code) = query(&req, "code") else {
        return invalid();
    };
    match sign_ins.complete(&id, &state, &code).await {
        Ok(_) => {
            signed(&connections);
            page(
                StatusCode::OK,
                "Signed in. You can close this tab and return to Studio.",
            )
        }
        Err(_) => page(
            StatusCode::BAD_REQUEST,
            "The sign-in could not be completed. Start it again from Studio.",
        ),
    }
}

pub fn skill_routes<A: Adapters>(route: &mut Router) {
    route.get("/skills", skills::<A>);
    route.post("/skills/import", import_skill::<A>);
    route.get("/skills/{slug}", skill::<A>);
    route.patch("/skills/{slug}", set_access::<A>);
    route.put("/skills/{slug}", edit_skill::<A>);
    route.get("/skills/{slug}/versions/{hash}", skill_version::<A>);
    route.get("/skills/{slug}/versions/{hash}/files", skill_files::<A>);
    route.post("/skills/{slug}/versions/{hash}/restore", restore_skill::<A>);
    route.get("/skills/{slug}/inputs", inputs::<A>);
    route.post("/skills/{slug}/inputs", add_input::<A>);
    route.put("/skills/{slug}/inputs/{input_id}", change_input::<A>);
    route.delete("/skills/{slug}/inputs/{input_id}", remove_input::<A>);
    route.get("/agents/{agent_id}/skills", agent_skills::<A>);
    route.post(
        "/agents/{agent_id}/skills/{slug}/confirm",
        confirm_skill::<A>,
    );
}

fn list<T: serde::Serialize>(items: T, head: i64) -> Response {
    snapshot(json!({"items":items,"next_cursor":null}), head, None)
}

fn saved(version: &Version, created: bool) -> Response {
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    json_response(status, json!(version))
}

async fn skills<A: Adapters>(connections: Inject<Connections<A>>, _req: Request) -> Answer {
    let (versions, head) = connections.skills().await?;
    Ok(list(versions, head))
}

async fn skill<A: Adapters>(
    connections: Inject<Connections<A>>,
    Params(slug): Params<String>,
    _req: Request,
) -> Answer {
    let (versions, head) = connections.skill(&slug).await?;
    Ok(snapshot(
        json!({"slug":slug,"latest":versions[0],"versions":versions}),
        head,
        None,
    ))
}

async fn skill_version<A: Adapters>(
    connections: Inject<Connections<A>>,
    Params((slug, hash)): Params<(String, String)>,
    _req: Request,
) -> Answer {
    let (version, head) = connections.skill_version(&slug, &hash).await?;
    Ok(snapshot(json!(version), head, None))
}

async fn set_access<A: Adapters>(
    connections: Inject<Connections<A>>,
    Params(slug): Params<String>,
    req: Request,
) -> Answer {
    let input = body(&req)?;
    let change = input.get("scope_change");
    let invalid = |detail: &str| ApiError(Error::new(Kind::Validation, detail));
    if change.is_some() && input.get("scope").is_some() {
        return Err(invalid("Choose either scope or scope_change"));
    }
    let enabled = match input.get("enabled") {
        Some(Value::Bool(flag)) => Some(*flag),
        None if input.get("scope").is_some() || change.is_some() => None,
        _ => return Err(invalid("enabled must be a boolean")),
    };
    let given = input.get("scope").map(scope).transpose()?;
    let change = change
        .map(|change| Ok::<_, Error>((scope(&change["before"])?, scope(&change["after"])?)))
        .transpose()?;
    let version = connections
        .set_skill_access(
            &slug,
            Access {
                enabled,
                scope: given,
                change,
            },
        )
        .await?;
    Ok(json_response(StatusCode::OK, json!(version)))
}

async fn import_skill<A: Adapters>(connections: Inject<Connections<A>>, req: Request) -> Answer {
    let input = body(&req)?;
    let text = |key: &str| input[key].as_str().unwrap_or_default();
    let from = if text("git_url").is_empty() {
        Import::Folder { path: text("path") }
    } else {
        Import::Git {
            url: text("git_url"),
            commit: text("commit"),
        }
    };
    let (version, created) = connections
        .import_skill(from, input.get("scope").map(scope))
        .await?;
    Ok(saved(&version, created))
}

async fn edit_skill<A: Adapters>(
    connections: Inject<Connections<A>>,
    Params(slug): Params<String>,
    req: Request,
) -> Answer {
    let input = body(&req)?;
    let files: Files = input["files"]
        .as_object()
        .ok_or_else(|| {
            Error::new(
                Kind::Validation,
                "files must be an object mapping paths to text",
            )
        })?
        .iter()
        .map(|(path, text)| (path.clone(), text.as_str().map(Into::into)))
        .collect();
    let (version, created) = connections.edit_skill(&slug, files).await?;
    Ok(saved(&version, created))
}

async fn restore_skill<A: Adapters>(
    connections: Inject<Connections<A>>,
    Params((slug, hash)): Params<(String, String)>,
    _req: Request,
) -> Answer {
    let version = connections.restore_skill(&slug, &hash).await?;
    Ok(json_response(StatusCode::OK, json!(version)))
}

async fn skill_files<A: Adapters>(
    connections: Inject<Connections<A>>,
    Params((slug, hash)): Params<(String, String)>,
    _req: Request,
) -> Answer {
    let (read, head) = connections.skill_files(&slug, &hash).await?;
    Ok(snapshot(
        json!({"slug":slug,"hash":hash,"files":read.files,"skipped":read.skipped}),
        head,
        None,
    ))
}

async fn inputs<A: Adapters>(
    connections: Inject<Connections<A>>,
    Params(slug): Params<String>,
    _req: Request,
) -> Answer {
    let (inputs, head) = connections.skill_inputs(&slug).await?;
    Ok(list(inputs, head))
}

async fn save_input<A: Adapters>(
    connections: &Connections<A>,
    slug: &str,
    id: Option<&str>,
    req: &Request,
) -> Answer {
    let input = body(req)?;
    let text = |key: &str| input[key].as_str().unwrap_or_default();
    let (stored, new) = connections
        .save_skill_input(slug, id, text("name"), text("text"))
        .await?;
    let status = if new {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok(json_response(status, json!(stored)))
}

async fn add_input<A: Adapters>(
    connections: Inject<Connections<A>>,
    Params(slug): Params<String>,
    req: Request,
) -> Answer {
    save_input(&connections, &slug, None, &req).await
}

async fn change_input<A: Adapters>(
    connections: Inject<Connections<A>>,
    Params((slug, id)): Params<(String, String)>,
    req: Request,
) -> Answer {
    save_input(&connections, &slug, Some(&id), &req).await
}

async fn remove_input<A: Adapters>(
    connections: Inject<Connections<A>>,
    Params((slug, id)): Params<(String, String)>,
    _req: Request,
) -> Answer {
    connections.remove_skill_input(&slug, &id).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn agent_skills<A: Adapters>(
    connections: Inject<Connections<A>>,
    Params(agent): Params<String>,
    _req: Request,
) -> Answer {
    let (refs, head) = connections.agent_skills(&agent).await?;
    let views: Vec<_> = refs.iter().map(|r| r.view()).collect();
    Ok(list(views, head))
}

async fn confirm_skill<A: Adapters>(
    connections: Inject<Connections<A>>,
    Params((agent, slug)): Params<(String, String)>,
    req: Request,
) -> Answer {
    let input = body(&req)?;
    let hash = required(&input, "hash", 128)?;
    let skill = connections.confirm_skill(&agent, &slug, hash).await?;
    Ok(json_response(StatusCode::OK, json!(skill.view())))
}
