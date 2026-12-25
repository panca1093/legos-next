use std::ops::DerefMut;

use application::ports::{Database, Moment, Transaction};
use domain::{Error, Result};
use laravel::db::{self, sqlx};
use serde::Serialize;
use serde_json::Value;
use sqlx::pool::PoolConnection;
use sqlx::{Sqlite, SqliteConnection};

pub async fn connection() -> Result<PoolConnection<Sqlite>> {
    let pool = db::default_connection_for::<Sqlite>().map_err(internal)?;
    pool.acquire().await.map_err(internal)
}

/// A new id such as `mem_01J...`.
pub fn new_id(prefix: &str) -> String {
    format!("{prefix}_{}", ulid::Ulid::new())
}

/// A time this many seconds from now, as it is stored.
pub fn time(offset_seconds: i64) -> String {
    (chrono::Utc::now() + chrono::Duration::seconds(offset_seconds))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn now() -> String {
    time(0)
}

pub(crate) fn internal<E>(_: E) -> Error {
    Error::internal()
}

/// A record as JSON, written over what is stored so that unknown fields survive.
pub(crate) fn over(record: &impl Serialize, stored: Option<&str>) -> Result<String> {
    let new = serde_json::to_value(record).map_err(internal)?;
    let mut data = match stored {
        Some(stored) => serde_json::from_str(stored).map_err(internal)?,
        None => Value::Null,
    };
    merge(&mut data, new);
    Ok(data.to_string())
}

fn merge(into: &mut Value, new: Value) {
    match (into, new) {
        (Value::Object(into), Value::Object(new)) => {
            for (key, value) in new {
                merge(into.entry(key).or_insert(Value::Null), value);
            }
        }
        (into, new) => *into = new,
    }
}

/// Adds a record below a parent, or writes it over the stored one and raises its version.
pub(crate) async fn put(
    db: &mut SqliteConnection,
    kind: &str,
    parent: &str,
    id: &str,
    record: &(impl Serialize + Sync),
) -> Result<()> {
    let stored: Option<String> =
        sqlx::query_scalar("SELECT data FROM entities WHERE id = ? AND kind = ?")
            .bind(id)
            .bind(kind)
            .fetch_optional(&mut *db)
            .await
            .map_err(internal)?;
    let sql = if stored.is_some() {
        "UPDATE entities SET data = ?3, version = version + 1 WHERE id = ?1 AND kind = ?2"
    } else {
        "INSERT INTO entities(id, kind, parent, data) VALUES (?1, ?2, ?4, ?3)"
    };
    sqlx::query(sql)
        .bind(id)
        .bind(kind)
        .bind(over(record, stored.as_deref())?)
        .bind(parent)
        .execute(db)
        .await
        .map_err(internal)?;
    Ok(())
}

fn parse(data: &str) -> Result<Value> {
    serde_json::from_str(data).map_err(internal)
}

/// A record and its version, as JSON.
pub async fn get(db: &mut SqliteConnection, kind: &str, id: &str) -> Result<(Value, i64)> {
    let (data, version) = one(db, kind, id).await?;
    Ok((parse(&data)?, version))
}

/// The records of a kind, of one parent or of all, as JSON.
pub async fn list(
    db: &mut SqliteConnection,
    kind: &str,
    parent: Option<&str>,
) -> Result<Vec<Value>> {
    let records = all(db, kind, parent).await?;
    records.iter().map(|data| parse(data)).collect()
}

pub async fn add(db: &mut SqliteConnection, kind: &str, parent: &str, data: &Value) -> Result<()> {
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

/// Writes a whole record over the stored one and raises its version.
pub async fn save(db: &mut SqliteConnection, data: &Value) -> Result<()> {
    sqlx::query("UPDATE entities SET data = ?, version = version + 1 WHERE id = ?")
        .bind(data.to_string())
        .bind(data["id"].as_str())
        .execute(db)
        .await
        .map_err(internal)?;
    Ok(())
}

/// The number of the newest event.
pub async fn head(db: &mut SqliteConnection) -> Result<i64> {
    sqlx::query_scalar(
        "SELECT coalesce((SELECT seq FROM sqlite_sequence WHERE name = 'events'), 0)",
    )
    .fetch_one(db)
    .await
    .map_err(internal)
}

/// The stored records of a kind, of one parent or of all, by id.
pub(crate) async fn all(
    db: &mut SqliteConnection,
    kind: &str,
    parent: Option<&str>,
) -> Result<Vec<String>> {
    sqlx::query_scalar(
        "SELECT data FROM entities WHERE kind = ?1 AND (?2 IS NULL OR parent = ?2) ORDER BY id",
    )
    .bind(kind)
    .bind(parent)
    .fetch_all(db)
    .await
    .map_err(internal)
}

/// A stored record and its version.
pub(crate) async fn one(db: &mut SqliteConnection, kind: &str, id: &str) -> Result<(String, i64)> {
    sqlx::query_as("SELECT data, version FROM entities WHERE id = ? AND kind = ?")
        .bind(id)
        .bind(kind)
        .fetch_optional(db)
        .await
        .map_err(internal)?
        .ok_or_else(Error::not_found)
}

pub(crate) async fn remove(db: &mut SqliteConnection, kind: &str, id: &str) -> Result<()> {
    sqlx::query("DELETE FROM entities WHERE kind = ? AND id = ?")
        .bind(kind)
        .bind(id)
        .execute(db)
        .await
        .map_err(internal)?;
    Ok(())
}

/// The stores and events of one connection: our own transaction, or one a caller has open.
pub struct Session<C, A> {
    pub(crate) conn: C,
    pub(crate) activity: A,
}

impl<'c, A> Session<&'c mut SqliteConnection, A> {
    /// Works inside the caller's transaction, which the caller commits or drops.
    pub fn within(conn: &'c mut SqliteConnection, activity: A) -> Self {
        Self { conn, activity }
    }
}

impl<C: DerefMut<Target = SqliteConnection>, A> Session<C, A> {
    pub fn conn(&mut self) -> &mut SqliteConnection {
        &mut self.conn
    }
}

impl<C, A> Moment for Session<C, A>
where
    C: DerefMut<Target = SqliteConnection> + Send,
    A: Send,
{
    async fn head(&mut self) -> Result<i64> {
        sqlx::query_scalar(
            "SELECT coalesce((SELECT seq FROM sqlite_sequence WHERE name = 'events'), 0)",
        )
        .fetch_one(self.conn())
        .await
        .map_err(internal)
    }

    fn now(&self) -> String {
        now()
    }
}

pub struct SqliteDatabase<A> {
    pub activity: A,
}

impl<A: Clone> SqliteDatabase<A> {
    async fn start(&self, sql: &'static str) -> Result<OwnSession<A>> {
        let pool = db::default_connection_for::<Sqlite>()
            .map_err(internal)?
            .native_pool()
            .await
            .map_err(internal)?;
        let conn = pool.begin_with(sql).await.map_err(internal)?;
        Ok(Session {
            conn,
            activity: self.activity.clone(),
        })
    }
}

pub type OwnSession<A> = Session<sqlx::Transaction<'static, Sqlite>, A>;

impl<A: Clone + Send + Sync + 'static> Database for SqliteDatabase<A> {
    type Tx = OwnSession<A>;

    async fn begin(&self) -> Result<Self::Tx> {
        self.start("BEGIN IMMEDIATE").await
    }

    async fn read(&self) -> Result<Self::Tx> {
        self.start("BEGIN").await
    }
}

impl<A: Send> Transaction for OwnSession<A> {
    async fn commit(self) -> Result<()> {
        self.conn.commit().await.map_err(internal)
    }
}
