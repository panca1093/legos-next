use std::ops::DerefMut;

use application::ports::{Database, Transaction};
use domain::{Error, Result};
use laravel::db::{self, sqlx};
use sqlx::pool::PoolConnection;
use sqlx::{Sqlite, SqliteConnection};

pub async fn connection() -> Result<PoolConnection<Sqlite>> {
    let pool = db::default_connection_for::<Sqlite>().map_err(internal)?;
    pool.acquire().await.map_err(internal)
}

pub(crate) fn internal<E>(_: E) -> Error {
    Error::internal()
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

pub struct SqliteDatabase<A> {
    pub activity: A,
}

pub type OwnSession<A> = Session<sqlx::Transaction<'static, Sqlite>, A>;

impl<A: Clone + Send + Sync + 'static> Database for SqliteDatabase<A> {
    type Tx = OwnSession<A>;

    async fn begin(&self) -> Result<Self::Tx> {
        let pool = db::default_connection_for::<Sqlite>()
            .map_err(internal)?
            .native_pool()
            .await
            .map_err(internal)?;
        let conn = pool.begin_with("BEGIN IMMEDIATE").await.map_err(internal)?;
        Ok(Session {
            conn,
            activity: self.activity.clone(),
        })
    }
}

impl<A: Send> Transaction for OwnSession<A> {
    async fn commit(self) -> Result<()> {
        self.conn.commit().await.map_err(internal)
    }
}
