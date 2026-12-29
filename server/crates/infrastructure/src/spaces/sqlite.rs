//! The spaces interfaces on one SQLite connection.

use std::future::Future;
use std::ops::DerefMut;

use application::spaces::ports::{Candidate, Event, Kept, Neighbours, Records};
use domain::Result;
use domain::agents::Identity;
use domain::engines::Engine;
use domain::spaces::{Agent, Source, Space, What, Worktree};
use laravel::db::sqlx::{self, SqliteConnection};
use serde_json::{Value, json};

use super::record;
use crate::db::{Session, all, internal, new_id, one};
use crate::events::Stored;

/// What chat and work, which have not moved, answer inside the same transaction.
pub trait Host: Send + Sync {
    type Choice: Send;
    type Reservation: Send;

    fn check_budget(&self, record: &Value) -> Result<()>;
    fn is_home_agent(
        &self,
        db: &mut SqliteConnection,
        agent: &str,
    ) -> impl Future<Output = Result<bool>> + Send;
    fn leads_session(
        &self,
        db: &mut SqliteConnection,
        agent: &str,
    ) -> impl Future<Output = Result<bool>> + Send;
    fn owns_routines(
        &self,
        db: &mut SqliteConnection,
        agent: &str,
    ) -> impl Future<Output = Result<bool>> + Send;
    fn sessions_in(
        &self,
        db: &mut SqliteConnection,
        worktree: &str,
    ) -> impl Future<Output = Result<Vec<(String, bool)>>> + Send;
    fn session_start(
        &self,
        db: &mut SqliteConnection,
        session: &str,
    ) -> impl Future<Output = Result<(String, Option<String>)>> + Send;
    fn goal_runs_on(
        &self,
        db: &mut SqliteConnection,
        worktree: &str,
    ) -> impl Future<Output = Result<bool>> + Send;
    fn candidate(
        &self,
        db: &mut SqliteConnection,
        goal: &str,
    ) -> impl Future<Output = Result<Candidate>> + Send;
    fn start_with(
        &self,
        db: &mut SqliteConnection,
        agent: &str,
        level: &str,
    ) -> impl Future<Output = Result<()>> + Send;
    fn use_model(
        &self,
        db: &mut SqliteConnection,
        agent: &str,
        choice: Self::Choice,
    ) -> impl Future<Output = Result<Self::Reservation>> + Send;
}

impl<C, A> Neighbours for Session<C, A>
where
    C: DerefMut<Target = SqliteConnection> + Send,
    A: Host,
{
    type Choice = A::Choice;
    type Reservation = A::Reservation;
    type Record = Value;

    fn check_budget(&self, record: &Value) -> Result<()> {
        self.activity.check_budget(record)
    }
    async fn is_home_agent(&mut self, agent: &str) -> Result<bool> {
        self.activity.is_home_agent(&mut self.conn, agent).await
    }
    async fn leads_session(&mut self, agent: &str) -> Result<bool> {
        self.activity.leads_session(&mut self.conn, agent).await
    }
    async fn owns_routines(&mut self, agent: &str) -> Result<bool> {
        self.activity.owns_routines(&mut self.conn, agent).await
    }
    async fn sessions_in(&mut self, worktree: &str) -> Result<Vec<(String, bool)>> {
        self.activity.sessions_in(&mut self.conn, worktree).await
    }
    async fn session_start(&mut self, session: &str) -> Result<(String, Option<String>)> {
        self.activity.session_start(&mut self.conn, session).await
    }
    async fn goal_runs_on(&mut self, worktree: &str) -> Result<bool> {
        self.activity.goal_runs_on(&mut self.conn, worktree).await
    }
    async fn candidate(&mut self, goal: &str) -> Result<Candidate> {
        self.activity.candidate(&mut self.conn, goal).await
    }
    async fn start_with(&mut self, agent: &str, level: &str) -> Result<()> {
        self.activity.start_with(&mut self.conn, agent, level).await
    }
    async fn use_model(&mut self, agent: &str, choice: A::Choice) -> Result<A::Reservation> {
        self.activity.use_model(&mut self.conn, agent, choice).await
    }
}

fn kind(kept: Kept) -> &'static str {
    match kept {
        Kept::Active => "agent",
        Kept::Archived => "archived_agent",
    }
}

fn parse(data: &str) -> Result<Value> {
    serde_json::from_str(data).map_err(internal)
}

async fn records(
    db: &mut SqliteConnection,
    kind: &str,
    parent: Option<&str>,
) -> Result<Vec<Value>> {
    all(db, kind, parent)
        .await?
        .iter()
        .map(|data| parse(data))
        .collect()
}

