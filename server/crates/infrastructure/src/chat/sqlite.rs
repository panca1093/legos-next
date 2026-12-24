//! Records of chats in SQLite, and what old code answers about them.

use std::future::Future;
use std::ops::DerefMut;

use application::chat::ports::{Neighbours, Records};
use domain::chat::{ChatInfo, ChatKind, Event, Permission, Rule, RunFilter, StoredRule};
use domain::ops::Level;
use domain::{Error, Result};
use laravel::db::sqlx::{self, SqliteConnection};
use serde_json::{Value, json};

use super::record::{PermissionRecord, RuleRecord};
use super::runs::run_view;
use crate::db::{Session, all, internal, new_id, one, put, remove, time};
use crate::events::Stored;
use crate::ops::run_at;

/// Chats, goals and engines of agents, in code that has not moved.
pub trait Host: Send + Sync {
    fn ensure(
        &self,
        db: &mut SqliteConnection,
        kind: ChatKind,
        external: &str,
    ) -> impl Future<Output = Result<ChatInfo>> + Send;
    fn find(
        &self,
        db: &mut SqliteConnection,
        kind: ChatKind,
        external: &str,
    ) -> impl Future<Output = Result<Option<ChatInfo>>> + Send;
    fn goal_chat(
        &self,
        db: &mut SqliteConnection,
        goal: &str,
    ) -> impl Future<Output = Option<Option<(ChatKind, String)>>> + Send;
    fn lead_engine(
        &self,
        db: &mut SqliteConnection,
        chat: &ChatInfo,
    ) -> impl Future<Output = Result<String>> + Send;
    fn card(
        &self,
        db: &mut SqliteConnection,
        chat: &ChatInfo,
        card: &str,
        reference: &str,
    ) -> impl Future<Output = Result<()>> + Send;
}

fn view(row: &str) -> Result<String> {
    Ok(run_view(parse(row)?).to_string())
}

fn parse<T: serde::de::DeserializeOwned>(data: &str) -> Result<T> {
    serde_json::from_str(data).map_err(internal)
}

