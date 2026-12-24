//! The ops use cases live in the new crates; this wires them to the code that has not moved.

use std::sync::Arc;
use std::time::Duration;

use application::ops::ports::{Adapters, Agent, Issue, Limits, Node};
use application::ops::{self, Ops};
use application::ports::Changes;
use domain::ops::{Cap, Card, Scope, Waiting, Whose};
use domain::{Error, Result};
use infrastructure::db::{Session, SqliteDatabase};
use infrastructure::ops::{Host, LocalCalendar};
use laravel::db::sqlx::{self, SqliteConnection};
use laravel::prelude::Router;
use serde_json::{Value, json};

use crate::{
    Daemon, goal, http,
    hub::{ActivityLog, Running},
    store,
    store::field,
};

pub use infrastructure::ops::metrics_changed;

pub struct Legacy;

impl Adapters for Legacy {
    type Db = SqliteDatabase<ActivityLog>;
    type Node = Running;
    type Calendar = LocalCalendar;
}

impl Node for Running {
    fn has_engine(&self, id: &str) -> bool {
        self.0.engine(id).is_ok()
    }
    fn start_goal(&self, goal: &str) {
        goal::spawn(self.0.clone(), goal.into());
    }
    fn settings_changed(&self) {
        self.0.invalidate_peers();
        self.notify();
        wake_waiting(self.0.clone());
    }
}

pub fn cases(daemon: Arc<Daemon>) -> Ops<Legacy> {
    Ops {
        db: SqliteDatabase {
            activity: ActivityLog,
        },
        node: Running(daemon),
        calendar: LocalCalendar,
    }
}

pub fn routes(route: &mut Router) {
    api::ops::routes::<Legacy>(route);
}

fn failed(_: http::Error) -> Error {
    Error::internal()
}

fn text(data: &Value, key: &str) -> String {
    field(data, key).into()
}

fn measured(agent: &Value) -> Agent {
    Agent {
        id: text(agent, "id"),
        name: text(agent, "name"),
        space_ids: agent["space_ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|id| id.as_str().map(Into::into))
            .collect(),
        engine_id: text(agent, "engine_id"),
    }
}

impl Host for ActivityLog {
    async fn cap(&self, db: &mut SqliteConnection, scope: Scope, id: &str) -> Result<Option<Cap>> {
        let owner = match store::get(db, scope.name(), id).await {
            Ok((owner, _)) => owner,
            Err(error) if error.1 == "not_found" => return Ok(None),
            Err(error) => return Err(failed(error)),
        };
        if owner["archived"] == true {
            return Ok(None);
        }
        let limit = api::ops::amount(&owner, "budget_monthly_usd");
        Ok(limit
            .ok()
            .flatten()
            .and_then(|limit| limit.micros())
            .map(|micros| Cap {
                name: text(&owner, "name"),
                micros,
            }))
    }

    async fn agent(&self, db: &mut SqliteConnection, id: &str) -> Result<Option<Agent>> {
        match store::get(db, "agent", id).await {
            Ok((agent, _)) => Ok(Some(measured(&agent))),
            Err(error) if error.1 == "not_found" => Ok(None),
            Err(error) => Err(failed(error)),
        }
    }

    async fn agents(&self, db: &mut SqliteConnection) -> Result<Vec<Agent>> {
        let agents = store::list(db, "agent", None).await.map_err(failed)?;
        Ok(agents.iter().map(measured).collect())
    }

    async fn issues(&self, db: &mut SqliteConnection, from: &str) -> Result<Vec<Issue>> {
        let rows = sqlx::query_as(
            "SELECT coalesce(json_extract(data,'$.agent_id'),''), coalesce(json_extract(data,'$.space_id'),''),
             coalesce(json_extract(data,'$.status'),''), json_extract(data,'$.updated_at')
             FROM entities WHERE kind='issue' AND json_extract(data,'$.updated_at')>=?",
        )
        .bind(from)
        .fetch_all(db)
        .await
        .map_err(|_| Error::internal())?;
        Ok(rows
            .into_iter()
            .map(|(agent_id, space_id, status, updated_at)| Issue {
                agent_id,
                space_id,
                status,
                updated_at,
            })
            .collect())
    }

    async fn goals_done(
        &self,
        db: &mut SqliteConnection,
        from: &str,
        space: Option<&str>,
    ) -> Result<i64> {
        sqlx::query_scalar(
            "SELECT count(*) FROM entities WHERE kind='goal' AND json_extract(data,'$.status')='done'
            AND json_extract(data,'$.closed_at')>=?1 AND (?2 IS NULL OR parent=?2)",
        )
        .bind(from)
        .bind(space)
        .fetch_one(db)
        .await
        .map_err(|_| Error::internal())
    }

    async fn can_start(&self, db: &mut SqliteConnection, waiting: &Waiting) -> Result<bool> {
        for (kind, id, status) in [
            ("goal", &waiting.goal_id, "running"),
            ("issue", &waiting.issue_id, "todo"),
        ] {
            match store::get(db, kind, id).await {
                Ok((found, _)) if found["status"] == status => {}
                Ok(_) => return Ok(false),
                Err(error) if error.1 == "not_found" => return Ok(false),
                Err(error) => return Err(failed(error)),
            }
        }
        Ok(true)
    }
}

/// The ops store inside a transaction of the old code.
fn within(db: &mut SqliteConnection) -> Session<&mut SqliteConnection, ActivityLog> {
    Session::within(db, ActivityLog)
}

pub async fn level(db: &mut SqliteConnection) -> Result<&'static str> {
    Ok(ops::default_level(&mut within(db)).await?.name())
}

