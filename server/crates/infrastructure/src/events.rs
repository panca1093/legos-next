use std::future::Future;
use std::ops::DerefMut;

use application::ports::Events;
use domain::Result;
use laravel::db::sqlx::{self, SqliteConnection};
use serde_json::Value;

use crate::db::{Session, internal};

/// The activity log, written together with each event.
pub trait Activity: Send + Sync {
    fn record(
        &self,
        db: &mut SqliteConnection,
        topic: &str,
        kind: &str,
        data: &Value,
    ) -> impl Future<Output = Result<()>> + Send;
}

/// How an event of the domain is stored, which is also what clients receive.
pub trait Stored: Sync {
    fn topic(&self) -> String;
    fn kind(&self) -> &'static str;
    fn payload(&self) -> Value;
}

pub async fn emit(
    db: &mut SqliteConnection,
    activity: &impl Activity,
    topic: &str,
    kind: &str,
    data: &Value,
) -> Result<i64> {
    activity.record(db, topic, kind, data).await?;
    sqlx::query_scalar("INSERT INTO events(topic, type, data) VALUES (?, ?, ?) RETURNING seq")
        .bind(topic)
        .bind(kind)
        .bind(data.to_string())
        .fetch_one(db)
        .await
        .map_err(internal)
}

impl<E, C, A> Events<E> for Session<C, A>
where
    E: Stored,
    C: DerefMut<Target = SqliteConnection> + Send,
    A: Activity,
{
    async fn publish(&mut self, event: &E) -> Result<()> {
        emit(
            &mut self.conn,
            &self.activity,
            &event.topic(),
            event.kind(),
            &event.payload(),
        )
        .await?;
        Ok(())
    }
}
