//! Routes of goals, issues, comments, packets and routines.

pub mod tools;

use std::sync::Arc;

use application::chat::send::Refusal;
use application::work::Work;
use application::work::deliver::Once;
use application::work::ports::{Adapters, PacketFilter};
use axum::extract::Path as Params;
use axum::http::StatusCode;
use domain::chat::Attachment;
use domain::work::packet;
use domain::{Error, Kind, Result};
use laravel::http::middleware::LimitBody;
use laravel::http::{IntoResponse, Response};
use laravel::prelude::{Inject, Request, Router};
use serde_json::{Value, json};

use crate::chat::decode_attachments;
use crate::error::{ApiError, problem};
use crate::http::{body, etag, if_match, json_response, put_header, query, required, snapshot};
use crate::security;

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

async fn write_goal<A: Adapters>(work: Inject<Work<A>>, req: Request) -> Answer {
    let plan = body(&req)?;
    let files = decode_attachments(&plan, true)?;
    let goal = work.write(&plan, files).await?;
    Ok(json_response(StatusCode::CREATED, goal))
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

async fn conversation<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    Ok(listed(work.conversation(&id).await?))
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
    let device = security::device(&req)?.id;
    let input = body(&req)?;
    let (words, files) = written(&input, "body")?;
    let key = key(&req);
    let interrupt = input["interrupt"] == true;
    let request = json!([words, input.get("attachments"), interrupt]).to_string();
    let once = key.as_deref().map(|key| {
        let once = Once {
            device: &device,
            key,
        };
        (once, request.as_str())
    });
    let comment = work.comment(&id, words, files, interrupt, once).await?;
    Ok(json_response(StatusCode::CREATED, comment))
}

/// What the user writes to an agent: text, files or both.
fn written<'a>(input: &'a Value, field: &str) -> Result<(&'a str, Vec<Attachment>)> {
    let words = input[field].as_str().unwrap_or_default().trim();
    if words.chars().count() > 20_000 {
        return Err(invalid("The text exceeds 20,000 characters"));
    }
    let files = decode_attachments(input, true)?;
    if words.is_empty() && files.is_empty() {
        return Err(invalid("Text or files are required"));
    }
    Ok((words, files))
}

fn key(req: &Request) -> Option<String> {
    req.headers()
        .get("idempotency-key")
        .and_then(|value| value.to_str().ok())
        .filter(|key| !key.trim().is_empty() && key.len() <= 128)
        .map(str::to_owned)
}

/// A stored file, only ever saved by a browser and never shown in the origin of the app.
fn download((name, data): (String, Vec<u8>)) -> Response {
    let plain: String = name
        .chars()
        .map(|c| match c {
            ' '..='~' if c != '"' && c != '\\' => c,
            _ => '_',
        })
        .collect();
    let exact: String = name
        .bytes()
        .map(|b| match b {
            b'-' | b'.' | b'_' | b'~' => char::from(b).to_string(),
            b if b.is_ascii_alphanumeric() => char::from(b).to_string(),
            b => format!("%{b:02X}"),
        })
        .collect();
    let mut response = data.into_response();
    let disposition = format!("attachment; filename=\"{plain}\"; filename*=UTF-8''{exact}");
    put_header(
        &mut response,
        "content-type",
        "application/octet-stream".into(),
    );
    put_header(&mut response, "content-disposition", disposition);
    put_header(&mut response, "x-content-type-options", "nosniff".into());
    response
}

fn index(index: &str) -> Result<i64> {
    index.parse().map_err(|_| Error::not_found())
}

async fn goal_file<A: Adapters>(
    work: Inject<Work<A>>,
    Params((id, at)): Params<(String, String)>,
    _req: Request,
) -> Answer {
    Ok(download(work.goal_file(&id, index(&at)?).await?))
}

async fn message_file<A: Adapters>(
    work: Inject<Work<A>>,
    Params((id, at)): Params<(String, String)>,
    _req: Request,
) -> Answer {
    Ok(download(work.message_file(&id, index(&at)?).await?))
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

async fn start<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    Ok(json_response(StatusCode::ACCEPTED, work.start(&id).await?))
}

async fn decline<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    Ok(json_response(StatusCode::OK, work.decline(&id).await?))
}

async fn cancel<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    Ok(json_response(StatusCode::ACCEPTED, work.cancel(&id).await?))
}

