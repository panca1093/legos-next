//! Servers and the harness ledger, on one SQLite connection.

use std::ops::DerefMut;

use application::connections::delivery::StudioCatalog;
use application::connections::gateway::CallLog;
use application::connections::ports::{Event, Ledger, Logged, Servers};
use application::connections::takeover::{Baseline, Baselines};
use domain::Result;
use domain::connections::Owned;
use domain::connections::servers::Server;
use laravel::db::sqlx::{self, SqliteConnection};
use serde_json::{Value, json};

use super::record::Record;
use crate::db::{Session, all, internal, new_id, one, remove};
use crate::events::Stored;

const KIND: &str = "mcp_server";

fn parse(data: &str) -> Result<Record> {
    serde_json::from_str(data).map_err(internal)
}

impl<C, A> Servers for Session<C, A>
where
    C: DerefMut<Target = SqliteConnection> + Send,
    A: Send,
{
    async fn server(&mut self, id: &str) -> Result<(Server, i64)> {
        let (data, version) = one(self.conn(), KIND, id).await?;
        Ok(((&parse(&data)?).into(), version))
    }

    async fn servers(&mut self) -> Result<Vec<Server>> {
        let records = all(self.conn(), KIND, None).await?;
        records
            .iter()
            .map(|data| Ok((&parse(data)?).into()))
            .collect()
    }

    async fn add_server(&mut self, server: &Server) -> Result<()> {
        let data = serde_json::to_string(&Record::of(server, None)).map_err(internal)?;
        sqlx::query("INSERT INTO entities(id, kind, parent, data) VALUES (?, ?, '', ?)")
            .bind(&server.id)
            .bind(KIND)
            .bind(data)
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(())
    }

    async fn save_server(&mut self, server: &Server) -> Result<()> {
        let (old, _) = one(self.conn(), KIND, &server.id).await?;
        let record = Record::of(server, Some(parse(&old)?));
        let data = serde_json::to_string(&record).map_err(internal)?;
        sqlx::query(
            "UPDATE entities SET data = ?, version = version + 1 WHERE id = ? AND kind = ?",
        )
        .bind(data)
        .bind(&server.id)
        .bind(KIND)
        .execute(self.conn())
        .await
        .map_err(internal)?;
        Ok(())
    }

    async fn remove_server(&mut self, id: &str) -> Result<()> {
        remove(self.conn(), KIND, id).await?;
        sqlx::query("DELETE FROM import_baselines WHERE kind = 'server' AND id = ?")
            .bind(id)
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(())
    }

    async fn log_server(&mut self, id: &str, line: Logged) -> Result<()> {
        let (action, data) = match &line {
            Logged::Created { name, transport } => (
                "mcp_server.created",
                Some(json!({"name":name,"transport":transport})),
            ),
            Logged::Updated { name, enabled } => (
                "mcp_server.updated",
                Some(json!({"name":name,"enabled":enabled})),
            ),
            Logged::Confirmed { endpoint } => (
                "mcp_server.updated",
                Some(json!({"confirmed":true,"endpoint":endpoint})),
            ),
            Logged::Deleted => ("mcp_server.deleted", None),
        };
        crate::ops::append(self.conn(), "", "you", action, KIND, id, data.as_ref()).await
    }

    fn new_server_id(&self) -> String {
        new_id("mcs")
    }
}

impl<C, A> Ledger for Session<C, A>
where
    C: DerefMut<Target = SqliteConnection> + Send,
    A: Send,
{
    async fn owned(&mut self, kind: &str, id: &str, harness: &str) -> Result<Option<Owned>> {
        owned(self.conn(), kind, id, harness).await
    }

    async fn remember(&mut self, kind: &str, id: &str, harness: &str, owned: &Owned) -> Result<()> {
        remember(self.conn(), kind, id, harness, owned).await
    }

    async fn forget(&mut self, kind: &str, id: &str, harness: &str) -> Result<()> {
        forget(self.conn(), kind, id, harness).await
    }

    async fn skill_harnesses(&mut self, slug: &str) -> Result<Vec<String>> {
        sqlx::query_scalar(
            "SELECT harness FROM harness_ledger WHERE kind='skill' AND id=?1
             UNION SELECT harness FROM skill_harness_sync WHERE slug=?1",
        )
        .bind(slug)
        .fetch_all(self.conn())
        .await
        .map_err(internal)
    }

    async fn forget_old_skill(&mut self, slug: &str, harness: &str) -> Result<()> {
        sqlx::query("DELETE FROM skill_harness_sync WHERE slug=? AND harness=?")
            .bind(slug)
            .bind(harness)
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(())
    }
}

pub async fn owned(
    db: &mut SqliteConnection,
    kind: &str,
    id: &str,
    harness: &str,
) -> Result<Option<Owned>> {
    let row: Option<(String, String, String)> = sqlx::query_as(
        "SELECT file,key,hash FROM harness_ledger WHERE kind=? AND id=? AND harness=?",
    )
    .bind(kind)
    .bind(id)
    .bind(harness)
    .fetch_optional(db)
    .await
    .map_err(internal)?;
    Ok(row.map(|(file, key, hash)| Owned { file, key, hash }))
}

