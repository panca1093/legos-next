//! The routes of engines, their sign-in, and how much of a plan is used.

use std::sync::Arc;

use application::engines::ports::Adapters;
use application::engines::{Caller, Engines, How, Seen, SignInView, Started};
use axum::http::StatusCode;
use domain::engines::{Prepared, Status};
use domain::{Error, Kind, Result};
use laravel::http::{IntoResponse, Response};
use laravel::prelude::{Inject, Params, Request, Router};
use serde::Serialize;
use serde_json::{Value, json};

use crate::error::ApiError;
use crate::http::{body, json_response, query, required, snapshot};
use crate::security::{is_desktop_origin, is_local_peer, same_machine};

type Answer = std::result::Result<Response, ApiError>;

/// `Engine` of the contract.
#[derive(Serialize)]
pub struct EngineResponse<'a> {
    pub id: String,
    pub key: &'a str,
    pub name: &'a str,
    pub driver: &'a str,
    pub command: &'a str,
    pub install_hint: &'a str,
    pub args: &'a [String],
    pub custom: bool,
    pub max_processes: u8,
    pub status: &'a str,
    pub status_note: Option<&'a str>,
    pub installed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prepare: Option<Prepared>,
    pub capabilities: Capabilities,
}

#[derive(Serialize)]
pub struct Capabilities {
    pub mcp_http: Option<bool>,
    pub read_only_mode: bool,
    pub load_session: Option<bool>,
}

fn shown(seen: &Seen) -> Value {
    let engine = &seen.engine;
    json!(EngineResponse {
        id: engine.id(),
        key: &engine.key,
        name: &engine.name,
        driver: "acp",
        command: &engine.command,
        install_hint: engine.install_hint(),
        args: &engine.args,
        custom: engine.custom,
        max_processes: 2,
        status: match (seen.installed, seen.probe.ok) {
            (false, _) => "missing",
            (true, Some(false)) => "degraded",
            (true, _) => "ready",
        },
        status_note: seen.probe.detail.as_deref(),
        installed: seen.installed,
        prepare: seen.prepared,
        capabilities: Capabilities {
            mcp_http: seen.probe.mcp_http,
            read_only_mode: engine.read_only(),
            load_session: seen.probe.load_session,
        },
    })
}

/// `EngineLogin` of the contract.
#[derive(Serialize)]
pub struct SignInResponse<'a> {
    pub signed_in: bool,
    pub state: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth_method: Option<&'a str>,
    pub api_key_supported: bool,
    pub api_key_configured: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active: Option<ActiveResponse<'a>>,
}

#[derive(Serialize)]
pub struct ActiveResponse<'a> {
    pub kind: &'a str,
    pub state: &'a str,
    pub url: Option<&'a str>,
    pub code: Option<&'a str>,
}

fn sign_in(view: &SignInView) -> Response {
    let (auth_method, account) = match &view.status {
        Status::ApiKey => (Some("api_key"), None),
        Status::In(account) => (Some("account"), account.as_deref()),
        Status::Out | Status::Unknown => (None, None),
    };
    let response = SignInResponse {
        signed_in: view.status.is_in(),
        state: view.state,
        auth_method,
        api_key_supported: view.takes_key,
        api_key_configured: view.has_key,
        account,
        active: view.active.as_ref().map(|active| ActiveResponse {
            kind: active.kind,
            state: active.state,
            url: active.page.url.as_deref(),
            code: active.page.code.as_deref(),
        }),
    };
    json_response(StatusCode::OK, json!(response))
}

pub fn routes<A: Adapters>(route: &mut Router) {
    route.get("/engines", engines::<A>);
    route.get("/engines/{id}", engine::<A>);
    route.post("/engines/{id}/prepare", prepare::<A>);
    route.get("/engines/{id}/login", sign_in_state::<A>);
    route.post("/engines/{id}/login", start::<A>);
    route.delete("/engines/{id}/login", cancel::<A>);
    route.post("/engines/{id}/login/code", submit::<A>);
    route.post("/engines/{id}/login/api-key", save_key::<A>);
    route.delete("/engines/{id}/login/api-key", delete_key::<A>);
    route.get("/usage", usage::<A>);
    route.post("/usage/refresh", refresh_usage::<A>);
}

async fn engines<A: Adapters>(engines: Inject<Engines<A>>, _req: Request) -> Answer {
    let (seen, head) = engines.all().await?;
    let items: Vec<Value> = seen.iter().map(shown).collect();
    let data = json!({"items":items,"next_cursor":null});
    Ok(snapshot(data, head, None))
}

async fn engine<A: Adapters>(
    engines: Inject<Engines<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    let (seen, version, head) = engines.one(&id).await?;
    Ok(snapshot(shown(&seen), head, Some(version)))
}

