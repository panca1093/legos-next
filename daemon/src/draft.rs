use std::sync::Arc;

use axum::http::StatusCode;
use laravel::db::sqlx::{Connection, SqliteConnection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::{
    Daemon,
    chat::{self, Kind},
    goal, home,
    http::{self, Error, Result, device::auth, json_response, workspace},
    hub, mcp,
    store::{self, field},
    turn,
};

pub fn routes(route: &mut Router) {
    route.get("/drafts", list);
    route.get("/drafts/{id}", get);
    route.post("/drafts/{id}/accept", accept);
    route.post("/drafts/{id}/decline", decline);
    route.post("/drafts/{id}/revise", revise);
    route.post("/drafts/{id}/continue", continue_plan);
}

pub fn tools() -> Vec<Value> {
    let goal = json!({"type":"object","properties":{"title":{"type":"string"},"outcome":{"type":"string"},"scope":{"type":"string"},
        "done_criteria":{"type":"array","items":{"type":"string"}},"type":{"enum":["code","doc","research","decision","ops","data"]},
        "space_id":{"type":"string","description":"Existing space; omit it and accepting creates one (a code goal then gets its repo folder from the user in the card)"}}});
    vec![json!({"name":"draft_propose",
        "description":"Propose a goal, a plan of 2-4 ordered goals, or a specialist agent as a card. Nothing is created or started until the user accepts. Pass draft_id to supersede an earlier draft with a revision.",
        "inputSchema":{"type":"object","required":["kind","title","payload"],"properties":{
            "kind":{"enum":["goal","plan","agent"]},"title":{"type":"string"},"draft_id":{"type":"string"},
            "payload":{"type":"object","description":"goal: {title,outcome,scope,done_criteria[],type?,space_id?}; plan: {title,goals:[same as goal],space_id?}; agent: {name,purpose,why,engine_id}","properties":{"goals":{"type":"array","items":goal}}}}}})]
}

fn error(status: StatusCode, code: &'static str, detail: impl Into<String>) -> Error {
    Error::new(status, code, detail)
}

fn invalid(detail: impl Into<String>) -> Error {
    error(StatusCode::UNPROCESSABLE_ENTITY, "draft_invalid", detail)
}

fn text(value: &Value, key: &str, max: usize) -> Result<String> {
    value[key]
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty() && text.chars().count() <= max)
        .map(str::to_owned)
        .ok_or_else(|| invalid(format!("{key} must contain 1-{max} characters")))
}

fn goal_spec(value: &Value) -> Result<Value> {
    let criteria: Vec<String> = value["done_criteria"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item.as_str().map(str::trim))
        .filter(|item| !item.is_empty() && item.chars().count() <= 500)
        .map(str::to_owned)
        .collect();
    if criteria.is_empty() || criteria.len() > 12 {
        return Err(invalid("done_criteria needs 1-12 items"));
    }
    let mut spec = json!({"title":text(value, "title", 200)?,"outcome":text(value, "outcome", 2000)?,
        "scope":text(value, "scope", 2000)?,"done_criteria":criteria});
    if let Some(kind) = value["type"].as_str() {
        if !matches!(
            kind,
            "code" | "doc" | "research" | "decision" | "ops" | "data"
        ) {
            return Err(invalid("type is not a goal type"));
        }
        spec["type"] = json!(kind);
    }
    Ok(spec)
}

fn with_space(value: &Value, mut spec: Value) -> Result<Value> {
    if !value["space_id"].is_null() {
        spec["space_id"] = json!(text(value, "space_id", 128)?);
    }
    Ok(spec)
}

fn payload(kind: &str, value: &Value) -> Result<Value> {
    match kind {
        "goal" => with_space(value, goal_spec(value)?),
        "plan" => {
            let goals = value["goals"].as_array().map_or(&[][..], Vec::as_slice);
            if !(2..=4).contains(&goals.len()) {
                return Err(invalid("a plan needs 2-4 goals"));
            }
            let goals = goals.iter().map(goal_spec).collect::<Result<Vec<_>>>()?;
            with_space(
                value,
                json!({"title":text(value, "title", 200)?,"goals":goals}),
            )
        }
        "agent" => Ok(
            json!({"name":text(value, "name", 40)?,"purpose":text(value, "purpose", 80)?,
                "why":text(value, "why", 2000)?,"engine_id":text(value, "engine_id", 60)?}),
        ),
        _ => Err(invalid("kind must be goal, plan or agent")),
    }
}

