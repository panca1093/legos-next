//! The routes of agents, spaces, sources, worktrees and terminals.

mod stream;

use application::spaces::agents::{AgentChange, EngineAgent, NewAgent, Shown};
use application::spaces::ports::{Adapters, Kept, Records};
use application::spaces::sources::{Branches, NewSource};
use application::spaces::space::Shown as ShownSpace;
use application::spaces::terminals::{Open, Opened};
use application::spaces::{Snapshot, Spaces};
use axum::http::StatusCode;
use domain::agents::Name;
use domain::ops::parse_level;
use domain::spaces::{Given, dimension};
use domain::{Error, Kind, Result};
use laravel::http::Response;
use laravel::prelude::{Inject, Params, Request, Router};
use serde_json::{Value, json};

use crate::agents::{Refused, precondition};
use crate::error::ApiError;
use crate::http::{body, if_match, json_response, query, required, snapshot};
use crate::security::bearer;

/// Records are answered as they are stored.
pub trait Json: Adapters<Db: application::ports::Database<Tx: Records<Raw = Value>>> {}
impl<A> Json for A where A: Adapters<Db: application::ports::Database<Tx: Records<Raw = Value>>> {}

pub fn public_routes<A: Json>(route: &mut Router) {
    route.get("/terminals/{id}/stream", stream::upgrade::<A>);
}

pub fn routes<A: Json>(route: &mut Router) {
    route.post("/engines/{id}/agent", engine_agent::<A>);
    route.get("/agents", agents::<A>);
    route.post("/agents", create_agent::<A>);
    route.get("/agents/{id}", agent::<A>);
    route.patch("/agents/{id}", update_agent::<A>);
    route.post("/agents/{id}/archive", archive_agent::<A>);
    route.post("/agents/{id}/restore", restore_agent::<A>);
    route.delete("/agents/{id}", delete_agent::<A>);
    route.get("/spaces", spaces::<A>);
    route.post("/spaces", create_space::<A>);
    route.get("/spaces/{id}", space::<A>);
    route.patch("/spaces/{id}", update_space::<A>);
    route.delete("/spaces/{id}", archive_space::<A>);
    route.get("/spaces/{id}/sources", sources::<A>);
    route.post("/spaces/{id}/sources", attach_source::<A>);
    route.delete("/sources/{id}", detach_source::<A>);
    route.get("/fs/dirs", folders::<A>);
    route.get("/sources/{id}/branches", branches::<A>);
    route.delete("/worktrees/{id}", remove_worktree::<A>);
    route.get("/worktrees/{id}/files", files::<A>);
    route.get("/worktrees/{id}/file", file::<A>);
    route.get("/worktrees/{id}/diff", diff::<A>);
    route.get("/terminals", terminals::<A>);
    route.post("/terminals", open_terminal::<A>);
    route.get("/terminals/{id}", terminal::<A>);
    route.patch("/terminals/{id}", rename_terminal::<A>);
    route.delete("/terminals/{id}", close_terminal::<A>);
    route.post("/terminals/{id}/resize", resize_terminal::<A>);
}

type Answer = std::result::Result<Response, ApiError>;

fn empty() -> Response {
    json_response(StatusCode::NO_CONTENT, Value::Null)
}

fn items(items: Vec<Value>) -> Value {
    json!({"items":items,"next_cursor":null})
}

fn given(input: &Value, key: &str) -> Given<String> {
    match input.get(key) {
        None => Given::Absent,
        Some(Value::Null) => Given::Null,
        Some(Value::String(text)) => Given::Is(text.clone()),
        Some(_) => Given::Other,
    }
}

fn level(value: &Value) -> Result<&'static str> {
    Ok(parse_level(value.as_str())?.name())
}

fn agent_view(shown: Shown<Value>) -> Value {
    let mut data = shown.record;
    data["ready"] = json!(shown.ready);
    data["identity_folder"] = json!(shown.identity_folder);
    data["status"] = json!(shown.status);
    data["doing"] = json!(match shown.status {
        "working" => "Responding",
        "waiting" => "Waiting for permission",
        _ => "",
    });
    data["spend"] = json!(shown.spend);
    data
}

fn agent_answer(status: StatusCode, shown: Shown<Value>) -> Response {
    json_response(status, agent_view(shown))
}

async fn agents<A: Json>(spaces: Inject<Spaces<A>>, req: Request) -> Answer {
    let kept = match query(&req, "archived").as_deref() {
        Some("true") => Kept::Archived,
        _ => Kept::Active,
    };
    let Snapshot { data, head } = spaces.agents(kept).await?;
    let data = items(data.into_iter().map(agent_view).collect());
    Ok(snapshot(data, head, None))
}

async fn agent<A: Json>(
    spaces: Inject<Spaces<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    let (Snapshot { data, head }, version) = spaces.agent(&id).await?;
    Ok(snapshot(agent_view(data), head, Some(version)))
}