async fn add(db: &mut SqliteConnection, kind: &str, parent: &str, data: &Value) -> Result<()> {
    sqlx::query("INSERT INTO entities(id, kind, parent, data) VALUES (?, ?, ?, ?)")
        .bind(data["id"].as_str())
        .bind(kind)
        .bind(parent)
        .bind(data.to_string())
        .execute(db)
        .await
        .map_err(internal)?;
    Ok(())
}

/// Writes the whole record, so that a field a use case took away is gone.
async fn save(db: &mut SqliteConnection, data: &Value) -> Result<()> {
    sqlx::query("UPDATE entities SET data = ?, version = version + 1 WHERE id = ?")
        .bind(data.to_string())
        .bind(data["id"].as_str())
        .execute(db)
        .await
        .map_err(internal)?;
    Ok(())
}

async fn delete(db: &mut SqliteConnection, id: &str) -> Result<()> {
    sqlx::query("DELETE FROM entities WHERE id = ?")
        .bind(id)
        .execute(db)
        .await
        .map_err(internal)?;
    Ok(())
}

impl<C, A> Records for Session<C, A>
where
    C: DerefMut<Target = SqliteConnection> + Send,
    A: Send,
{
    type Raw = Value;

    async fn agent_record(&mut self, kept: Kept, id: &str) -> Result<(Agent<Value>, i64)> {
        let (data, version) = one(self.conn(), kind(kept), id).await?;
        Ok((record::agent(parse(&data)?), version))
    }

    async fn agent_records(&mut self, kept: Kept) -> Result<Vec<Agent<Value>>> {
        let rows = records(self.conn(), kind(kept), None).await?;
        Ok(rows.into_iter().map(record::agent).collect())
    }

    async fn implicit_agent(&mut self, engine: &str) -> Result<Option<Agent<Value>>> {
        let id: Option<String> = sqlx::query_scalar(
            "SELECT id FROM entities WHERE kind = 'agent' AND json_extract(data, '$.implicit_engine') = ?",
        )
        .bind(engine)
        .fetch_optional(self.conn())
        .await
        .map_err(internal)?;
        match id {
            Some(id) => Ok(Some(self.agent_record(Kept::Active, &id).await?.0)),
            None => Ok(None),
        }
    }

    fn new_agent(&self, input: &Value) -> Agent<Value> {
        record::new_agent(input)
    }

    fn new_engine_agent(&self, engine: &Engine) -> Agent<Value> {
        record::new_engine_agent(&engine.name, &engine.id())
    }

    fn changed_agent(&self, before: &Agent<Value>, input: &Value) -> Agent<Value> {
        record::changed_agent(before, input)
    }

    async fn insert_agent(&mut self, agent: &Agent<Value>) -> Result<()> {
        add(self.conn(), "agent", "", &record::agent_data(agent)).await
    }

    async fn save_agent(&mut self, agent: &Agent<Value>) -> Result<()> {
        save(self.conn(), &record::agent_data(agent)).await
    }

    async fn move_agent(&mut self, agent: &Agent<Value>, to: Kept) -> Result<()> {
        sqlx::query("UPDATE entities SET kind=?, data=?, version=version+1 WHERE id=?")
            .bind(kind(to))
            .bind(record::agent_data(agent).to_string())
            .bind(&agent.id)
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(())
    }

    async fn delete_agent(&mut self, id: &str) -> Result<()> {
        sqlx::query(
            "DELETE FROM entities WHERE id = ?1 OR (kind='instruction_proposal' AND parent=?1)",
        )
        .bind(id)
        .execute(self.conn())
        .await
        .map_err(internal)?;
        Ok(())
    }

    async fn unread_notes(&mut self, agent: &str) -> Result<Vec<String>> {
        sqlx::query_scalar("SELECT id FROM entities WHERE kind='memory' AND (parent=?1 OR (json_extract(data,'$.saved_by')=?1 AND json_extract(data,'$.review') IN ('pending','rejected','invalidated')))")
            .bind(format!("agent:{agent}"))
            .fetch_all(self.conn())
            .await
            .map_err(internal)
    }

    fn record(agent: &Agent<Value>) -> Value {
        record::agent_data(agent)
    }

    async fn space(&mut self, id: &str) -> Result<(Space<Value>, i64)> {
        let (data, version) = one(self.conn(), "space", id).await?;
        Ok((record::space(parse(&data)?), version))
    }

    async fn spaces(&mut self) -> Result<Vec<Space<Value>>> {
        let rows = records(self.conn(), "space", None).await?;
        Ok(rows.into_iter().map(record::space).collect())
    }

    fn new_space(&self, input: &Value) -> Space<Value> {
        record::new_space(input)
    }

    fn changed_space(&self, before: &Space<Value>, input: &Value) -> Space<Value> {
        record::changed_space(before, input)
    }

    async fn insert_space(&mut self, space: &Space<Value>) -> Result<()> {
        add(self.conn(), "space", "", &record::space_data(space)).await
    }

    async fn save_space(&mut self, space: &Space<Value>) -> Result<()> {
        save(self.conn(), &record::space_data(space)).await
    }

    fn space_record(space: &Space<Value>) -> Value {
        record::space_data(space)
    }

    async fn source(&mut self, id: &str) -> Result<Source<Value>> {
        let (data, _) = one(self.conn(), "source", id).await?;
        Ok(record::source(parse(&data)?))
    }

    async fn sources(&mut self, space: &str) -> Result<Vec<Source<Value>>> {
        let rows = records(self.conn(), "source", Some(space)).await?;
        Ok(rows.into_iter().map(record::source).collect())
    }

    fn new_source(&self, space: &str, name: &str, what: &What) -> Value {
        record::new_source(space, name, what)
    }

    async fn insert_source(&mut self, space: &str, source: &Value) -> Result<()> {
        add(self.conn(), "source", space, source).await
    }

    async fn delete_source(&mut self, id: &str) -> Result<()> {
        delete(self.conn(), id).await
    }

    async fn worktree(&mut self, id: &str) -> Result<Worktree> {
        let (data, _) = one(self.conn(), "worktree", id).await?;
        Ok(record::worktree(parse(&data)?))
    }

    async fn worktrees(&mut self, source: &str) -> Result<Vec<Worktree>> {
        let rows = records(self.conn(), "worktree", Some(source)).await?;
        Ok(rows.into_iter().map(record::worktree).collect())
    }

    async fn worktree_records(&mut self, source: &str) -> Result<Vec<(Worktree, Value)>> {
        let rows = records(self.conn(), "worktree", Some(source)).await?;
        Ok(rows
            .into_iter()
            .map(|data| (record::worktree(data.clone()), data))
            .collect())
    }

    async fn delete_worktree(&mut self, id: &str) -> Result<()> {
        delete(self.conn(), id).await
    }

    fn identity_of(agent: &Agent<Value>) -> Identity {
        crate::agents::read(&record::agent_data(agent))
    }

    fn remember(agent: &mut Agent<Value>, identity: &Identity) {
        crate::agents::write(identity, &mut agent.raw);
    }

    fn new_id(&self, prefix: &str) -> String {
        new_id(prefix)
    }

    async fn record_denied(&mut self, detail: &str) -> Result<()> {
        let data = json!({"detail":detail});
        crate::ops::append(
            self.conn(),
            "",
            "you",
            "terminal.open_denied",
            "terminal",
            "",
            Some(&data),
        )
        .await
    }
}