fn blank_result() -> Value {
    json!({"space_id":null,"repo_path":null,"goal_ids":[],"started_goal_ids":[],"session_id":null,"agent_id":null})
}

pub async fn propose(daemon: &Daemon, scope: &mcp::Scope, args: &Value) -> Result<Value> {
    let kind = field(args, "kind");
    let spec = payload(kind, &args["payload"])?;
    let title = text(args, "title", 200)?;
    let chat = &scope.chat;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let mut revision = 1;
    let mut supersedes = Value::Null;
    if let Some(old_id) = args["draft_id"].as_str() {
        let (mut old, _) = store::get(&mut tx, "draft", old_id).await?;
        let drafts = store::list(&mut tx, "draft", Some(chat.id())).await?;
        if field(&old, "chat_id") != chat.id()
            || !matches!(field(&old, "state"), "proposed" | "superseded")
            || drafts.iter().any(|d| field(d, "supersedes_id") == old_id)
        {
            return Err(Error::conflict("That draft can no longer be revised"));
        }
        revision = old["revision"].as_i64().unwrap_or(1) + 1;
        supersedes = json!(old_id);
        if old["state"] == "proposed" {
            old["state"] = json!("superseded");
            old["resolved_at"] = json!(store::now());
            store::save(&mut tx, &old).await?;
            hub::emit(&mut tx, &chat.topic(), "draft.updated", &old).await?;
        }
    }
    let draft = json!({"id":store::id("drf"),"chat_id":chat.id(),"kind":kind,"revision":revision,"state":"proposed",
        "title":title,"payload":spec,"supersedes_id":supersedes,"revise_reason":null,"result":blank_result(),
        "created_at":store::now(),"resolved_at":null});
    store::add(&mut tx, "draft", chat.id(), &draft).await?;
    chat::write_message(
        &mut tx,
        chat,
        json!({"kind":"system"}),
        json!([{"type":"card","card":"draft","ref":draft["id"]}]),
        "completed",
    )
    .await?;
    let shown = view(&mut tx, draft.clone()).await?;
    hub::emit(&mut tx, &chat.topic(), "draft.created", &shown).await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(json!({"draft_id":draft["id"],"revision":revision,"state":"proposed"}))
}

/// `needs_repo` is read-time state: a repo attached or detached after the proposal changes it.
async fn view(tx: &mut SqliteConnection, mut draft: Value) -> Result<Value> {
    let needs = draft["state"] == "proposed" && needs_repo(tx, &draft["payload"]).await?;
    draft["needs_repo"] = json!(needs);
    Ok(draft)
}

async fn has_repo(tx: &mut SqliteConnection, space: &str) -> Result<bool> {
    Ok(store::list(tx, "source", Some(space))
        .await?
        .iter()
        .any(|source| source["kind"] == "repo"))
}

/// A code goal whose space has no repo yet: the card asks for the folder.
async fn needs_repo(tx: &mut SqliteConnection, spec: &Value) -> Result<bool> {
    let code = spec["goals"]
        .as_array()
        .unwrap_or(&vec![spec.clone()])
        .iter()
        .any(|goal| goal["type"] == "code");
    Ok(code
        && match spec["space_id"].as_str() {
            Some(space) => !has_repo(tx, space).await?,
            None => true,
        })
}

async fn list(req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let (chat_id, state) = (http::query(&req, "chat_id"), http::query(&req, "state"));
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let mut items = store::list(&mut tx, "draft", chat_id.as_deref()).await?;
    items.retain(|draft| {
        state
            .as_deref()
            .is_none_or(|state| field(draft, "state") == state)
    });
    items.sort_by(|a, b| field(a, "created_at").cmp(field(b, "created_at")));
    let mut shown = Vec::with_capacity(items.len());
    for item in items {
        shown.push(view(&mut tx, item).await?);
    }
    Ok(http::snapshot(store::items(shown), seq, None))
}

async fn get(Params(id): Params<String>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let (draft, _) = store::get(&mut db, "draft", &id).await?;
    let seq = store::head(&mut db).await?;
    let draft = view(&mut db, draft).await?;
    Ok(http::snapshot(draft, seq, None))
}

