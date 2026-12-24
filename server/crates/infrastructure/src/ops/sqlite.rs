//! The ops interfaces on one SQLite connection.

use std::future::Future;
use std::ops::DerefMut;

use application::ops::ports::{ActivityFilter, Agent, Issue, Ledger, Limits, Neighbours};
use domain::Result;
use domain::ops::{
    Cap, Card, Entry, Event, Period, Sample, Scope, Settings, Totals, Waiting, Whose,
};
use laravel::db::sqlx::{self, SqliteConnection};
use serde_json::{Value, json};

use super::record::{self, CardRecord, SettingsRecord, WORKSPACE};
use crate::db::{Session, internal, over};
use crate::events::Stored;

/// What the old code still answers for ops, inside the same transaction.
pub trait Host: Send + Sync {
    fn cap(
        &self,
        db: &mut SqliteConnection,
        scope: Scope,
        id: &str,
    ) -> impl Future<Output = Result<Option<Cap>>> + Send;
    fn agents(&self, db: &mut SqliteConnection) -> impl Future<Output = Result<Vec<Agent>>> + Send;
    fn issues(
        &self,
        db: &mut SqliteConnection,
        from: &str,
    ) -> impl Future<Output = Result<Vec<Issue>>> + Send;
    fn goals_done(
        &self,
        db: &mut SqliteConnection,
        from: &str,
        space: Option<&str>,
    ) -> impl Future<Output = Result<i64>> + Send;
    fn can_start(
        &self,
        db: &mut SqliteConnection,
        waiting: &Waiting,
    ) -> impl Future<Output = Result<bool>> + Send;
}

impl<C, A> Neighbours for Session<C, A>
where
    C: DerefMut<Target = SqliteConnection> + Send,
    A: Host,
{
    async fn cap(&mut self, scope: Scope, id: &str) -> Result<Option<Cap>> {
        self.activity.cap(&mut self.conn, scope, id).await
    }
    async fn agents(&mut self) -> Result<Vec<Agent>> {
        self.activity.agents(&mut self.conn).await
    }
    async fn issues(&mut self, from: &str) -> Result<Vec<Issue>> {
        self.activity.issues(&mut self.conn, from).await
    }
    async fn goals_done(&mut self, from: &str, space: Option<&str>) -> Result<i64> {
        self.activity.goals_done(&mut self.conn, from, space).await
    }
    async fn can_start(&mut self, waiting: &Waiting) -> Result<bool> {
        self.activity.can_start(&mut self.conn, waiting).await
    }
}

macro_rules! run_at {
    () => {
        "coalesce(json_extract(data,'$.created_at'),json_extract(data,'$.started_at'))"
    };
}
macro_rules! run_tokens {
    () => {
        "coalesce(json_extract(data,'$.usage.total_tokens'),json_extract(data,'$.usage.totalTokens'),\
         coalesce(json_extract(data,'$.usage.inputTokens'),0)+coalesce(json_extract(data,'$.usage.outputTokens'),0),0)"
    };
}
macro_rules! run_cost {
    () => {
        "CAST(round(CAST(json_extract(data,'$.cost') AS REAL) * 1000000) AS INTEGER)"
    };
}

type ActivityRow = (
    i64,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
);

