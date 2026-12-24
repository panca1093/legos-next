//! The routes of chats and sessions.

use application::chat::Chats;
use application::chat::ports::Adapters;
use axum::http::StatusCode;
use domain::chat::ExternalFilter;
use domain::{Error, Kind};
use laravel::http::Response;
use laravel::prelude::{Inject, Request, Router};
use serde_json::json;

use crate::error::ApiError;
use crate::http::{json_response, page, query};
use crate::security::device;

type Answer = std::result::Result<Response, ApiError>;

pub fn routes<A: Adapters>(route: &mut Router) {
    route.get("/history/external", external::<A>);
}

async fn external<A: Adapters>(chats: Inject<Chats<A>>, req: Request) -> Answer {
    if !device(&req)?.terminal {
        return Err(Error::new(Kind::Forbidden, "terminal_forbidden").into());
    }
    let (_, limit, _) = page(&req)?;
    let offset = query(&req, "cursor")
        .map_or(Ok(0), |cursor| cursor.parse::<usize>())
        .map_err(|_| Error::new(Kind::Validation, "Invalid cursor"))?;
    let filter = ExternalFilter {
        space_id: query(&req, "space_id"),
        worktree_id: query(&req, "worktree_id"),
        text: query(&req, "q").unwrap_or_default(),
    };
    let (found, indexing) = chats
        .external_sessions(&filter, offset, limit as usize)
        .await?;
    Ok(json_response(
        StatusCode::OK,
        json!({"items":found.items,"next_cursor":found.next.map(|n| n.to_string()),"indexing":indexing}),
    ))
}