async fn changed(tx: &mut SqliteConnection, draft: &Value) -> Result<()> {
    store::save(tx, draft).await?;
    let home = home::load(tx).await?.ok_or_else(Error::not_found)?;
    let topic = Kind::Agent.topic(&json!({"agent_id":home["agent_id"]}));
    let shown = view(tx, draft.clone()).await?;
    hub::emit(tx, &topic, "draft.updated", &shown).await?;
    Ok(())
}

fn space_error(code: &'static str, detail: impl Into<String>) -> Error {
    error(StatusCode::UNPROCESSABLE_ENTITY, code, detail)
}

async fn target_space(
    tx: &mut SqliteConnection,
    spec: &Value,
    name: &str,
    agent: &Value,
) -> Result<String> {
    let id = if let Some(id) = spec["space_id"].as_str() {
        workspace::get_space(tx, id)
            .await
            .map_err(|_| space_error("invalid_space", format!("space {id} does not exist")))?;
        id.to_owned()
    } else {
        let input =
            json!({"name":name.chars().take(64).collect::<String>(),"agent_ids":[agent["id"]]});
        field(&workspace::create_space_in(tx, &input).await?, "id").to_owned()
    };
    let (space, _) = store::get(tx, "space", &id).await?;
    if !space["agent_ids"]
        .as_array()
        .is_some_and(|ids| ids.contains(&agent["id"]))
    {
        let mut linked = agent.clone();
        linked["space_ids"]
            .as_array_mut()
            .ok_or_else(Error::internal)?
            .push(json!(id));
        workspace::link_agent(tx, &linked, Some(agent)).await?;
        store::save(tx, &linked).await?;
    }
    Ok(id)
}

async fn make_goal(
    tx: &mut SqliteConnection,
    draft: &Value,
    spec: &Value,
    space: &str,
    agent: &str,
    step: usize,
    repo_before: bool,
) -> Result<Value> {
    let has_repo = has_repo(tx, space).await?;
    let kind = match spec["type"].as_str() {
        Some(kind) => kind,
        None if repo_before => "code",
        None => "research",
    };
    if kind == "code" && !has_repo {
        return Err(space_error(
            "repo_required",
            "Code work needs a space with a repo; attach one first",
        ));
    }
    let criteria = spec["done_criteria"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|item| format!("- {item}\n"))
        .collect::<String>();
    let brief = format!(
        "Outcome: {}\nScope: {}\nDone when:\n{criteria}",
        field(spec, "outcome"),
        field(spec, "scope")
    );
    let plan = goal::normalize(
        tx,
        space,
        &json!({"title":spec["title"],"type":kind,"issues":[{"key":"main","agent":agent,
            "kind":if kind == "code" {"edit"} else {"read"},"title":spec["title"],"brief":brief}]}),
    )
    .await?;
    let origin = json!({"home_chat_id":draft["chat_id"],"draft_id":draft["id"],"step":step,
        "outcome":spec["outcome"],"scope":spec["scope"],"done_criteria":spec["done_criteria"]});
    goal::create_goal(tx, space, None, agent, origin, &plan).await
}

pub(crate) async fn make_agent(
    tx: &mut SqliteConnection,
    daemon: &Daemon,
    spec: &Value,
) -> Result<Value> {
    let engine = daemon
        .engine(field(spec, "engine_id"))
        .map_err(|_| space_error("invalid_engine", "engine does not exist"))?;
    if !workspace::engine_installed(engine) {
        return Err(space_error("invalid_engine", "engine is not installed"));
    }
    let soul = format!("{}\n\n{}", field(spec, "purpose"), field(spec, "why"));
    let input = json!({"name":spec["name"],"role":"Specialist","title":spec["purpose"],
        "engine_id":engine.id(),"soul":soul});
    workspace::create_agent_in(tx, daemon, &input).await
}

async fn announce(tx: &mut SqliteConnection, draft: &Value, text: String) -> Result<()> {
    let (chat, _) = store::get(tx, "agent_chat", field(draft, "chat_id")).await?;
    let chat = chat::Chat {
        kind: Kind::Agent,
        data: chat,
    };
    chat::write_message(
        tx,
        &chat,
        json!({"kind":"system"}),
        goal::words(&text),
        "completed",
    )
    .await?;
    Ok(())
}