async fn pause<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    Ok(json_response(StatusCode::OK, work.pause(&id, true).await?))
}

async fn resume<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    Ok(json_response(StatusCode::OK, work.pause(&id, false).await?))
}

async fn unblock<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let input = body(&req)?;
    let answer = Some(input["answer"].as_str().unwrap_or_default().trim())
        .filter(|answer| !answer.is_empty());
    let goal = work
        .unblock(
            &id,
            required(&input, "blocker", 200)?,
            required(&input, "action", 40)?,
            answer,
            decode_attachments(&input, true)?,
        )
        .await?;
    Ok(json_response(StatusCode::OK, goal))
}

async fn approve_repair<A: Adapters>(
    work: Inject<Work<A>>,
    Params((goal, repair)): Params<(String, String)>,
    _req: Request,
) -> Answer {
    Ok(json_response(
        StatusCode::OK,
        work.approve_repair(&goal, &repair).await?,
    ))
}

async fn reopen<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let input = body(&req)?;
    let (follow_up, files) = written(&input, "text")?;
    let goal = work
        .reopen(&id, follow_up, input["agent_id"].as_str(), files)
        .await?;
    Ok(json_response(StatusCode::OK, goal))
}

async fn resolve_note<A: Adapters>(
    work: Inject<Work<A>>,
    Params((id, note)): Params<(String, String)>,
    req: Request,
) -> Answer {
    let input = body(&req)?;
    let action = input["action"].as_str().unwrap_or_default();
    if !matches!(action, "fix" | "accept") {
        return Err(invalid("action must be fix or accept").into());
    }
    let issue = work
        .resolve_note(&id, &note, action == "fix", input["agent_id"].as_str())
        .await?;
    Ok(json_response(StatusCode::OK, json!({"issue":issue})))
}

async fn rerun<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    work.rerun(&id).await?;
    Ok(StatusCode::ACCEPTED.into_response())
}

async fn cancel_issue<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    Ok(json_response(
        StatusCode::ACCEPTED,
        work.cancel_issue(&id).await?,
    ))
}

/// Accepts or publishes a goal. A request with the key of an earlier one gets its answer.
async fn finish<A: Adapters>(
    work: Inject<Work<A>>,
    id: String,
    publishing: bool,
    req: Request,
) -> Answer {
    let device = security::device(&req)?.id;
    let key = key(&req);
    let action = if publishing { "publish" } else { "accept" };
    let path = format!("goal-{action}:{id}");
    let once = key.as_deref().map(|key| Once {
        device: &device,
        key,
    });
    if let Some(once) = &once
        && let Some(answer) = work.replay(once, &path).await?
    {
        let answer = serde_json::from_str(&answer).map_err(|_| Error::internal())?;
        return Ok(json_response(StatusCode::OK, answer));
    }
    if let Some(goal) = work.claim(&id, publishing).await? {
        let (done, finished) = tokio::sync::oneshot::channel();
        let worker = Arc::from(work.clone());
        // Runs detached so a client that hangs up cannot leave the goal pending.
        laravel::task::spawn(async move {
            Work::deliver(&worker, &goal).await;
            let _ = done.send(());
        });
        let _ = finished.await;
    }
    let (goal, _, _) = work.goal(&id).await?;
    if let Some(once) = &once {
        work.remember(once, &path, &goal).await?;
    }
    Ok(json_response(StatusCode::OK, goal))
}

async fn accept<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    finish(work, id, false, req).await
}

async fn publish<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    finish(work, id, true, req).await
}

async fn edit_goal<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let input = body(&req)?;
    let (goal, head, version) = work
        .edit(
            &id,
            &input,
            decode_attachments(&input, true)?,
            if_match(&req),
        )
        .await?;
    Ok(snapshot(goal, head, Some(version)))
}

async fn dispatch_packet<A: Adapters>(work: Inject<Work<A>>, req: Request) -> Answer {
    let packet = work.dispatch(&body(&req)?).await?;
    Ok(json_response(StatusCode::CREATED, packet))
}

