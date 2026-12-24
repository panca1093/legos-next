//! One row per agent turn, as `turn.rs` writes it.

use laravel::db::sqlx::{self, Connection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::{
    http::{self, Result, snapshot},
    store,
};

macro_rules! run_at {
    () => {
        "coalesce(json_extract(data,'$.created_at'),json_extract(data,'$.started_at'))"
    };
}

pub fn routes(route: &mut Router) {
    route.get("/runs", runs);
    route.get("/runs/{id}", run);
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
    let (_, limit, _) = http::page(&req)?;
    let space = http::query(&req, "space_id");
    let agent = http::query(&req, "agent_id");
    let issue = http::query(&req, "issue_id");
    let session = http::query(&req, "session_id");
    let start = http::timestamp(&req, "from")?;
    let end = http::timestamp(&req, "until")?;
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

async fn run(Params(id): Params<String>, _req: Request) -> Result<Response> {
    let mut db = store::connection().await?;
    let (row, _) = store::get(&mut db, "run", &id).await?;
    Ok(snapshot(run_view(row), store::head(&mut db).await?, None))
}