pub async fn spend(
    db: &mut SqliteConnection,
    space: Option<&str>,
    agent: Option<&str>,
) -> Result<Value> {
    Ok(json!(
        ops::spend(&mut within(db), Whose { space, agent }).await?
    ))
}

fn turn_of<'a>(space: &'a str, agent: &'a str) -> Whose<'a> {
    Whose {
        space: Some(space),
        agent: Some(agent),
    }
}

pub async fn blocked(
    db: &mut SqliteConnection,
    space: &str,
    agent: &str,
    engine: &str,
) -> Result<Option<Card>> {
    ops::blocked(&mut within(db), turn_of(space, agent), engine).await
}

pub async fn headroom(db: &mut SqliteConnection, space: &str, agent: &str) -> Result<Option<i64>> {
    ops::headroom(&mut within(db), turn_of(space, agent)).await
}

pub async fn reconcile(
    db: &mut SqliteConnection,
    space: Option<&str>,
    agent: Option<&str>,
) -> Result<()> {
    ops::reconcile(&mut within(db), Whose { space, agent }).await
}

pub async fn queue(
    db: &mut SqliteConnection,
    goal: &Value,
    issue: &Value,
    agent: &Value,
) -> Result<()> {
    let waiting = Waiting {
        goal_id: text(goal, "id"),
        issue_id: text(issue, "id"),
        space_id: text(goal, "space_id"),
        agent_id: text(agent, "id"),
    };
    infrastructure::ops::wait(db, &waiting).await
}

pub async fn unqueue(db: &mut SqliteConnection, issue: &str) -> Result<()> {
    within(db).stop_waiting(issue).await
}

pub fn wake_waiting(daemon: Arc<Daemon>) {
    laravel::task::spawn(async move {
        if let Err(error) = cases(daemon).resume_waiting().await {
            eprintln!("budget queue: {error}");
        }
    });
}

const MAX_ROLLOVER_SLEEP: Duration = Duration::from_secs(3600);

