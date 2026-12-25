use std::ops::DerefMut;
use std::path::Path;
use std::sync::Arc;

use application::chat::run::IssueChat;
use application::spaces::ports::Records as _;
use application::work::ports::Admission;
use application::work::ports::{Desk, Records};
use domain::chat::ChatKind;
use domain::spaces::Given;
use domain::{Error as Refused, Kind as Why};
use infrastructure::db::Session;
use infrastructure::spaces::read_agent;
use laravel::db::sqlx::SqliteConnection;
use serde_json::{Value, json};

use crate::{
    Daemon, agents, chat, chat_area,
    http::{Result, workspace},
    hub::{ActivityLog, Running},
    mcp,
    store::field,
    work_area,
};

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
    let input = json!({"name":spec["name"],"role":"Specialist","title":spec["purpose"],
        "engine_id":engine.id(),"soul":soul});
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
    async fn admit_issue(
        &self,
        tx: &mut Session<C, ActivityLog>,
        chat: &IssueChat,
        agent: &Value,
    ) -> Admission {
        crate::goal::admit(&self.0, tx.conn(), crate::goal::issue_chat(chat), agent).await
    }

    async fn admit_chat(
        &self,
        tx: &mut Session<C, ActivityLog>,
        kind: ChatKind,
        chat: &Value,
        agent: &Value,
    ) -> Admission {
        let chat = chat::Chat {
            kind: chat_area::kind_of(kind),
            data: chat.clone(),
        };
        crate::goal::admit(&self.0, tx.conn(), chat, agent).await
    }

    async fn engine_agent(
        &self,
        tx: &mut Session<C, ActivityLog>,
        engine: &str,
    ) -> domain::Result<Value> {
        let engine = self.0.engine(engine).map_err(|_| Refused::not_found())?;
        let files = agents::folders(&self.0.config.data);
        let mut session = work_area::within(tx.conn());
        let made = application::spaces::agents::of_engine(&mut session, &files, engine).await?;
        Ok(Session::<&mut SqliteConnection, ActivityLog>::record(&made))
    }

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