pub async fn remember(
    db: &mut SqliteConnection,
    kind: &str,
    id: &str,
    harness: &str,
    owned: &Owned,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO harness_ledger(kind,id,harness,file,key,hash) VALUES(?,?,?,?,?,?)
         ON CONFLICT(kind,id,harness) DO UPDATE SET file=excluded.file, key=excluded.key, hash=excluded.hash",
    )
    .bind(kind)
    .bind(id)
    .bind(harness)
    .bind(&owned.file)
    .bind(&owned.key)
    .bind(&owned.hash)
    .execute(db)
    .await
    .map_err(internal)?;
    Ok(())
}

pub async fn forget(db: &mut SqliteConnection, kind: &str, id: &str, harness: &str) -> Result<()> {
    sqlx::query("DELETE FROM harness_ledger WHERE kind=? AND id=? AND harness=?")
        .bind(kind)
        .bind(id)
        .bind(harness)
        .execute(db)
        .await
        .map_err(internal)?;
    Ok(())
}

impl Stored for Event {
    fn topic(&self) -> String {
        "node".into()
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::ServerUpdated(_) | Self::ServerDeleted(_) => "mcp_server.updated",
            Self::SkillUpdated(_) => "skill.updated",
            Self::AgentChanged(_) => "agent.updated",
        }
    }

    fn payload(&self) -> Value {
        match self {
            Self::ServerUpdated(view) => json!(view),
            Self::ServerDeleted(id) => json!({"server_id":id,"deleted":true}),
            Self::SkillUpdated(version) => json!(version),
            Self::AgentChanged(id) => json!({"id":id}),
        }
    }
}

/// Studio's own tools, which the areas right of connections offer.
pub trait Tools: Send + Sync {
    fn names(
        &self,
        db: &mut SqliteConnection,
        chat_kind: &str,
        agent: &str,
    ) -> impl std::future::Future<Output = Vec<String>> + Send;
}

impl<C, A> StudioCatalog for Session<C, A>
where
    C: DerefMut<Target = SqliteConnection> + Send,
    A: Tools,
{
    async fn studio_tools(&mut self, chat_kind: &str, agent: &str) -> Vec<String> {
        self.activity.names(&mut self.conn, chat_kind, agent).await
    }
}

/// The activity log, for calls that happen outside any transaction.
pub struct ActivityCalls;

impl CallLog for ActivityCalls {
    async fn call(
        &self,
        space: &str,
        actor: &str,
        action: &'static str,
        server: &str,
        data: &Value,
    ) -> Result<()> {
        let mut db = crate::db::connection().await?;
        crate::ops::append(&mut db, space, actor, action, KIND, server, Some(data)).await
    }
}

impl<C, A> Baselines for Session<C, A>
where
    C: DerefMut<Target = SqliteConnection> + Send,
    A: Send,
{
    async fn baselines(&mut self, kind: &str, id: &str) -> Result<Vec<Baseline>> {
        let rows: Vec<(String, String, String, String, String, String)> = sqlx::query_as(
            "SELECT source_id,harness,path,key,source_hash,studio_hash FROM import_baselines WHERE kind=? AND id=? ORDER BY source_id",
        )
        .bind(kind)
        .bind(id)
        .fetch_all(self.conn())
        .await
        .map_err(internal)?;
        Ok(rows
            .into_iter()
            .map(
                |(source_id, harness, path, key, source_hash, studio_hash)| Baseline {
                    source_id,
                    harness,
                    path,
                    key,
                    source_hash,
                    studio_hash,
                },
            )
            .collect())
    }

    async fn add_baseline(&mut self, kind: &str, id: &str, baseline: &Baseline) -> Result<()> {
        sqlx::query(
            "INSERT INTO import_baselines(kind,id,source_id,harness,path,key,source_hash,studio_hash) VALUES(?,?,?,?,?,?,?,?)
             ON CONFLICT(kind,id,source_id) DO UPDATE SET source_hash=excluded.source_hash, studio_hash=excluded.studio_hash
             WHERE excluded.kind='skill' AND excluded.studio_hash=(SELECT hash FROM skill_versions WHERE slug=excluded.id ORDER BY seq DESC LIMIT 1)",
        )
        .bind(kind)
        .bind(id)
        .bind(&baseline.source_id)
        .bind(&baseline.harness)
        .bind(&baseline.path)
        .bind(&baseline.key)
        .bind(&baseline.source_hash)
        .bind(&baseline.studio_hash)
        .execute(self.conn())
        .await
        .map_err(internal)?;
        Ok(())
    }

    async fn installed_skills(&mut self) -> Result<Vec<(String, String)>> {
        sqlx::query_as(
            "SELECT slug, harness FROM skill_harness_sync UNION SELECT id, harness FROM harness_ledger WHERE kind='skill'",
        )
        .fetch_all(self.conn())
        .await
        .map_err(internal)
    }
}