async fn create_agent<A: Json>(spaces: Inject<Spaces<A>>, req: Request) -> Answer {
    let input = body(&req)?;
    let level = input.get("access_level").map(level).transpose()?;
    let new = NewAgent {
        input: &input,
        soul: given(&input, "soul"),
        engine_id: given(&input, "engine_id"),
        level,
    };
    let shown = spaces.create_agent(new).await?;
    Ok(agent_answer(StatusCode::CREATED, shown))
}

async fn update_agent<A: Json>(
    spaces: Inject<Spaces<A>>,
    Params(id): Params<String>,
    req: Request,
) -> std::result::Result<Response, Refused> {
    let mut input = body(&req)?;
    // The soul is written to its file first, and only then remembered.
    let soul = input.as_object_mut().and_then(|input| input.remove("soul"));
    let soul = soul.as_ref().map(|text| {
        let expected = precondition(req.headers())?;
        Ok((expected, Name::Soul.check(text.as_str())?))
    });
    let change = AgentChange {
        input: &input,
        expected: if_match(&req),
        soul,
        names_manager: input.get("reports_to").is_some(),
    };
    let shown = spaces.update_agent(&id, change).await?;
    Ok(agent_answer(StatusCode::OK, shown))
}

async fn archive_agent<A: Json>(
    spaces: Inject<Spaces<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    let shown = spaces.set_archived(&id, true).await?;
    Ok(agent_answer(StatusCode::OK, shown))
}

async fn restore_agent<A: Json>(
    spaces: Inject<Spaces<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    let shown = spaces.set_archived(&id, false).await?;
    Ok(agent_answer(StatusCode::OK, shown))
}

async fn delete_agent<A: Json>(
    spaces: Inject<Spaces<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let confirmed = query(&req, "confirm").as_deref() == Some("true");
    spaces.delete_agent(&id, confirmed).await?;
    Ok(empty())
}

async fn engine_agent<A: Json>(
    spaces: Inject<Spaces<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    spaces.installed_engine(&id)?;
    let input = match req.header("content-length") {
        None | Some("0") => json!({}),
        _ => body(&req)?,
    };
    let space = match &input["space_id"] {
        Value::Null => None,
        Value::String(space) => Some(space.clone()),
        _ => return Err(Error::new(Kind::Validation, "space_id must be a string").into()),
    };
    let asked = EngineAgent {
        name: given(&input, "name"),
        character: given(&input, "character"),
        space,
        model: input.get("model_id").map(|_| given(&input, "model_id")),
    };
    let shown = spaces.engine_agent(&id, asked).await?;
    Ok(agent_answer(StatusCode::OK, shown))
}

pub(crate) fn space_view(shown: ShownSpace<Value>) -> Value {
    let mut data = shown.record;
    data["spend"] = json!(shown.spend);
    data
}

async fn spaces<A: Json>(spaces: Inject<Spaces<A>>, _req: Request) -> Answer {
    let Snapshot { data, head } = spaces.spaces().await?;
    let data = items(data.into_iter().map(space_view).collect());
    Ok(snapshot(data, head, None))
}

async fn space<A: Json>(
    spaces: Inject<Spaces<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    let (Snapshot { data, head }, version) = spaces.space(&id).await?;
    Ok(snapshot(space_view(data), head, Some(version)))
}

async fn create_space<A: Json>(spaces: Inject<Spaces<A>>, req: Request) -> Answer {
    let input = body(&req)?;
    let space = spaces.create_space(&input).await?;
    Ok(json_response(StatusCode::CREATED, space))
}

async fn update_space<A: Json>(
    spaces: Inject<Spaces<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let input = body(&req)?;
    let lead = input["lead_agent_id"].as_str();
    let space = spaces
        .update_space(&id, if_match(&req), &input, lead)
        .await?;
    Ok(json_response(StatusCode::OK, space))
}

async fn archive_space<A: Json>(
    spaces: Inject<Spaces<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    spaces.archive_space(&id).await?;
    Ok(empty())
}

async fn sources<A: Json>(
    spaces: Inject<Spaces<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    let Snapshot { data, head } = spaces.sources(&id).await?;
    Ok(snapshot(items(data), head, None))
}

async fn attach_source<A: Json>(
    spaces: Inject<Spaces<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let input = body(&req)?;
    let new = NewSource {
        kind: required(&input, "kind", 16)?.to_owned(),
        name: required(&input, "name", 128)?.to_owned(),
        mode: input["mode"].as_str().unwrap_or("local").to_owned(),
        url: given(&input, "url"),
        path: given(&input, "path"),
        base_branch: input["base_branch"].as_str().map(str::to_owned),
    };
    let source = spaces.attach(&id, new).await?;
    Ok(json_response(StatusCode::CREATED, source))
}

async fn detach_source<A: Json>(
    spaces: Inject<Spaces<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    spaces.detach(&id).await?;
    Ok(empty())
}

async fn folders<A: Json>(spaces: Inject<Spaces<A>>, req: Request) -> Answer {
    let listing = spaces.folders(query(&req, "path")).await?;
    Ok(json_response(StatusCode::OK, json!(listing)))
}

