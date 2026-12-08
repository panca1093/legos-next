use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{DateTime, Datelike, Duration, Local, NaiveDateTime, TimeZone, Timelike, Utc};
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::{
    Daemon, budget,
    http::{self, Error, Result, device::auth, snapshot},
    hub,
    store::{self, field},
};

macro_rules! run_at {
    () => {
        "coalesce(json_extract(data,'$.created_at'),json_extract(data,'$.started_at'))"
    };
}
macro_rules! run_tokens { () => { "coalesce(json_extract(data,'$.usage.total_tokens'),json_extract(data,'$.usage.totalTokens'),coalesce(json_extract(data,'$.usage.inputTokens'),0)+coalesce(json_extract(data,'$.usage.outputTokens'),0),0)" }; }
macro_rules! run_cost {
    () => {
        "CAST(round(CAST(json_extract(data,'$.cost') AS REAL) * 1000000) AS INTEGER)"
    };
}

pub fn routes(route: &mut Router) {
    route.get("/runs", runs);
    route.get("/runs/{id}", run);
    route.get("/agents/{id}/stats", agent_stats);
    route.get("/metrics/summary", summary);
    route.get("/metrics/agents", agents);
    route.get("/metrics/throughput", throughput);
}

pub struct Totals {
    pub cost_micros: Option<i64>,
    pub tokens: i64,
    pub unpriced_tokens: i64,
}

pub async fn totals(
    db: &mut SqliteConnection,
    start: &str,
    end: Option<&str>,
    space: Option<&str>,
    agent: Option<&str>,
) -> Result<Totals> {
    let (cost_micros,tokens,unpriced_tokens) = sqlx::query_as(concat!(
        "SELECT sum(",run_cost!(),") AS cost_micros,coalesce(sum(",run_tokens!(),"),0) AS tokens,
         coalesce(sum(CASE WHEN json_extract(data,'$.cost') IS NULL
           AND NOT EXISTS (
             SELECT 1 FROM entities p WHERE p.kind='run' AND json_extract(p.data,'$.state')='ended'
               AND json_extract(p.data,'$.engine')=json_extract(entities.data,'$.engine')
               AND json_type(p.data,'$.cost') IN ('integer','real')
           ) THEN ",run_tokens!()," END),0) AS unpriced_tokens
         FROM entities WHERE kind='run' AND ",run_at!()," >= ? AND (? IS NULL OR ",run_at!()," < ?)
         AND (? IS NULL OR json_extract(data,'$.space_id')=?) AND (? IS NULL OR json_extract(data,'$.agent_id')=?)"
    )).bind(start).bind(end).bind(end).bind(space).bind(space).bind(agent).bind(agent).fetch_one(db).await?;
    Ok(Totals {
        cost_micros,
        tokens,
        unpriced_tokens,
    })
}

pub struct LocalPeriod {
    pub day: String,
    pub month: String,
    pub end: String,
}

pub async fn local_period(db: &mut SqliteConnection) -> Result<LocalPeriod> {
    let (day, month, end): (String, String, String) = sqlx::query_as(
        "SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now','localtime','start of day','utc'),
         strftime('%Y-%m-%dT%H:%M:%fZ','now','localtime','start of month','utc'),
         strftime('%Y-%m-%dT%H:%M:%fZ','now','localtime','start of month','+1 month','utc')",
    )
    .fetch_one(&mut *db)
    .await?;
    Ok(LocalPeriod { day, month, end })
}

pub async fn spend(
    db: &mut SqliteConnection,
    space: Option<&str>,
    agent: Option<&str>,
) -> Result<Value> {
    let LocalPeriod { day, month, end } = local_period(db).await?;
    let day = totals(db, &day, None, space, agent).await?;
    let month_total = totals(db, &month, Some(&end), space, agent).await?;
    Ok(
        json!({"today":{"cost":day.cost_micros.map(budget::dollars),"tokens":day.tokens,"unpriced_tokens":day.unpriced_tokens},
        "month":{"cost":month_total.cost_micros.map(budget::dollars),"tokens":month_total.tokens,"unpriced_tokens":month_total.unpriced_tokens,"starts_at":month,"resets_at":end}}),
    )
}

pub fn usage(raw: &Value) -> Value {
    if !raw.is_object() {
        return Value::Null;
    }
    let input = raw["inputTokens"].as_i64();
    let output = raw["outputTokens"].as_i64();
    let total = raw["totalTokens"].as_i64().or_else(|| {
        (input.is_some() || output.is_some())
            .then(|| input.unwrap_or(0).saturating_add(output.unwrap_or(0)))
    });
    json!({"input_tokens":input,"output_tokens":output,"total_tokens":total})
}

