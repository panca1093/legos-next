//! What the harnesses of this machine hold, and taking it into Studio.

use application::connections::Connections;
use application::connections::ports::Adapters;
use application::connections::takeover::Sources;
use axum::http::StatusCode;
use laravel::http::Response;
use laravel::prelude::{Inject, Request, Router};
use serde_json::json;

use crate::error::ApiError;
use crate::http::{body, json_response, required};

type Answer = std::result::Result<Response, ApiError>;

pub fn takeover_routes<A: Adapters, S: Sources + 'static>(route: &mut Router) {
    route.get("/harness/found", found::<A, S>);
    route.post("/harness/found/copy", copy::<A, S>);
    route.post("/harness/found/move", r#move::<A, S>);
}

async fn found<A: Adapters, S: Sources + 'static>(
    connections: Inject<Connections<A>>,
    sources: Inject<S>,
    _req: Request,
) -> Answer {
    Ok(json_response(
        StatusCode::OK,
        connections.discovery(&*sources).await?,
    ))
}

async fn copy<A: Adapters, S: Sources + 'static>(
    connections: Inject<Connections<A>>,
    sources: Inject<S>,
    req: Request,
) -> Answer {
    let input = body(&req)?;
    let id = required(&input, "source_id", 128)?;
    let done = connections.import_found(&*sources, id, "copy").await?;
    Ok(json_response(
        StatusCode::OK,
        json!({"kind": done.kind, "id": done.id}),
    ))
}

async fn r#move<A: Adapters, S: Sources + 'static>(
    connections: Inject<Connections<A>>,
    sources: Inject<S>,
    req: Request,
) -> Answer {
    let input = body(&req)?;
    let id = required(&input, "source_id", 128)?;
    let confirmation = required(&input, "confirmation", 128)?;
    Ok(json_response(
        StatusCode::OK,
        connections.move_found(&*sources, id, confirmation).await?,
    ))
}
