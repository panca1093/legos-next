//! Routes of goals, issues, comments, packets and routines.

use application::work::Work;
use application::work::ports::{Adapters, PacketFilter};
use axum::extract::Path as Params;
use axum::http::StatusCode;
use domain::work::packet;
use domain::{Error, Kind, Result};
use laravel::http::{IntoResponse, Response};
use laravel::prelude::{Inject, Request, Router};
use serde_json::{Value, json};

use crate::error::ApiError;
use crate::http::{body, etag, if_match, json_response, put_header, query, required, snapshot};

type Answer = std::result::Result<Response, ApiError>;

fn invalid(detail: &str) -> Error {
    Error::new(Kind::Validation, detail)
}

fn listed((items, head): (Vec<Value>, i64)) -> Response {
    snapshot(json!({"items":items,"next_cursor":null}), head, None)
}

async fn list<A: Adapters>(work: &Work<A>, req: &Request, space: Option<&str>) -> Answer {
    let (status, kind) = (query(req, "status"), query(req, "type"));
    Ok(listed(
        work.goals(space, status.as_deref(), kind.as_deref())
            .await?,
    ))
}

async fn goals<A: Adapters>(work: Inject<Work<A>>, req: Request) -> Answer {
    let space = query(&req, "space_id");
    list(&*work, &req, space.as_deref()).await
}

async fn space_goals<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    list(&*work, &req, Some(&id)).await
}

async fn goal<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    let (goal, head, version) = work.goal(&id).await?;
    Ok(snapshot(goal, head, Some(version)))
}

async fn space_issues<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    Ok(listed(work.issues(&id).await?))
}

async fn issue<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    let (issue, head) = work.issue(&id).await?;
    Ok(snapshot(issue, head, None))
}

async fn comments<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    Ok(listed(work.comments(&id).await?))
}

async fn comment<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let body = body(&req)?;
    let comment = work.comment(&id, required(&body, "body", 20_000)?).await?;
    Ok(json_response(StatusCode::CREATED, comment))
}

fn filter(req: &Request) -> Result<PacketFilter> {
    let number = |key, detail| {
        query(req, key)
            .map(|value| value.parse::<i64>().map_err(|_| invalid(detail)))
            .transpose()
    };
    let limit = number("limit", "Invalid limit")?.unwrap_or(50);
    if !(1..=200).contains(&limit) {
        return Err(invalid("limit must be between 1 and 200"));
    }
    let cursor = number("cursor", "Invalid cursor")?;
    let kind = query(req, "type");
    if let Some(kind) = &kind {
        packet::known(kind)?;
    }
    let status = query(req, "status");
    if status
        .as_deref()
        .is_some_and(|status| !matches!(status, "delivered" | "awaiting" | "completed"))
    {
        return Err(invalid("Unknown packet status"));
    }
    Ok(PacketFilter {
        space_id: query(req, "space_id"),
        goal_id: query(req, "goal_id"),
        agent_id: query(req, "agent_id"),
        kind,
        status,
        cursor,
        limit,
    })
}

async fn packets<A: Adapters>(work: Inject<Work<A>>, req: Request) -> Answer {
    let (page, head) = work.packets(&filter(&req)?).await?;
    let data = json!({"items":page.items,"next_cursor":page.next_cursor});
    Ok(snapshot(data, head, None))
}

async fn one_packet<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    let (packet, head) = work.packet(&id).await?;
    Ok(snapshot(packet, head, None))
}

async fn routines<A: Adapters>(
    work: Inject<Work<A>>,
    Params(space): Params<String>,
    _req: Request,
) -> Answer {
    Ok(listed(work.routines(&space).await?))
}

async fn create_routine<A: Adapters>(
    work: Inject<Work<A>>,
    Params(space): Params<String>,
    req: Request,
) -> Answer {
    let routine = work.create_routine(&space, &body(&req)?).await?;
    let mut response = json_response(StatusCode::CREATED, routine);
    put_header(&mut response, "etag", etag(1));
    Ok(response)
}

async fn routine<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    let (routine, head, version) = work.routine(&id).await?;
    Ok(snapshot(routine, head, Some(version)))
}

async fn change_routine<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let input = body(&req)?;
    let (routine, head, version) = work.change_routine(&id, if_match(&req), &input).await?;
    Ok(snapshot(routine, head, Some(version)))
}

async fn delete_routine<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    work.delete_routine(&id).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

pub fn routes<A: Adapters>(route: &mut Router) {
    route.get("/goals", goals::<A>);
    route.get("/spaces/{id}/goals", space_goals::<A>);
    route.get("/goals/{id}", goal::<A>);
    route.get("/spaces/{id}/issues", space_issues::<A>);
    route.get("/issues/{id}", issue::<A>);
    route.get("/issues/{id}/comments", comments::<A>);
    route.post("/issues/{id}/comments", comment::<A>);
    route.get("/packets", packets::<A>);
    route.get("/packets/{id}", one_packet::<A>);
    route.get("/spaces/{id}/routines", routines::<A>);
    route.post("/spaces/{id}/routines", create_routine::<A>);
    route.get("/routines/{id}", routine::<A>);
    route.patch("/routines/{id}", change_routine::<A>);
    route.delete("/routines/{id}", delete_routine::<A>);
}