impl<C, A> Ledger for Session<C, A>
where
    C: DerefMut<Target = SqliteConnection> + Send,
    A: Send,
{
    async fn period(&mut self) -> Result<Period> {
        let (day, month, end) = sqlx::query_as(
            "SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now','localtime','start of day','utc'),
             strftime('%Y-%m-%dT%H:%M:%fZ','now','localtime','start of month','utc'),
             strftime('%Y-%m-%dT%H:%M:%fZ','now','localtime','start of month','+1 month','utc')",
        )
        .fetch_one(self.conn())
        .await
        .map_err(internal)?;
        Ok(Period { day, month, end })
    }

    async fn totals(
        &mut self,
        from: &str,
        until: Option<&str>,
        whose: Whose<'_>,
    ) -> Result<Totals> {
        let (cost_micros, tokens, unpriced_tokens) = sqlx::query_as(concat!(
            "SELECT sum(", run_cost!(), "), coalesce(sum(", run_tokens!(), "),0),
             coalesce(sum(CASE WHEN json_extract(data,'$.cost') IS NULL
               AND NOT EXISTS (
                 SELECT 1 FROM entities p WHERE p.kind='run' AND json_extract(p.data,'$.state')='ended'
                   AND json_extract(p.data,'$.engine')=json_extract(entities.data,'$.engine')
                   AND json_type(p.data,'$.cost') IN ('integer','real')
               ) THEN ", run_tokens!(), " END),0)
             FROM entities WHERE kind='run' AND ", run_at!(), " >= ?1 AND (?2 IS NULL OR ", run_at!(), " < ?2)
             AND (?3 IS NULL OR json_extract(data,'$.space_id')=?3) AND (?4 IS NULL OR json_extract(data,'$.agent_id')=?4)"
        ))
        .bind(from)
        .bind(until)
        .bind(whose.space)
        .bind(whose.agent)
        .fetch_one(self.conn())
        .await
        .map_err(internal)?;
        Ok(Totals {
            cost_micros,
            tokens,
            unpriced_tokens,
        })
    }

    async fn has_unpriced(&mut self, engine: Option<&str>) -> Result<bool> {
        sqlx::query_scalar(
            "SELECT EXISTS(
                SELECT 1 FROM entities r
                WHERE r.kind='run' AND json_extract(r.data,'$.state')='ended'
                  AND (?1 IS NULL OR json_extract(r.data,'$.engine')=?1)
                  AND (json_type(r.data,'$.cost') NOT IN ('integer','real') OR json_type(r.data,'$.cost') IS NULL)
                  AND NOT EXISTS (
                    SELECT 1 FROM entities p
                    WHERE p.kind='run' AND json_extract(p.data,'$.state')='ended'
                      AND json_extract(p.data,'$.engine')=json_extract(r.data,'$.engine')
                      AND json_type(p.data,'$.cost') IN ('integer','real')
                  )
            )",
        )
        .bind(engine)
        .fetch_one(self.conn())
        .await
        .map_err(internal)
    }

    async fn samples(&mut self, from: &str, whose: Whose<'_>) -> Result<Vec<Sample>> {
        let rows = sqlx::query_as(concat!(
            "SELECT ", run_at!(), " AS at, json_extract(data,'$.agent_id') AS agent, ", run_tokens!(), " AS tokens, ", run_cost!(), " AS cost,
             json_extract(data,'$.elapsed_ms') AS elapsed, json_extract(data,'$.ttft_ms') AS ttft,
             json_extract(data,'$.permission_wait_ms') AS wait,
             coalesce(json_extract(data,'$.state')='failed' OR json_extract(data,'$.stop_reason')='error',0) AS failed
             FROM entities WHERE kind='run' AND ", run_at!(), " >= ?1 AND (?2 IS NULL OR json_extract(data,'$.space_id')=?2)
             AND (?3 IS NULL OR json_extract(data,'$.agent_id')=?3)"
        ))
        .bind(from)
        .bind(whose.space)
        .bind(whose.agent)
        .fetch_all(self.conn())
        .await
        .map_err(internal)?;
        Ok(rows
            .into_iter()
            .map(
                |(at, agent, tokens, cost, elapsed, ttft, wait, failed)| Sample {
                    at,
                    agent,
                    tokens,
                    cost,
                    elapsed,
                    ttft,
                    wait,
                    failed,
                },
            )
            .collect())
    }

    async fn activity(&mut self, filter: &ActivityFilter) -> Result<Vec<Entry>> {
        let mut rows: Vec<ActivityRow> = sqlx::query_as(
            "SELECT seq,id,space_id,actor,action,entity,entity_id,at,data FROM activity WHERE seq>?1
             AND (?2 IS NULL OR space_id=?2) AND (?3 IS NULL OR actor=?3) AND (?4 IS NULL OR entity=?4)
             AND (?5 IS NULL OR entity_id=?5) AND (?6 IS NULL OR action=?6)
             AND (?7 IS NULL OR json_extract(data,'$.to')=?7)
             AND (?8 IS NULL OR at>=?8) AND (?9 IS NULL OR at<?9)
             ORDER BY CASE WHEN ?10 THEN -seq ELSE seq END LIMIT ?11",
        )
        .bind(filter.after_seq)
        .bind(&filter.space_id)
        .bind(&filter.actor)
        .bind(&filter.entity)
        .bind(&filter.entity_id)
        .bind(&filter.action)
        .bind(&filter.to)
        .bind(&filter.from)
        .bind(&filter.until)
        .bind(filter.latest)
        .bind(filter.limit)
        .fetch_all(self.conn())
        .await
        .map_err(internal)?;
        rows.sort_unstable_by_key(|row| row.0);
        Ok(rows
            .into_iter()
            .map(
                |(seq, id, space_id, actor, action, entity, entity_id, at, data)| Entry {
                    seq,
                    id,
                    space_id,
                    actor,
                    action,
                    entity,
                    entity_id,
                    at,
                    data,
                },
            )
            .collect())
    }

    async fn metrics_changed(&mut self) -> Result<bool> {
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM settings WHERE key='metrics_pending')")
            .fetch_one(self.conn())
            .await
            .map_err(internal)
    }

    async fn tick_delay(&mut self) -> Result<i64> {
        sqlx::query_scalar("SELECT coalesce(max(at)+5-unixepoch(),0) FROM events WHERE topic='node' AND type='metrics.tick'")
            .fetch_one(self.conn())
            .await
            .map_err(internal)
    }

    async fn clear_metrics_changed(&mut self) -> Result<()> {
        sqlx::query("DELETE FROM settings WHERE key='metrics_pending'")
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(())
    }
}

