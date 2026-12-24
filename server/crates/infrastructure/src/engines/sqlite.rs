//! What tests of engines found, on one SQLite connection.

use std::ops::DerefMut;

use application::engines::ports::Probes;
use domain::Result;
use domain::engines::{Engine, Event, Probe};
use laravel::db::sqlx::{self, SqliteConnection};
use serde_json::{Value, json};

use super::acp::probe_key;
use crate::db::{Session, internal};
use crate::events::Stored;

/// Stores the result of a test, in place of the last one.
pub async fn save_probe(db: &mut SqliteConnection, engine: &Engine, result: &Value) -> Result<()> {
    sqlx::query("INSERT OR REPLACE INTO engine_probes VALUES (?,?)")
        .bind(probe_key(engine))
        .bind(result.to_string())
        .execute(db)
        .await
        .map_err(internal)?;
    Ok(())
}

impl<C, A> Probes for Session<C, A>
where
    C: DerefMut<Target = SqliteConnection> + Send,
    A: Send,
{
    async fn probe(&mut self, engine: &Engine) -> Result<(Probe, i64)> {
        let row: Option<(i64, String)> =
            sqlx::query_as("SELECT rowid, result FROM engine_probes WHERE engine_id = ?")
                .bind(probe_key(engine))
                .fetch_optional(self.conn())
                .await
                .map_err(internal)?;
        let Some((version, result)) = row else {
            return Ok((Probe::default(), 0));
        };
        let result: Value = serde_json::from_str(&result).map_err(internal)?;
        let probe = Probe {
            ok: result["ok"].as_bool(),
            detail: result["detail"].as_str().map(Into::into),
            mcp_http: result["mcp_http"].as_bool(),
            load_session: result["agent_capabilities"]["loadSession"].as_bool(),
        };
        Ok((probe, version))
    }
}

impl Stored for Event {
    fn topic(&self) -> String {
        "node".into()
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::Prepare { .. } => "engine.prepare",
            Self::SignIn(_) => "engine.login",
            Self::Usage(_) => "usage.updated",
        }
    }

    fn payload(&self) -> Value {
        match self {
            Self::Prepare {
                engine_id,
                prepared,
            } => json!({"engine_id":engine_id,"state":prepared.state,"cause":prepared.cause}),
            Self::SignIn(step) => json!(step),
            Self::Usage(item) => json!(item),
        }
    }
}