async fn prepare<A: Adapters>(
    engines: Inject<Engines<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    if let Some(slot) = engines.start_preparing(&id)? {
        let engines: Arc<Engines<A>> = engines.into();
        laravel::task::spawn(async move { engines.prepare(slot).await });
    }
    let data = json!({"state":"preparing"});
    Ok(json_response(StatusCode::ACCEPTED, data))
}

fn caller(req: &Request) -> Caller {
    Caller {
        same_machine: same_machine(req.headers()) && is_local_peer(req.ip()),
        desktop: is_desktop_origin(req.headers()),
    }
}

async fn sign_in_state<A: Adapters>(
    engines: Inject<Engines<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let active_only = query(&req, "active_only").as_deref() == Some("true");
    let view = engines.sign_in_state(&id, caller(&req), active_only);
    Ok(sign_in(&view.await?))
}

fn how(req: &Request) -> Result<How> {
    // The body may be left out.
    let data: Value = req.json().unwrap_or(Value::Null);
    let switch = |key: &str| match &data[key] {
        Value::Null => Ok(false),
        value => value
            .as_bool()
            .ok_or_else(|| Error::new(Kind::Validation, format!("{key} must be a boolean"))),
    };
    Ok(How {
        force: switch("force")?,
        manual: switch("manual")?,
    })
}

async fn start<A: Adapters>(
    engines: Inject<Engines<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let started = engines.sign_in(&id, caller(&req), how(&req)).await?;
    let (engine, running) = match started {
        Started::Already(view) => return Ok(sign_in(&view)),
        Started::Running(engine, running) => (engine, running),
    };
    let kind = application::engines::ports::SignIn::kind(&running);
    let engines: Arc<Engines<A>> = engines.into();
    laravel::task::spawn(async move { engines.follow(engine, running).await });
    let data = json!({"state":"starting","kind":kind});
    Ok(json_response(StatusCode::ACCEPTED, data))
}

async fn submit<A: Adapters>(
    engines: Inject<Engines<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let data = body(&req);
    let code = data.as_ref().map_err(Clone::clone);
    let code = code.and_then(|data| required(data, "code", 512));
    engines.submit_code(&id, code).await?;
    let data = json!({"state":"finishing"});
    Ok(json_response(StatusCode::ACCEPTED, data))
}

async fn cancel<A: Adapters>(
    engines: Inject<Engines<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    engines.cancel_sign_in(&id).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn save_key<A: Adapters>(
    engines: Inject<Engines<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let data = body(&req);
    let key = data.as_ref().map_err(Clone::clone);
    let key = key.and_then(|data| required(data, "api_key", 512));
    Ok(sign_in(&engines.save_key(&id, caller(&req), key).await?))
}

async fn delete_key<A: Adapters>(
    engines: Inject<Engines<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    Ok(sign_in(&engines.delete_key(&id, caller(&req)).await?))
}

async fn usage<A: Adapters>(engines: Inject<Engines<A>>, _req: Request) -> Answer {
    let (items, head) = engines.usage().await?;
    Ok(snapshot(json!({"items":items}), head, None))
}

async fn refresh_usage<A: Adapters>(engines: Inject<Engines<A>>, _req: Request) -> Answer {
    let items = engines.refresh_usage().await?;
    Ok(json_response(StatusCode::OK, json!({"items":items})))
}

#[cfg(test)]
mod tests {
    use application::engines::ports::{Active, Page};
    use domain::engines::{Probe, UsageItem, presets};

    use super::*;
    use crate::contract::{keys, listed};

    #[test]
    fn engines_sign_in_and_usage_have_the_fields_of_the_contract() {
        let seen = Seen {
            engine: presets().remove(0),
            installed: true,
            probe: Probe::default(),
            prepared: Some(Prepared {
                state: "ready",
                cause: None,
            }),
        };
        let active = Active {
            kind: "device_code",
            state: "waiting",
            page: Page {
                url: None,
                code: None,
            },
        };
        let item = UsageItem {
            engine_id: String::new(),
            plan: None,
            state: "ok".into(),
            percent: None,
            resets_at: None,
            windows: vec![],
            fetched_at: String::new(),
        };
        let account = SignInResponse {
            signed_in: true,
            state: "signed_in",
            auth_method: Some("account"),
            api_key_supported: true,
            api_key_configured: false,
            account: Some("a@b.c"),
            active: Some(ActiveResponse {
                kind: active.kind,
                state: active.state,
                url: None,
                code: None,
            }),
        };
        let schema = |name: &str| listed(&[&format!("\n    {name}:\n")]);
        assert_eq!(keys(shown(&seen)), schema("Engine"));
        assert_eq!(keys(account), schema("EngineLogin"));
        assert_eq!(keys(item), schema("Usage"));
    }
}