pub fn run_view(mut row: Value) -> Value {
    if row["created_at"].is_null() {
        row["created_at"] = row["started_at"].clone();
    }
    if !row["usage"].is_null() && row["usage"].get("total_tokens").is_none() {
        row["usage"] = usage(&row["usage"]);
    }
    row
}

async fn runs(req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let (_, limit, _) = http::page(&req)?;
    let space = http::query(&req, "space_id");
    let agent = http::query(&req, "agent_id");
    let issue = http::query(&req, "issue_id");
    let session = http::query(&req, "session_id");
    let start = timestamp(&req, "from")?;
    let end = timestamp(&req, "until")?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let rows: Vec<String> = sqlx::query_scalar(concat!(
        "SELECT data FROM entities WHERE kind='run' AND (? IS NULL OR json_extract(data,'$.space_id')=?)
         AND (? IS NULL OR json_extract(data,'$.agent_id')=?) AND (? IS NULL OR json_extract(data,'$.issue_id')=?)
         AND (? IS NULL OR json_extract(data,'$.session_id')=?)
         AND (? IS NULL OR ",run_at!()," >= ?) AND (? IS NULL OR ",run_at!()," < ?)
         ORDER BY ",run_at!()," DESC,id DESC LIMIT ?"
    )).bind(&space).bind(&space).bind(&agent).bind(&agent).bind(&issue).bind(&issue).bind(&session).bind(&session)
        .bind(&start).bind(&start).bind(&end).bind(&end).bind(limit).fetch_all(&mut *tx).await?;
    let rows = rows
        .iter()
        .map(|row| store::parse(row).map(run_view))
        .collect::<Result<_>>()?;
    Ok(snapshot(
        store::items(rows),
        store::head(&mut tx).await?,
        None,
    ))
}

async fn run(Params(id): Params<String>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let (row, _) = store::get(&mut db, "run", &id).await?;
    Ok(snapshot(run_view(row), store::head(&mut db).await?, None))
}

fn stamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn timestamp(req: &Request, key: &str) -> Result<Option<String>> {
    http::query(req, key)
        .map(|value| {
            DateTime::parse_from_rfc3339(&value)
                .map(|at| stamp(at.to_utc()))
                .map_err(|_| Error::invalid(format!("{key} must be an RFC3339 timestamp")))
        })
        .transpose()
}

fn since(req: &Request, default: &str) -> Result<DateTime<Utc>> {
    let range = http::query(req, "range");
    let hours = match range.as_deref().unwrap_or(default) {
        "1h" => 1,
        "24h" => 24,
        "7d" => 24 * 7,
        "30d" => 24 * 30,
        "90d" => 24 * 90,
        _ => return Err(Error::invalid("Invalid range")),
    };
    Ok(Utc::now() - Duration::hours(hours))
}

struct Sample {
    at: String,
    agent: String,
    tokens: i64,
    cost: Option<i64>,
    elapsed: Option<i64>,
    ttft: Option<i64>,
    wait: Option<i64>,
    failed: bool,
}