/// Until a stored time, at least a second and at most an hour.
fn until(end: &str) -> Duration {
    chrono::DateTime::parse_from_rfc3339(end)
        .ok()
        .and_then(|end| (end.to_utc() - chrono::Utc::now()).to_std().ok())
        .unwrap_or_default()
        .clamp(Duration::from_secs(1), MAX_ROLLOVER_SLEEP)
}

pub fn start(daemon: Arc<Daemon>) {
    let ops = cases(daemon.clone());
    laravel::task::spawn(async move {
        loop {
            let delay = match ops.roll_over().await {
                Ok(end) => until(&end),
                Err(error) => {
                    eprintln!("budget rollover: {error}");
                    Duration::from_secs(30)
                }
            };
            tokio::time::sleep(delay).await;
        }
    });
    let ops = cases(daemon.clone());
    laravel::task::spawn(async move {
        let mut changed = daemon.changed.subscribe();
        loop {
            match ops.tick().await {
                Ok(None) => {
                    if changed.changed().await.is_err() {
                        return;
                    }
                }
                Ok(Some(delay)) => tokio::time::sleep(Duration::from_secs(delay)).await,
                Err(error) => {
                    eprintln!("metrics tick: {error}");
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use application::ops::ports::Ledger;

    use super::*;

    async fn add_run(
        db: &mut SqliteConnection,
        engine: &str,
        state: &str,
        cost: Value,
        tokens: i64,
    ) {
        let now = store::now();
        let run = json!({
            "id": store::id("run"),
            "space_id": "spc_1",
            "agent_id": "agt_1",
            "engine": engine,
            "state": state,
            "cost": cost,
            "usage": {"total_tokens": tokens},
            "created_at": now,
        });
        store::add(db, "run", "ses_1", &run).await.unwrap();
    }

    #[tokio::test]
    async fn token_limit_only_gates_known_unpriced_engines() {
        store::in_app(async || {
            let mut db = store::connection().await.unwrap();

            // Unknown engine with no ended runs is not gated, so a new priced engine can run.
            assert!(
                !within(&mut db)
                    .has_unpriced(Some("eng_codex"))
                    .await
                    .unwrap()
            );
            assert!(!within(&mut db).has_unpriced(None).await.unwrap());

            // Priced engine remains exempt even if a later run ends without usage_update (cost null).
            add_run(&mut db, "eng_codex", "ended", json!(0.25), 100).await;
            add_run(&mut db, "eng_codex", "ended", Value::Null, 50).await;
            assert!(
                !within(&mut db)
                    .has_unpriced(Some("eng_codex"))
                    .await
                    .unwrap()
            );
            assert!(!within(&mut db).has_unpriced(None).await.unwrap());

            // Engine that only reports null cost is gated and triggers workspace reconcile.
            add_run(&mut db, "eng_claude", "ended", Value::Null, 80).await;
            assert!(
                within(&mut db)
                    .has_unpriced(Some("eng_claude"))
                    .await
                    .unwrap()
            );
            assert!(within(&mut db).has_unpriced(None).await.unwrap());
            // Still does not gate a brand-new third engine.
            assert!(
                !within(&mut db)
                    .has_unpriced(Some("eng_gemini"))
                    .await
                    .unwrap()
            );
        })
        .await;
    }

    #[tokio::test]
    async fn unpriced_tokens_excludes_known_priced_engine_null_runs() {
        store::in_app(async || {
            let mut db = store::connection().await.unwrap();
            let period = within(&mut db).period().await.unwrap();
            add_run(&mut db, "eng_codex", "ended", json!(1.0), 100).await;
            add_run(&mut db, "eng_codex", "ended", Value::Null, 200).await;
            add_run(&mut db, "eng_claude", "ended", Value::Null, 75).await;
            let totals = within(&mut db)
                .totals(&period.month, Some(&period.end), Whose::default())
                .await
                .unwrap();
            assert_eq!(totals.tokens, 375);
            assert_eq!(totals.unpriced_tokens, 75);
        })
        .await;
    }
}