async fn complete_packet<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let input = match req.json::<Value>() {
        Ok(Value::Object(map)) => Value::Object(map),
        Ok(_) => return Err(invalid("Expected a JSON object").into()),
        Err(_) => json!({}),
    };
    let answer = match input.get("answer") {
        None | Some(Value::Null) => None,
        Some(Value::String(answer)) => match answer.trim() {
            "" => return Err(invalid("answer must not be empty").into()),
            answer => Some(answer),
        },
        Some(_) => return Err(invalid("answer must be a string").into()),
    };
    Ok(json_response(
        StatusCode::OK,
        work.complete_packet(&id, answer, vec![]).await?,
    ))
}

async fn issue_runs<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    Ok(listed(work.runs_of_issue(&id).await?))
}

/// A turn that may not start is answered with its budget card.
fn refused(refusal: Refusal<Error>) -> Response {
    match refusal {
        Refusal::Budget(card) => {
            let (detail, extra) = crate::ops::exhausted(&card);
            problem(
                StatusCode::PAYMENT_REQUIRED,
                "budget_exhausted",
                &detail,
                Some(extra),
            )
        }
        Refusal::Busy(error) | Refusal::Other(error) => ApiError(error).into_response(),
    }
}

async fn revise_draft<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Response {
    let asked = || -> Result<(String, String)> {
        let device = security::device(&req)?.id;
        let input = body(&req)?;
        Ok((device, required(&input, "reason", 2000)?.to_owned()))
    };
    let (device, reason) = match asked() {
        Ok(asked) => asked,
        Err(error) => return ApiError(error).into_response(),
    };
    match work.revise_draft(&id, &device, &reason).await {
        Ok(draft) => json_response(StatusCode::ACCEPTED, draft),
        Err(refusal) => refused(refusal),
    }
}

async fn accept_handoff<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Response {
    // Spawned so a dropped client connection cannot leave a worktree behind.
    let accepted = laravel::task::spawn(async move { work.accept_handoff(&id).await }).await;
    match accepted {
        Ok(Ok(handoff)) => json_response(StatusCode::ACCEPTED, handoff),
        Ok(Err(refusal)) => refused(refusal),
        Err(_) => ApiError(Error::internal()).into_response(),
    }
}

async fn questions<A: Adapters>(work: Inject<Work<A>>, req: Request) -> Answer {
    let session = query(&req, "session_id");
    Ok(listed(work.questions(session.as_deref()).await?))
}

async fn home<A: Adapters>(work: Inject<Work<A>>, _req: Request) -> Answer {
    Ok(json_response(StatusCode::OK, work.home().await?))
}

async fn set_name<A: Adapters>(work: Inject<Work<A>>, req: Request) -> Answer {
    let input = body(&req)?;
    let name = required(&input, "name", 40)?;
    Ok(json_response(StatusCode::OK, work.set_name(name).await?))
}

async fn entry<A: Adapters>(work: Inject<Work<A>>, req: Request) -> Answer {
    let device = security::device(&req)?.id;
    let input = body(&req)?;
    let entry = input["entry"].as_str().unwrap_or_default();
    Ok(json_response(
        StatusCode::OK,
        work.entry(&device, entry).await?,
    ))
}

async fn drafts<A: Adapters>(work: Inject<Work<A>>, req: Request) -> Answer {
    let (chat, state) = (query(&req, "chat_id"), query(&req, "state"));
    Ok(listed(
        work.drafts(chat.as_deref(), state.as_deref()).await?,
    ))
}

async fn draft<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    let (draft, head) = work.draft(&id).await?;
    Ok(snapshot(draft, head, None))
}

async fn accept_draft<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let input = body(&req)?;
    let revision = input["revision"]
        .as_i64()
        .filter(|revision| *revision >= 1)
        .ok_or_else(|| invalid("revision must be a positive integer"))?;
    let draft = work
        .accept_draft(&id, revision, input["repo_path"].as_str())
        .await?;
    Ok(json_response(StatusCode::OK, draft))
}

async fn decline_draft<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    Ok(json_response(
        StatusCode::OK,
        work.decline_draft(&id).await?,
    ))
}

async fn continue_plan<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    Ok(json_response(
        StatusCode::OK,
        work.continue_plan(&id).await?,
    ))
}

async fn handoffs<A: Adapters>(work: Inject<Work<A>>, req: Request) -> Answer {
    let (chat, space) = (query(&req, "chat_id"), query(&req, "space_id"));
    let state = query(&req, "state");
    Ok(listed(
        work.handoffs(chat.as_deref(), space.as_deref(), state.as_deref())
            .await?,
    ))
}