async fn samples(
    db: &mut SqliteConnection,
    start: &str,
    space: Option<&str>,
    agent: Option<&str>,
) -> Result<Vec<Sample>> {
    let rows = sqlx::query_as(concat!(
        "SELECT ",run_at!()," AS at,json_extract(data,'$.agent_id') AS agent,",run_tokens!()," AS tokens,",run_cost!()," AS cost,
         json_extract(data,'$.elapsed_ms') AS elapsed,json_extract(data,'$.ttft_ms') AS ttft,
         json_extract(data,'$.permission_wait_ms') AS wait,
         coalesce(json_extract(data,'$.state')='failed' OR json_extract(data,'$.stop_reason')='error',0) AS failed
         FROM entities WHERE kind='run' AND ",run_at!()," >= ? AND (? IS NULL OR json_extract(data,'$.space_id')=?)
         AND (? IS NULL OR json_extract(data,'$.agent_id')=?)"
    )).bind(start).bind(space).bind(space).bind(agent).bind(agent).fetch_all(db).await?;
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

fn percentile(values: impl Iterator<Item = i64>, pct: usize) -> Option<i64> {
    let mut values = values.collect::<Vec<_>>();
    values.sort_unstable();
    values
        .get((values.len() * pct).div_ceil(100).saturating_sub(1))
        .copied()
}

fn p95(values: impl Iterator<Item = i64>) -> Option<i64> {
    percentile(values, 95)
}

async fn agent_stats(Params(id): Params<String>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let start = stamp(Utc::now() - Duration::days(7));
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    store::get(&mut tx, "agent", &id).await?;
    let runs = samples(&mut tx, &start, None, Some(&id)).await?;
    let issues = store::list(&mut tx, "issue", None)
        .await?
        .into_iter()
        .filter(|i| i["agent_id"] == id && field(i, "updated_at") >= start.as_str())
        .collect::<Vec<_>>();
    let done = issues.iter().filter(|i| i["status"] == "done").count();
    let ended = done + issues.iter().filter(|i| i["status"] == "blocked").count();
    let success = (ended > 0).then(|| done as f64 / ended as f64);
    let data = json!({
        "window_days": 7,
        "issues": issues.len(),
        "success_rate": success,
        "ttft_p50_ms": percentile(runs.iter().filter_map(|r| r.ttft), 50),
        "ttft_p95_ms": p95(runs.iter().filter_map(|r| r.ttft)),
        "turn_p95_ms": p95(runs.iter().filter_map(|r| r.elapsed)),
        "waited_on_you_p95_ms": p95(runs.iter().filter_map(|r| r.wait.filter(|n| *n > 0))),
        "waited_ms": runs.iter().filter_map(|r| r.wait).sum::<i64>(),
        "errors": runs.iter().filter(|r| r.failed).count(),
    });
    Ok(snapshot(data, store::head(&mut tx).await?, None))
}

async fn summary(req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let start = stamp(since(&req, "90d")?);
    let space = http::query(&req, "space_id");
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let samples = samples(&mut tx, &start, space.as_deref(), None).await?;
    let spend = spend(&mut tx, space.as_deref(), None).await?;
    let goals: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM entities WHERE kind='goal' AND json_extract(data,'$.status')='done'
        AND json_extract(data,'$.closed_at')>=? AND (? IS NULL OR parent=?)",
    )
    .bind(&start)
    .bind(&space)
    .bind(&space)
    .fetch_one(&mut *tx)
    .await?;
    let data = json!({"from":start,"goals_done":goals,"ttft_p95_ms":p95(samples.iter().filter_map(|r|r.ttft)),
        "waited_p95_ms":p95(samples.iter().filter_map(|r|r.wait.filter(|n|*n>0))),"fanout_p95_ms":null,
        "tokens":samples.iter().map(|r|r.tokens).sum::<i64>(),"cost":budget::dollars(samples.iter().filter_map(|r|r.cost).sum::<i64>()),
        "runs":samples.len(),"tokens_today":spend["today"]["tokens"],"spend":spend});
    Ok(snapshot(data, store::head(&mut tx).await?, None))
}

async fn agents(req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let start = stamp(since(&req, "7d")?);
    let space = http::query(&req, "space_id");
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let samples = samples(&mut tx, &start, space.as_deref(), None).await?;
    let issues = store::list(&mut tx, "issue", None).await?;
    let mut items = Vec::new();
    for agent in store::list(&mut tx, "agent", None).await? {
        if let Some(space) = space.as_deref()
            && !agent["space_ids"]
                .as_array()
                .is_some_and(|ids| ids.iter().any(|id| id == space))
        {
            continue;
        }
        let id = field(&agent, "id");
        let runs = samples.iter().filter(|r| r.agent == id).collect::<Vec<_>>();
        let errors = runs.iter().filter(|r| r.failed).count();
        let issues = issues
            .iter()
            .filter(|i| {
                i["agent_id"] == id
                    && space.as_deref().is_none_or(|s| i["space_id"] == s)
                    && field(i, "updated_at") >= start.as_str()
            })
            .collect::<Vec<_>>();
        let done = issues.iter().filter(|i| i["status"] == "done").count();
        let ended = done + issues.iter().filter(|i| i["status"] == "blocked").count();
        let success = (ended > 0).then(|| done as f64 / ended as f64);
        items.push(json!({"agent_id":id,"name":agent["name"],"issues":issues.len(),"success":success,
            "runs":runs.len(),"turn_p95_ms":p95(runs.iter().filter_map(|r|r.elapsed)),
            "waited_ms":runs.iter().filter_map(|r|r.wait).sum::<i64>(),"errors":errors,
            "health":if runs.is_empty() {"idle"} else if errors*4>runs.len() {"degraded"} else {"ok"}}));
    }
    Ok(snapshot(
        store::items(items),
        store::head(&mut tx).await?,
        None,
    ))
}

#[derive(Clone, Copy)]
enum Bucket {
    Hour,
    Day,
    Month,
}

