use std::ops::DerefMut;
use std::path::Path;
use std::sync::Arc;

use application::spaces::ports::Records as _;
use application::work::drafts;
use application::work::ports::{Desk, Records};
use axum::http::StatusCode;
use domain::agents::Name;
use domain::spaces::Given;
use domain::{Error as Refused, Kind as Why};
use infrastructure::db::Session;
use infrastructure::spaces::read_agent;
use laravel::db::sqlx::{Connection, SqliteConnection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::{
    Daemon, agents,
    chat::{self, Kind},
    chat_area, home,
    http::{self, Error, Result, json_response, workspace},
    hub::{self, ActivityLog, Running},
    mcp,
    store::{self, field},
    turn, work_area,
};

pub fn routes(route: &mut Router) {
    route.post("/drafts/{id}/revise", revise);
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

pub async fn propose(daemon: &Arc<Daemon>, scope: &mcp::Scope, args: &Value) -> Result<Value> {
    let chat = chat_area::info(&scope.chat);
    Ok(work_area::cases(daemon.clone())
        .draft_propose(&chat, args)
        .await?)
}

pub(crate) async fn make_agent(
    tx: &mut SqliteConnection,
    daemon: &Daemon,
    spec: &Value,
) -> domain::Result<Value> {
    let engine = daemon
        .engine(field(spec, "engine_id"))
        .map_err(|_| Refused::new(Why::InvalidEngine, "engine does not exist"))?;
    if !crate::engines::is_installed(engine) {
        return Err(Refused::new(Why::InvalidEngine, "engine is not installed"));
    }
    let soul = format!("{}\n\n{}", field(spec, "purpose"), field(spec, "why"));
    Name::Soul.check(Some(&soul))?;
    let input = json!({"name":spec["name"],"role":"Specialist","title":spec["purpose"],
        "engine_id":engine.id()});
    let files = agents::folders(&daemon.config.data);
    let mut session = work_area::within(tx);
    let soul = Given::Is(soul);
    let made = application::spaces::agents::create_in(
        &mut session,
        &daemon.engines,
        &files,
        &input,
        &soul,
    )
    .await?;
    Ok(Session::<&mut SqliteConnection, ActivityLog>::record(&made))
}

impl<C> Desk<Session<C, ActivityLog>> for Running
where
    C: DerefMut<Target = SqliteConnection> + Send,
{
    async fn create_space(
        &self,
        tx: &mut Session<C, ActivityLog>,
        input: &Value,
    ) -> domain::Result<Value> {
        application::spaces::space::create_in(&mut work_area::within(tx.conn()), input).await
    }

    async fn create_agent(
        &self,
        tx: &mut Session<C, ActivityLog>,
        spec: &Value,
    ) -> domain::Result<Value> {
        make_agent(tx.conn(), &self.0, spec).await
    }

    async fn join_space(
        &self,
        tx: &mut Session<C, ActivityLog>,
        agent: &Value,
        space: &str,
    ) -> domain::Result<()> {
        let mut linked = agent.clone();
        linked["space_ids"]
            .as_array_mut()
            .ok_or_else(Refused::internal)?
            .push(json!(space));
        let (before, after) = (read_agent(agent.clone()), read_agent(linked.clone()));
        let mut session = work_area::within(tx.conn());
        application::spaces::agents::link(&mut session, &after, Some(&before)).await?;
        session.save(&linked).await
    }

    async fn add_source(
        &self,
        tx: &mut Session<C, ActivityLog>,
        space: &str,
        source: &Value,
    ) -> domain::Result<()> {
        let mut session = work_area::within(tx.conn());
        application::spaces::sources::save(&mut session, space, source).await
    }

    async fn local_repo(&self, path: &str) -> domain::Result<Value> {
        let invalid = || {
            Refused::new(
                Why::InvalidRepo,
                "repo_path must be an existing folder inside a git repository",
            )
        };
        if path.chars().count() > 4096 {
            return Err(invalid());
        }
        let mut found = workspace::local_repo(path).await.map_err(|_| invalid())?;
        let name = Path::new(field(&found, "path")).file_name().map_or_else(
            || "repo".to_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
        found["name"] = json!(name);
        Ok(found)
    }
}

/// Stays in old code: a turn that may not start is answered with its budget card.
async fn revise(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    let device = api::security::device(&req)?.id;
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
    drafts::changed(&mut work_area::within(&mut tx), &draft).await?;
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