impl<C, A> Records for Session<C, A>
where
    C: DerefMut<Target = SqliteConnection> + Send,
    A: Send,
{
    async fn runs(&mut self, filter: &RunFilter) -> Result<Vec<String>> {
        let rows: Vec<String> = sqlx::query_scalar(concat!(
            "SELECT data FROM entities WHERE kind='run' AND (?1 IS NULL OR json_extract(data,'$.space_id')=?1)
             AND (?2 IS NULL OR json_extract(data,'$.agent_id')=?2) AND (?3 IS NULL OR json_extract(data,'$.issue_id')=?3)
             AND (?4 IS NULL OR json_extract(data,'$.session_id')=?4)
             AND (?5 IS NULL OR ",run_at!()," >= ?5) AND (?6 IS NULL OR ",run_at!()," < ?6)
             ORDER BY ",run_at!()," DESC,id DESC LIMIT ?7"
        ))
        .bind(&filter.space_id)
        .bind(&filter.agent_id)
        .bind(&filter.issue_id)
        .bind(&filter.session_id)
        .bind(&filter.from)
        .bind(&filter.until)
        .bind(filter.limit)
        .fetch_all(self.conn())
        .await
        .map_err(internal)?;
        rows.iter().map(|row| view(row)).collect()
    }

    async fn run(&mut self, id: &str) -> Result<String> {
        let (row, _) = one(self.conn(), "run", id).await?;
        view(&row)
    }

    fn new_permission_id(&self) -> String {
        new_id("prm")
    }

    fn later(&self, seconds: i64) -> String {
        time(seconds)
    }

    async fn add_permission(&mut self, permission: &Permission) -> Result<()> {
        let record = PermissionRecord::from(permission);
        put(
            self.conn(),
            "permission",
            &permission.session_id,
            &permission.id,
            &record,
        )
        .await
    }

    async fn save_permission(&mut self, permission: &Permission) -> Result<()> {
        self.add_permission(permission).await
    }

    async fn permission(&mut self, id: &str) -> Result<Permission> {
        let (data, _) = one(self.conn(), "permission", id).await?;
        Ok(parse::<PermissionRecord>(&data)?.into())
    }

    async fn permissions(&mut self, chat: Option<&str>) -> Result<Vec<Permission>> {
        all(self.conn(), "permission", chat)
            .await?
            .iter()
            .map(|data| parse::<PermissionRecord>(data).map(Into::into))
            .collect()
    }

    async fn rule_exists(&mut self, fingerprint: &str) -> Result<bool> {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM entities WHERE kind='rule' AND parent=?)")
            .bind(fingerprint)
            .fetch_one(self.conn())
            .await
            .map_err(internal)
    }

    async fn add_rule(&mut self, rule: &Rule) -> Result<()> {
        let id = new_id("rul");
        let mut record = RuleRecord::from(rule);
        record.id = Some(id.clone());
        record.created_at = Some(time(0));
        put(self.conn(), "rule", &rule.fingerprint, &id, &record).await
    }

    async fn rules(&mut self) -> Result<Vec<StoredRule>> {
        all(self.conn(), "rule", None)
            .await?
            .iter()
            .map(|data| parse::<RuleRecord>(data).map(Into::into))
            .collect()
    }

    async fn remove_rule(&mut self, id: &str) -> Result<bool> {
        let found = one(self.conn(), "rule", id).await;
        match found {
            Ok(_) => {
                remove(self.conn(), "rule", id).await?;
                Ok(true)
            }
            Err(error) if error.kind == domain::Kind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    async fn stored_access(&mut self, kind: ChatKind, id: &str) -> Result<Option<Option<Level>>> {
        match one(self.conn(), kind.name(), id).await {
            Ok((data, _)) => Ok(Some(super::access(&parse(&data)?))),
            Err(error) if error.kind == domain::Kind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    async fn set_access(&mut self, kind: ChatKind, id: &str, level: Option<Level>) -> Result<()> {
        // Not a record laid over the stored one: clearing takes a key away.
        let (data, _) = one(self.conn(), kind.name(), id).await?;
        let mut data: Value = parse(&data)?;
        let fields = data.as_object_mut().ok_or_else(Error::internal)?;
        match level {
            Some(level) => fields.insert("access".into(), json!(level.name())),
            None => fields.remove("access"),
        };
        sqlx::query("UPDATE entities SET data = ?, version = version + 1 WHERE id = ?")
            .bind(data.to_string())
            .bind(id)
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(())
    }
}

impl<C, A> Neighbours for Session<C, A>
where
    C: DerefMut<Target = SqliteConnection> + Send,
    A: Host,
{
    async fn ensure(&mut self, kind: ChatKind, external: &str) -> Result<ChatInfo> {
        self.activity.ensure(&mut self.conn, kind, external).await
    }

    async fn find(&mut self, kind: ChatKind, external: &str) -> Result<Option<ChatInfo>> {
        self.activity.find(&mut self.conn, kind, external).await
    }

    async fn goal_chat(&mut self, goal: &str) -> Option<Option<(ChatKind, String)>> {
        self.activity.goal_chat(&mut self.conn, goal).await
    }

    async fn lead_engine(&mut self, chat: &ChatInfo) -> Result<String> {
        self.activity.lead_engine(&mut self.conn, chat).await
    }

    async fn card(&mut self, chat: &ChatInfo, card: &str, reference: &str) -> Result<()> {
        self.activity
            .card(&mut self.conn, chat, card, reference)
            .await
    }
}

impl Stored for Event {
    fn topic(&self) -> String {
        match self {
            Self::AccessChanged { topic, .. }
            | Self::PermissionRequested { topic, .. }
            | Self::PermissionResolved { topic, .. } => topic.clone(),
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::AccessChanged { .. } => "chat.access_changed",
            Self::PermissionRequested { .. } => "permission.requested",
            Self::PermissionResolved { .. } => "permission.resolved",
        }
    }

    fn payload(&self) -> Value {
        match self {
            Self::AccessChanged { access, .. } => json!({"level":access.level().name(),
                "source":access.source(),"default":access.default.name()}),
            Self::PermissionRequested { permission, .. } => {
                PermissionRecord::from(permission.as_ref()).shown()
            }
            Self::PermissionResolved {
                id,
                outcome,
                option_id,
                by,
                ..
            } => json!({"permission_id":id,"outcome":outcome,"option_id":option_id,"by":by}),
        }
    }
}