async fn branches<A: Json>(
    spaces: Inject<Spaces<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    let Snapshot { data, head } = spaces.branches(&id).await?;
    let Branches { current, items } = data;
    let items: Vec<Value> = items
        .into_iter()
        .map(|branch| {
            json!({"name":branch.name,"current":branch.current,"branch":branch.name,
                "worktree_id":branch.worktree_id,"checked_out_elsewhere":branch.checked_out_elsewhere})
        })
        .collect();
    let data = json!({"items":items,"current_branch":current,"current":current,"checked_out_branch":current});
    Ok(snapshot(data, head, None))
}

async fn remove_worktree<A: Json>(
    spaces: Inject<Spaces<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    spaces.remove_worktree(&id).await?;
    Ok(empty())
}

async fn files<A: Json>(
    spaces: Inject<Spaces<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let path = query(&req, "path").unwrap_or_default();
    let filter = query(&req, "filter").unwrap_or_default();
    let Snapshot { data, head } = spaces.files(&id, &path, &filter).await?;
    Ok(snapshot(json!({"path":path,"entries":data}), head, None))
}

async fn file<A: Json>(
    spaces: Inject<Spaces<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let path = query(&req, "path").unwrap_or_default();
    let Snapshot { data, head } = spaces.file(&id, &path).await?;
    let (content, language) = data;
    let data = json!({"path":path,"language":language,"content":content});
    Ok(snapshot(data, head, None))
}

async fn diff<A: Json>(
    spaces: Inject<Spaces<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let candidate = query(&req, "candidate");
    let session = query(&req, "session_id");
    let found = spaces.diff(&id, candidate.as_deref(), session.as_deref());
    let Snapshot { data, head } = found.await?;
    Ok(snapshot(json!(data), head, None))
}

fn size(data: &Value) -> Result<(u16, u16)> {
    Ok((
        dimension(data["cols"].as_u64(), "cols")?,
        dimension(data["rows"].as_u64(), "rows")?,
    ))
}

async fn terminals<A: Json>(spaces: Inject<Spaces<A>>, req: Request) -> Answer {
    let space = query(&req, "space_id");
    let worktree = query(&req, "worktree_id");
    let found = spaces
        .terminals(bearer(req.headers()), space.as_deref(), worktree.as_deref())
        .await?;
    Ok(json_response(StatusCode::OK, json!({"items":found})))
}

async fn open_terminal<A: Json>(spaces: Inject<Spaces<A>>, req: Request) -> Answer {
    let asked = body(&req).map(|data| Open {
        cols: data["cols"].as_u64(),
        rows: data["rows"].as_u64(),
        worktree: given(&data, "worktree_id"),
        source: given(&data, "source_id"),
        title: given(&data, "title"),
    });
    let opened = spaces.open_terminal(bearer(req.headers()), asked).await?;
    let spaces = std::sync::Arc::from(spaces);
    let (answer, shell) = match opened {
        Opened::Ran(terminal, shell) => (
            Ok(json_response(StatusCode::CREATED, json!(terminal))),
            shell,
        ),
        Opened::Failed(error, shell) => (Err(error.into()), shell),
    };
    laravel::task::spawn(follow(spaces, shell));
    answer
}

/// Goes on with the terminals that outlived the server before this one.
pub async fn resume<A: Json>(spaces: std::sync::Arc<Spaces<A>>) {
    for shell in spaces.resume_terminals().await {
        laravel::task::spawn(follow(spaces.clone(), shell));
    }
}

async fn follow<A: Json>(
    spaces: std::sync::Arc<Spaces<A>>,
    shell: application::spaces::terminals::Shell<A>,
) {
    spaces.follow(shell).await;
}

async fn terminal<A: Json>(
    spaces: Inject<Spaces<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let found = spaces.terminal(bearer(req.headers()), &id).await?;
    Ok(json_response(StatusCode::OK, json!(found)))
}

async fn rename_terminal<A: Json>(
    spaces: Inject<Spaces<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let title = body(&req).map(|data| given(&data, "title"));
    let found = spaces
        .rename_terminal(bearer(req.headers()), &id, title)
        .await?;
    Ok(json_response(StatusCode::OK, json!(found)))
}

async fn resize_terminal<A: Json>(
    spaces: Inject<Spaces<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let asked = body(&req).map(|data| (data["cols"].as_u64(), data["rows"].as_u64()));
    spaces
        .resize_terminal(bearer(req.headers()), &id, asked)
        .await?;
    Ok(empty())
}

async fn close_terminal<A: Json>(
    spaces: Inject<Spaces<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    spaces
        .close_terminal(
            bearer(req.headers()),
            &id,
            query(&req, "only_idle").as_deref() == Some("true"),
        )
        .await?;
    Ok(empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_names_the_side_that_is_wrong() {
        let wrong = size(&json!({"cols":80,"rows":0})).unwrap_err();
        assert_eq!(wrong.detail, "rows must be between 1 and 1000");
        assert_eq!(size(&json!({"cols":1,"rows":1000})).unwrap(), (1, 1000));
    }
}