/// Replays of an accepted draft return it; anything else that is not current is refused.
fn gate(draft: &Value, revision: i64) -> Result<Option<Value>> {
    match field(draft, "state") {
        "accepted" => return Ok(Some(draft.clone())),
        "declined" => {
            return Err(error(
                StatusCode::CONFLICT,
                "draft_declined",
                "The draft was declined",
            ));
        }
        "superseded" => return Err(stale()),
        _ => {}
    }
    if draft["revision"].as_i64() != Some(revision) {
        return Err(stale());
    }
    Ok(None)
}

async fn repo_at(path: &str) -> Result<Value> {
    let invalid_repo = || {
        space_error(
            "invalid_repo",
            "repo_path must be an existing folder inside a git repository",
        )
    };
    if path.chars().count() > 4096 {
        return Err(invalid_repo());
    }
    let mut found = workspace::local_repo(path)
        .await
        .map_err(|_| invalid_repo())?;
    let name = std::path::Path::new(field(&found, "path"))
        .file_name()
        .map_or_else(
            || "repo".to_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
    found["name"] = json!(name);
    Ok(found)
}

async fn accept(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let input = http::body(&req)?;
    let revision = input["revision"]
        .as_i64()
        .filter(|revision| *revision >= 1)
        .ok_or_else(|| Error::invalid("revision must be a positive integer"))?;
    let mut db = store::connection().await?;
    let (peek, _) = store::get(&mut db, "draft", &id).await?;
    if let Some(done) = gate(&peek, revision)? {
        return Ok(json_response(StatusCode::OK, done));
    }
    let repo = match input["repo_path"].as_str().map(str::trim) {
        Some(path) if !path.is_empty() && peek["kind"] != "agent" => Some(repo_at(path).await?),
        _ => None,
    };
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut draft, _) = store::get(&mut tx, "draft", &id).await?;
    if let Some(done) = gate(&draft, revision)? {
        return Ok(json_response(StatusCode::OK, done));
    }
    let home = home::load(&mut tx).await?.ok_or_else(Error::not_found)?;
    let (agent, _) = store::get(&mut tx, "agent", field(&home, "agent_id")).await?;
    let spec = draft["payload"].clone();
    let mut result = blank_result();
    let summary = if draft["kind"] == "agent" {
        let created = make_agent(&mut tx, &daemon, &spec).await?;
        result["agent_id"] = created["id"].clone();
        format!("Added {} to your team.", field(&created, "name"))
    } else {
        let specs = match draft["kind"].as_str() {
            Some("plan") => spec["goals"].as_array().cloned().unwrap_or_default(),
            _ => vec![spec.clone()],
        };
        let space = target_space(&mut tx, &spec, field(&draft, "title"), &agent).await?;
        result["space_id"] = json!(space);
        let repo_before = has_repo(&mut tx, &space).await?;
        if let Some(mut source) = repo {
            let existing = store::list(&mut tx, "source", Some(&space))
                .await?
                .into_iter()
                .find(|item| item["kind"] == "repo");
            match existing {
                Some(current) if current["path"] != source["path"] => {
                    return Err(error(
                        StatusCode::CONFLICT,
                        "repo_conflict",
                        "The space already has a different repo",
                    ));
                }
                Some(_) => {}
                None => {
                    source["id"] = json!(store::id("src"));
                    source["kind"] = json!("repo");
                    source["space_id"] = json!(space);
                    workspace::save_source(&mut tx, &space, &source).await?;
                }
            }
            result["repo_path"] = source["path"].clone();
        }
        let mut ids = vec![];
        for (step, item) in specs.iter().enumerate() {
            let mut made = make_goal(
                &mut tx,
                &draft,
                item,
                &space,
                field(&agent, "id"),
                step,
                repo_before,
            )
            .await?;
            if step == 0 {
                made = goal::begin_step(&mut tx, made).await?;
                result["started_goal_ids"] = json!([made["id"]]);
                result["session_id"] = made["session_id"].clone();
            }
            ids.push(made["id"].clone());
        }
        result["goal_ids"] = json!(ids);
        if specs.len() > 1 {
            format!(
                "Accepted the plan: {} goals created, the first one started.",
                specs.len()
            )
        } else {
            "Accepted. The goal is started.".to_owned()
        }
    };
    draft["state"] = json!("accepted");
    draft["resolved_at"] = json!(store::now());
    draft["result"] = result.clone();
    changed(&mut tx, &draft).await?;
    announce(&mut tx, &draft, summary).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    if let Some(first) = result["started_goal_ids"][0].as_str() {
        goal::spawn(Arc::from(daemon.clone()), first.to_owned());
    }
    Ok(json_response(StatusCode::OK, draft))
}