/// Adds a record, or writes it over the stored one and raises its version.
async fn put(
    db: &mut SqliteConnection,
    kind: &str,
    id: &str,
    record: &(impl serde::Serialize + Sync),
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
        "INSERT INTO entities(id, kind, parent, data) VALUES (?1, ?2, '', ?3)"
    };
    sqlx::query(sql)
        .bind(id)
        .bind(kind)
        .bind(over(record, stored.as_deref())?)
        .execute(db)
        .await
        .map_err(internal)?;
    Ok(())
}

async fn all(db: &mut SqliteConnection, kind: &str) -> Result<Vec<String>> {
    sqlx::query_scalar("SELECT data FROM entities WHERE kind = ? ORDER BY id")
        .bind(kind)
        .fetch_all(db)
        .await
        .map_err(internal)
}

impl<C, A> Limits for Session<C, A>
where
    C: DerefMut<Target = SqliteConnection> + Send,
    A: Send,
{
    async fn settings(&mut self) -> Result<(Settings, i64)> {
        let row: Option<(String, i64)> = sqlx::query_as(
            "SELECT data, version FROM entities WHERE kind = 'workspace_settings' AND id = ?",
        )
        .bind(WORKSPACE)
        .fetch_optional(self.conn())
        .await
        .map_err(internal)?;
        match row {
            Some((data, version)) => Ok((record::settings(&data)?, version)),
            None => Ok((Settings::default(), 0)),
        }
    }

    async fn save_settings(&mut self, settings: &Settings) -> Result<()> {
        let record = SettingsRecord::from(settings);
        put(self.conn(), "workspace_settings", WORKSPACE, &record).await
    }

    async fn cards(&mut self) -> Result<Vec<Card>> {
        // A card this version cannot read must not stop every turn; a reached limit writes it anew.
        Ok(all(self.conn(), "budget")
            .await?
            .iter()
            .filter_map(|data| {
                record::card(data)
                    .inspect_err(|_| eprintln!("budget: an unreadable card was left out"))
                    .ok()
            })
            .collect())
    }

    async fn save_card(&mut self, card: &Card) -> Result<()> {
        put(self.conn(), "budget", &card.id, &CardRecord::from(card)).await
    }

    async fn waiting(&mut self) -> Result<Vec<Waiting>> {
        all(self.conn(), "budget_wait")
            .await?
            .iter()
            .map(|data| serde_json::from_str(data).map_err(internal))
            .collect()
    }

    async fn stop_waiting(&mut self, issue: &str) -> Result<()> {
        sqlx::query("DELETE FROM entities WHERE kind='budget_wait' AND id=?")
            .bind(format!("bw_{issue}"))
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(())
    }
}

/// Remembers an issue that waits for budget; once is enough.
pub async fn wait(db: &mut SqliteConnection, waiting: &Waiting) -> Result<()> {
    let id = format!("bw_{}", waiting.issue_id);
    let mut data = json!(waiting);
    data["id"] = json!(id);
    sqlx::query(
        "INSERT OR IGNORE INTO entities (id,kind,parent,data) VALUES (?,'budget_wait',?,?)",
    )
    .bind(id)
    .bind(&waiting.goal_id)
    .bind(data.to_string())
    .execute(db)
    .await
    .map_err(internal)?;
    Ok(())
}

impl Stored for Event {
    fn topic(&self) -> String {
        match self {
            Self::Budget { topic, .. } => (*topic).into(),
            Self::SettingsChanged(_) | Self::MetricsTick => "node".into(),
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::SettingsChanged(_) => "workspace.settings_changed",
            Self::Budget { name, .. } => name,
            Self::MetricsTick => "metrics.tick",
        }
    }

    fn payload(&self) -> Value {
        match self {
            Self::SettingsChanged(settings) => json!(SettingsRecord::from(settings)),
            Self::Budget { card, .. } => json!(CardRecord::from(card)),
            Self::MetricsTick => json!({}),
        }
    }
}