impl Stored for Event<Value> {
    fn topic(&self) -> String {
        match self {
            Self::SourceAttached { space, .. }
            | Self::SourceDetached { space, .. }
            | Self::WorktreeRemoved { space, .. }
            | Self::TerminalExited { space, .. }
            | Self::TerminalClosed { space, .. } => format!("space:{space}"),
            Self::TerminalCreated(terminal) => format!("space:{}", terminal.space_id),
            _ => "node".into(),
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::AgentCreated(_) => "agent.created",
            Self::AgentUpdated(_) => "agent.updated",
            Self::AgentDeleted(_) => "agent.deleted",
            Self::SpaceCreated(_) => "space.created",
            Self::SpaceUpdated(_) => "space.updated",
            Self::SpaceArchived(_) => "space.archived",
            Self::SourceAttached { .. } => "source.attached",
            Self::SourceDetached { .. } => "source.detached",
            Self::WorktreeRemoved { .. } => "worktree.updated",
            Self::TerminalCreated(_) => "terminal.created",
            Self::TerminalExited { .. } => "terminal.exited",
            Self::TerminalClosed { .. } => "terminal.closed",
        }
    }

    fn payload(&self) -> Value {
        match self {
            Self::AgentCreated(record)
            | Self::AgentUpdated(record)
            | Self::SpaceCreated(record)
            | Self::SpaceUpdated(record) => record.clone(),
            Self::SourceAttached { source, .. } => source.clone(),
            Self::AgentDeleted(id) | Self::SpaceArchived(id) => json!({"id":id}),
            Self::SourceDetached { id, .. } => json!({"id":id}),
            Self::WorktreeRemoved { id, .. } => json!({"worktree_id":id,"state":"removed"}),
            Self::TerminalCreated(terminal) => json!(terminal),
            Self::TerminalExited { id, code, .. } => json!({"terminal_id":id,"exit_code":code}),
            Self::TerminalClosed { id, .. } => json!({"terminal_id":id}),
        }
    }
}