impl Bucket {
    fn at(self, local: DateTime<Local>) -> (NaiveDateTime, DateTime<Local>) {
        let date = local.date_naive();
        let wall = match self {
            Self::Hour => date.and_hms_opt(local.hour(), 0, 0).unwrap(),
            Self::Day => date.and_hms_opt(0, 0, 0).unwrap(),
            Self::Month => date.with_day(1).unwrap().and_hms_opt(0, 0, 0).unwrap(),
        };
        let possible = Local.from_local_datetime(&wall);
        let start = [possible.earliest(), possible.latest()]
            .into_iter()
            .flatten()
            .find(|boundary| boundary.offset() == local.offset())
            .or_else(|| possible.earliest())
            .unwrap_or(local);
        (wall, start)
    }
    fn next(self, wall: NaiveDateTime) -> NaiveDateTime {
        match self {
            Self::Hour => wall + Duration::hours(1),
            Self::Day => wall + Duration::days(1),
            Self::Month => wall.checked_add_months(chrono::Months::new(1)).unwrap(),
        }
    }
}

async fn throughput(req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let start = since(&req, "7d")?;
    let mode = match http::query(&req, "bucket").as_deref().unwrap_or("day") {
        "hour" => Bucket::Hour,
        "day" => Bucket::Day,
        "month" => Bucket::Month,
        _ => return Err(Error::invalid("Invalid bucket")),
    };
    let space = http::query(&req, "space_id");
    let agent = http::query(&req, "agent_id");
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let mut buckets = BTreeMap::<_, (usize, i64, Option<i64>, usize)>::new();
    let mut wall = mode.at(start.with_timezone(&Local)).0;
    let today = mode.at(Local::now()).0;
    while wall <= today {
        let possible = Local.from_local_datetime(&wall);
        for at in [possible.earliest(), possible.latest()]
            .into_iter()
            .flatten()
        {
            buckets.entry(at).or_default();
        }
        wall = mode.next(wall);
    }
    for row in samples(&mut tx, &stamp(start), space.as_deref(), agent.as_deref()).await? {
        let at = DateTime::parse_from_rfc3339(&row.at).map_err(|_| Error::internal())?;
        let total = buckets
            .entry(mode.at(at.with_timezone(&Local)).1)
            .or_default();
        total.0 += 1;
        total.1 += row.tokens;
        if let Some(cost) = row.cost {
            total.2 = Some(total.2.unwrap_or(0) + cost);
        }
    }
    let completed: Vec<String> = sqlx::query_scalar(
        "SELECT json_extract(data,'$.updated_at') FROM entities WHERE kind='issue' AND json_extract(data,'$.status')='done'
         AND json_extract(data,'$.updated_at')>=? AND (? IS NULL OR json_extract(data,'$.space_id')=?)
         AND (? IS NULL OR json_extract(data,'$.agent_id')=?)"
    ).bind(stamp(start)).bind(&space).bind(&space).bind(&agent).bind(&agent).fetch_all(&mut *tx).await?;
    for at in completed {
        let at = DateTime::parse_from_rfc3339(&at).map_err(|_| Error::internal())?;
        buckets
            .entry(mode.at(at.with_timezone(&Local)).1)
            .or_default()
            .3 += 1;
    }
    let items: Vec<_> = buckets.into_iter().map(|(at,(runs,tokens,cost,issues_done))|
        json!({"at":at.to_rfc3339(),"runs":runs,"tokens":tokens,"cost":cost.map(budget::dollars),"issues_done":issues_done})).collect();
    Ok(snapshot(
        json!({"from":stamp(start),"items":items}),
        store::head(&mut tx).await?,
        None,
    ))
}

pub async fn dirty(db: &mut SqliteConnection) -> Result<()> {
    sqlx::query("INSERT OR IGNORE INTO settings VALUES ('metrics_pending','true')")
        .execute(db)
        .await?;
    Ok(())
}

pub fn start(daemon: Arc<Daemon>) {
    laravel::task::spawn(async move {
        let mut changed = daemon.changed.subscribe();
        loop {
            match flush(&daemon).await {
                Ok(None) => {
                    if changed.changed().await.is_err() {
                        return;
                    }
                }
                Ok(Some(delay)) => tokio::time::sleep(std::time::Duration::from_secs(delay)).await,
                Err(error) => {
                    eprintln!("metrics tick: {error}");
                    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                }
            }
        }
    });
}

async fn flush(daemon: &Daemon) -> Result<Option<u64>> {
    let mut db = store::connection().await?;
    let pending = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM settings WHERE key='metrics_pending')",
    )
    .fetch_one(&mut *db)
    .await?;
    if !pending {
        return Ok(None);
    }
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let delay: i64 = sqlx::query_scalar(
        "SELECT coalesce(max(at)+5-unixepoch(),0) FROM events WHERE topic='node' AND type='metrics.tick'"
    ).fetch_one(&mut *tx).await?;
    if delay > 0 {
        return Ok(Some(delay as u64));
    }
    sqlx::query("DELETE FROM settings WHERE key='metrics_pending'")
        .execute(&mut *tx)
        .await?;
    hub::emit(&mut tx, "node", "metrics.tick", &json!({})).await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(None)
}