fn stale() -> Error {
    error(
        StatusCode::CONFLICT,
        "stale_draft",
        "The draft was revised; review the latest one",
    )
}

async fn decline(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut draft, _) = store::get(&mut tx, "draft", &id).await?;
    match field(&draft, "state") {
        "declined" => return Ok(json_response(StatusCode::OK, draft)),
        "proposed" => {}
        _ => return Err(Error::conflict("Only a proposed draft can be declined")),
    }
    draft["state"] = json!("declined");
    draft["resolved_at"] = json!(store::now());
    changed(&mut tx, &draft).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(json_response(StatusCode::OK, draft))
}

async fn revise(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    let (device, _) = auth(req.headers()).await?;
    let input = http::body(&req)?;
    let reason = http::required(&input, "reason", 2000)?.to_owned();
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut draft, _) = store::get(&mut tx, "draft", &id).await?;
    if draft["state"] != "proposed" {
        return Err(Error::conflict("Only a proposed draft can be revised"));
    }
    let home = home::load(&mut tx).await?.ok_or_else(Error::not_found)?;
    let (agent, _) = store::get(&mut tx, "agent", field(&home, "agent_id")).await?;
    let engine = daemon.engine(field(&agent, "engine_id"))?;
    let chat = chat::ensure(&mut tx, Kind::Agent, field(&agent, "id")).await?;
    let reservation = daemon.turns.admit(&mut tx, &chat, &agent, engine).await?;
    draft["state"] = json!("superseded");
    draft["revise_reason"] = json!(reason);
    draft["resolved_at"] = json!(store::now());
    changed(&mut tx, &draft).await?;
    let message = chat::write_message(
        &mut tx,
        &chat,
        json!({"kind":"user","device_id":device}),
        json!([{"type":"text","text":reason}]),
        "completed",
    )
    .await?;
    tx.commit().await?;
    hub::notify(&daemon);
    let task = format!(
        "The user asked to revise draft {id} (revision {}): {reason}\nCall draft_propose with draft_id {id} and the revised payload.",
        draft["revision"]
    );
    turn::launch(
        &daemon,
        chat,
        reservation,
        task,
        field(&message, "id").to_owned(),
    );
    Ok(json_response(StatusCode::ACCEPTED, draft))
}

async fn continue_plan(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let nothing = || {
        error(
            StatusCode::CONFLICT,
            "nothing_to_continue",
            "No plan step is ready to start",
        )
    };
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut draft, _) = store::get(&mut tx, "draft", &id).await?;
    if draft["kind"] != "plan" || draft["state"] != "accepted" {
        return Err(nothing());
    }
    let ids: Vec<String> = draft["result"]["goal_ids"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|id| id.as_str().map(str::to_owned))
        .collect();
    let started = draft["result"]["started_goal_ids"].clone();
    let Some(step) = ids
        .iter()
        .position(|id| !started.as_array().is_some_and(|s| s.contains(&json!(id))))
    else {
        return Err(nothing());
    };
    if step > 0 && store::get(&mut tx, "goal", &ids[step - 1]).await?.0["status"] != "done" {
        return Err(nothing());
    }
    let (next, _) = store::get(&mut tx, "goal", &ids[step]).await?;
    if next["status"] != "proposed" {
        return Err(nothing());
    }
    goal::begin_step(&mut tx, next).await?;
    draft["result"]["started_goal_ids"]
        .as_array_mut()
        .ok_or_else(Error::internal)?
        .push(json!(ids[step]));
    changed(&mut tx, &draft).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    goal::spawn(Arc::from(daemon.clone()), ids[step].clone());
    Ok(json_response(StatusCode::OK, draft))
}