async fn handoff<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    let (handoff, head, version) = work.handoff(&id).await?;
    Ok(snapshot(handoff, head, Some(version)))
}

async fn create_handoff<A: Adapters>(work: Inject<Work<A>>, req: Request) -> Answer {
    let handoff = work.create_handoff(&body(&req)?).await?;
    Ok(json_response(StatusCode::CREATED, handoff))
}

async fn change_handoff<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let handoff = work.change_handoff(&id, &body(&req)?).await?;
    Ok(json_response(StatusCode::OK, handoff))
}

async fn decline_handoff<A: Adapters>(
    work: Inject<Work<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    let handoff = work.decline_handoff(&id).await?;
    Ok(json_response(StatusCode::OK, handoff))
}

pub fn routes<A: Adapters>(route: &mut Router) {
    route.get("/handoffs", handoffs::<A>);
    route.post("/handoffs", create_handoff::<A>);
    route.get("/handoffs/{id}", handoff::<A>);
    route.patch("/handoffs/{id}", change_handoff::<A>);
    route.post("/handoffs/{id}/decline", decline_handoff::<A>);
    route.get("/drafts", drafts::<A>);
    route.get("/drafts/{id}", draft::<A>);
    route.post("/drafts/{id}/accept", accept_draft::<A>);
    route.post("/drafts/{id}/decline", decline_draft::<A>);
    route.post("/drafts/{id}/continue", continue_plan::<A>);
    route.get("/home", home::<A>);
    route.put("/home/name", set_name::<A>);
    route.post("/home/entry", entry::<A>);
    route.get("/questions", questions::<A>);
    route.post("/drafts/{id}/revise", revise_draft::<A>);
    route.post("/handoffs/{id}/accept", accept_handoff::<A>);
    route.get("/issues/{id}/runs", issue_runs::<A>);
    route.post("/packets", dispatch_packet::<A>);
    route.post("/packets/{id}/complete", complete_packet::<A>);
    route
        .patch("/goals/{id}", edit_goal::<A>)
        .middleware(LimitBody::megabytes(12));
    route.post("/goals/{id}/accept", accept::<A>);
    route.post("/goals/{id}/publish", publish::<A>);
    route.post("/goals/{id}/start", start::<A>);
    route.post("/goals/{id}/decline", decline::<A>);
    route.post("/goals/{id}/cancel", cancel::<A>);
    route.post("/goals/{id}/pause", pause::<A>);
    route.post("/goals/{id}/resume", resume::<A>);
    route.post("/goals/{id}/repairs/{repair}", approve_repair::<A>);
    route
        .post("/goals/{id}/unblock", unblock::<A>)
        .middleware(LimitBody::megabytes(12));
    route
        .post("/goals/{id}/reopen", reopen::<A>)
        .middleware(LimitBody::megabytes(12));
    route.get("/goals/{id}/files/{index}", goal_file::<A>);
    route.get("/messages/{id}/files/{index}", message_file::<A>);
    route.post("/goals/{id}/review-notes/{note}/resolve", resolve_note::<A>);
    route.post("/checks/{id}/rerun", rerun::<A>);
    route.post("/issues/{id}/cancel", cancel_issue::<A>);
    route.get("/goals", goals::<A>);
    route
        .post("/goals", write_goal::<A>)
        .middleware(LimitBody::megabytes(12));
    route.get("/spaces/{id}/goals", space_goals::<A>);
    route.get("/goals/{id}", goal::<A>);
    route.get("/spaces/{id}/issues", space_issues::<A>);
    route.get("/issues/{id}", issue::<A>);
    route.get("/issues/{id}/messages", conversation::<A>);
    route.get("/issues/{id}/comments", comments::<A>);
    route
        .post("/issues/{id}/comments", comment::<A>)
        .middleware(LimitBody::megabytes(12));
    route.get("/packets", packets::<A>);
    route.get("/packets/{id}", one_packet::<A>);
    route.get("/spaces/{id}/routines", routines::<A>);
    route.post("/spaces/{id}/routines", create_routine::<A>);
    route.get("/routines/{id}", routine::<A>);
    route.patch("/routines/{id}", change_routine::<A>);
    route.delete("/routines/{id}", delete_routine::<A>);
}
