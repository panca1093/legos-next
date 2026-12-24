use std::sync::Arc;
use std::time::Duration;

use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::{
    Daemon, goal,
    http::{self, Error, Result, device::auth, snapshot},
    hub, observability as obs,
    store::{self, field},
};

const WORKSPACE: &str = "workspace";

pub fn routes(route: &mut Router) {
    route.get("/workspace/settings", get_settings);
    route.patch("/workspace/settings", patch_settings);
}

async fn settings(db: &mut SqliteConnection) -> Result<(Value, i64)> {
    let row: Option<(String, i64)> = sqlx::query_as(
        "SELECT data,version FROM entities WHERE kind='workspace_settings' AND id=?",
    )
    .bind(WORKSPACE)
    .fetch_optional(db)
    .await?;
    match row {
        Some((data, version)) => Ok((store::parse(&data)?, version)),
        None => Ok((
            json!({"id":WORKSPACE,"monthly_spend_limit_usd":null,"token_budget":null,
            "default_policy":"accept-edits","auto_memory":true,"auto_clean_worktrees":false}),
            0,
        )),
    }
}

async fn settings_view(db: &mut SqliteConnection) -> Result<Response> {
    let (mut data, version) = settings(db).await?;
    data.as_object_mut()
        .ok_or_else(Error::internal)?
        .remove("id");
    data["spend"] = obs::spend(db, None, None).await?;
    data["default_policy"] = json!(policy_level(&data));
    Ok(snapshot(data, store::head(db).await?, Some(version)))
}

pub fn policy_level(data: &Value) -> &'static str {
    match field(data, "default_policy") {
        "plan" | "read-only" => "plan",
        "full-access" => "full-access",
        _ => "accept-edits",
    }
}

pub async fn level(db: &mut SqliteConnection) -> Result<&'static str> {
    let (data, _) = settings(db).await?;
    Ok(policy_level(&data))
}

async fn get_settings(req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    settings_view(&mut tx).await
}

pub fn validate_usd(data: &Value, field: &str) -> Result<()> {
    let value = &data[field];
    if value.is_null() || usd(value).is_some() {
        return Ok(());
    }
    Err(Error::invalid(format!(
        "{field} must be a non-negative USD amount or null"
    )))
}

pub fn usd(value: &Value) -> Option<i64> {
    value
        .as_f64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|n| n.is_finite() && *n >= 0.0 && *n < i64::MAX as f64 / 1_000_000.0)
        .map(|n| (n * 1_000_000.0).round() as i64)
}

async fn patch_settings(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let input = http::body(&req)?;
    validate_usd(&input, "monthly_spend_limit_usd")?;
    if !input["token_budget"].is_null() && input["token_budget"].as_i64().is_none_or(|n| n < 0) {
        return Err(Error::invalid(
            "token_budget must be a non-negative integer or null",
        ));
    }
    if let Some(policy) = input.get("default_policy")
        && !matches!(
            policy.as_str(),
            Some("plan" | "accept-edits" | "full-access")
        )
    {
        return Err(Error::invalid("Invalid default_policy"));
    }
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut data, version) = settings(&mut tx).await?;
    http::assert_etag(req.headers(), version)?;
    for key in ["auto_memory", "auto_clean_worktrees"] {
        if input.get(key).is_some_and(|value| !value.is_boolean()) {
            return Err(Error::invalid(format!("{key} must be a boolean")));
        }
    }
    for key in [
        "monthly_spend_limit_usd",
        "token_budget",
        "default_policy",
        "auto_memory",
        "auto_clean_worktrees",
    ] {
        if let Some(value) = input.get(key) {
            data[key] = value.clone();
        }
    }
    data["default_policy"] = json!(policy_level(&data));
    if version == 0 {
        store::add(&mut tx, "workspace_settings", "", &data).await?;
    } else {
        store::save(&mut tx, &data).await?;
    }
    reconcile(&mut tx, None, None).await?;
    hub::emit(&mut tx, "node", "workspace.settings_changed", &data).await?;
    let response = settings_view(&mut tx).await?;
    tx.commit().await?;
    daemon.invalidate_peers();
    hub::notify(&daemon);
    wake_waiting(Arc::from(daemon));
    Ok(response)
}

pub fn dollars(micros: i64) -> f64 {
    micros as f64 / 1_000_000.0
}

async fn cards_for(
    db: &mut SqliteConnection,
    space: Option<&str>,
    agent: Option<&str>,
    engine: Option<&str>,
) -> Result<Vec<Value>> {
    let period = obs::local_period(db).await?;
    let (settings, _) = settings(db).await?;
    let workspace = obs::totals(db, &period.month, Some(&period.end), None, None).await?;
    let mut cards = Vec::new();
    let mut scope = |kind: &str, id: &str, name: &str, unit: &str, cap: Value, spent: Value| {
        let key = format!("bgt_{kind}_{id}_{}", period.month);
        cards.push(
            json!({"id":key,"kind":"budget","scope":kind,"scope_id":id,"name":name,
            "unit":unit,"limit":cap,"spent":spent,"resets_at":period.end,"state":"pending",
            "question":format!("Monthly budget exhausted for {name}"),"created_at":store::now()}),
        );
    };
    if let Some(cap) = usd(&settings["monthly_spend_limit_usd"])
        && workspace.cost_micros.unwrap_or(0) >= cap
    {
        scope(
            "workspace",
            WORKSPACE,
            "Workspace",
            "usd",
            json!(dollars(cap)),
            json!(dollars(workspace.cost_micros.unwrap_or(0))),
        );
    } else if let Some(cap) = settings["token_budget"].as_i64()
        && workspace.unpriced_tokens >= cap
        && accepts_token_limit(db, engine).await?
    {
        scope(
            "workspace",
            WORKSPACE,
            "Workspace",
            "tokens",
            json!(cap),
            json!(workspace.unpriced_tokens),
        );
    }
    for (kind, id) in [("space", space), ("agent", agent)] {
        let Some(id) = id.filter(|id| !id.is_empty()) else {
            continue;
        };
        let profile = match store::get(db, kind, id).await {
            Ok((profile, _)) => profile,
            Err(error) if error.1 == "not_found" => continue,
            Err(error) => return Err(error),
        };
        if profile["archived"] == true {
            continue;
        }
        if let Some(cap) = usd(&profile["budget_monthly_usd"]) {
            let (space, agent) = if kind == "space" {
                (Some(id), None)
            } else {
                (None, Some(id))
            };
            let totals = obs::totals(db, &period.month, Some(&period.end), space, agent).await?;
            let spent = totals.cost_micros.unwrap_or(0);
            if spent >= cap {
                scope(
                    kind,
                    id,
                    field(&profile, "name"),
                    "usd",
                    json!(dollars(cap)),
                    json!(dollars(spent)),
                );
            }
        }
    }
    Ok(cards)
}

async fn accepts_token_limit(db: &mut SqliteConnection, engine: Option<&str>) -> Result<bool> {
    let Some(engine) = engine else {
        return Ok(sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(
                SELECT 1 FROM entities r
                WHERE r.kind='run' AND json_extract(r.data,'$.state')='ended'
                  AND (json_type(r.data,'$.cost') NOT IN ('integer','real') OR json_type(r.data,'$.cost') IS NULL)
                  AND NOT EXISTS (
                    SELECT 1 FROM entities p
                    WHERE p.kind='run' AND json_extract(p.data,'$.state')='ended'
                      AND json_extract(p.data,'$.engine')=json_extract(r.data,'$.engine')
                      AND json_type(p.data,'$.cost') IN ('integer','real')
                  )
            )",
        )
        .fetch_one(db)
        .await?);
    };
    let priced: bool = sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT 1 FROM entities
            WHERE kind='run' AND json_extract(data,'$.engine')=?
              AND json_extract(data,'$.state')='ended'
              AND json_type(data,'$.cost') IN ('integer','real')
        )",
    )
    .bind(engine)
    .fetch_one(&mut *db)
    .await?;
    if priced {
        return Ok(false);
    }
    Ok(sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(
            SELECT 1 FROM entities
            WHERE kind='run' AND json_extract(data,'$.engine')=?
              AND json_extract(data,'$.state')='ended'
              AND (json_type(data,'$.cost') NOT IN ('integer','real') OR json_type(data,'$.cost') IS NULL)
        )",
    )
    .bind(engine)
    .fetch_one(db)
    .await?)
}

pub async fn blocked(
    db: &mut SqliteConnection,
    space: &str,
    agent: &str,
    engine: &str,
) -> Result<Option<Value>> {
    Ok(cards_for(db, Some(space), Some(agent), Some(engine))
        .await?
        .into_iter()
        .next())
}

/// Remaining USD budget headroom in micro-dollars across workspace, space, and agent caps.
/// Returns `None` if no dollar cap is active for any of those scopes.
pub async fn headroom(db: &mut SqliteConnection, space: &str, agent: &str) -> Result<Option<i64>> {
    let period = obs::local_period(db).await?;
    let (settings, _) = settings(db).await?;
    let mut remaining: Option<i64> = None;
    let mut track = |cap: i64, spent: i64| {
        let left = (cap - spent).max(0);
        remaining = Some(remaining.map_or(left, |cur| cur.min(left)));
    };
    if let Some(cap) = usd(&settings["monthly_spend_limit_usd"]) {
        let totals = obs::totals(db, &period.month, Some(&period.end), None, None).await?;
        track(cap, totals.cost_micros.unwrap_or(0));
    }
    for (kind, id) in [("space", space), ("agent", agent)] {
        if id.is_empty() {
            continue;
        }
        let profile = match store::get(db, kind, id).await {
            Ok((profile, _)) => profile,
            Err(error) if error.1 == "not_found" => continue,
            Err(error) => return Err(error),
        };
        if profile["archived"] == true {
            continue;
        }
        if let Some(cap) = usd(&profile["budget_monthly_usd"]) {
            let (s, a) = if kind == "space" {
                (Some(id), None)
            } else {
                (None, Some(id))
            };
            let totals = obs::totals(db, &period.month, Some(&period.end), s, a).await?;
            track(cap, totals.cost_micros.unwrap_or(0));
        }
    }
    Ok(remaining)
}

pub async fn reconcile(
    db: &mut SqliteConnection,
    space: Option<&str>,
    agent: Option<&str>,
) -> Result<()> {
    let cards = cards_for(db, space, agent, None).await?;
    let now = store::now();
    for mut previous in store::list(db, "budget", None).await? {
        if previous["state"] == "pending"
            && (field(&previous, "resets_at") <= now.as_str()
                || ((previous["scope"] == "workspace"
                    || previous["scope_id"].as_str() == space
                    || previous["scope_id"].as_str() == agent)
                    && !cards.iter().any(|card| card["id"] == previous["id"])))
        {
            previous["state"] = json!("closed");
            store::save(db, &previous).await?;
            event(db, "budget.cleared", &previous).await?;
        }
    }
    for mut card in cards {
        let existing = store::get(db, "budget", field(&card, "id")).await;
        match existing {
            Ok((old, _)) => {
                card["created_at"] = old["created_at"].clone();
                if card != old {
                    store::save(db, &card).await?;
                    if old["state"] == "closed" || old["unit"] != card["unit"] {
                        event(db, "budget.exhausted", &card).await?;
                    }
                }
            }
            Err(err) if err.1 == "not_found" => {
                store::add(db, "budget", "", &card).await?;
                event(db, "budget.exhausted", &card).await?;
            }
            Err(err) => return Err(err),
        }
    }
    Ok(())
}

async fn event(db: &mut SqliteConnection, name: &str, card: &Value) -> Result<()> {
    hub::emit(db, "needs", name, card).await?;
    hub::emit(db, "node", name, card).await?;
    Ok(())
}

pub async fn queue(
    db: &mut SqliteConnection,
    goal: &Value,
    issue: &Value,
    agent: &Value,
) -> Result<()> {
    let row = json!({"id":format!("bw_{}", field(issue,"id")),"goal_id":goal["id"],
        "issue_id":issue["id"],"space_id":goal["space_id"],"agent_id":agent["id"]});
    sqlx::query(
        "INSERT OR IGNORE INTO entities (id,kind,parent,data) VALUES (?,'budget_wait',?,?)",
    )
    .bind(field(&row, "id"))
    .bind(field(goal, "id"))
    .bind(row.to_string())
    .execute(db)
    .await?;
    Ok(())
}

pub async fn unqueue(db: &mut SqliteConnection, issue: &str) -> Result<()> {
    sqlx::query("DELETE FROM entities WHERE kind='budget_wait' AND id=?")
        .bind(format!("bw_{issue}"))
        .execute(db)
        .await?;
    Ok(())
}

pub fn wake_waiting(daemon: Arc<Daemon>) {
    laravel::task::spawn(async move {
        if let Err(error) = resume_waiting(&daemon).await {
            eprintln!("budget queue: {error}");
        }
    });
}

async fn resume_waiting(daemon: &Arc<Daemon>) -> Result<()> {
    let mut db = store::connection().await?;
    for wait in store::list(&mut db, "budget_wait", None).await? {
        if let Err(error) = resume_one(&mut db, daemon, &wait).await {
            eprintln!("budget queue {}: {error}", field(&wait, "issue_id"));
        }
    }
    Ok(())
}

async fn resume_one(db: &mut SqliteConnection, daemon: &Arc<Daemon>, wait: &Value) -> Result<()> {
    let id = field(wait, "goal_id");
    let issue_id = field(wait, "issue_id");
    let goal = store::get(db, "goal", id).await;
    let issue = store::get(db, "issue", issue_id).await;
    let alive = match (goal, issue) {
        (Ok((goal, _)), Ok((issue, _))) => goal["status"] == "running" && issue["status"] == "todo",
        (Err(error), _) | (_, Err(error)) if error.1 == "not_found" => false,
        (Err(error), _) | (_, Err(error)) => return Err(error),
    };
    if !alive {
        return unqueue(db, issue_id).await;
    }
    let agent_id = field(wait, "agent_id");
    let engine = match store::get(db, "agent", agent_id).await {
        Ok((agent, _)) => daemon.engine(field(&agent, "engine_id")).ok(),
        Err(error) if error.1 == "not_found" => None,
        Err(error) => return Err(error),
    };
    if let Some(engine) = engine {
        if blocked(db, field(wait, "space_id"), agent_id, &engine.id())
            .await?
            .is_some()
        {
            return Ok(());
        }
    } else {
        unqueue(db, issue_id).await?;
    }
    goal::spawn(daemon.clone(), id.to_owned());
    Ok(())
}

const MAX_ROLLOVER_SLEEP: Duration = Duration::from_secs(3600);

pub fn start(daemon: Arc<Daemon>) {
    laravel::task::spawn(async move {
        loop {
            let delay = match refresh_month(&daemon).await {
                Ok(delay) => delay.min(MAX_ROLLOVER_SLEEP),
                Err(error) => {
                    eprintln!("budget rollover: {error}");
                    Duration::from_secs(30)
                }
            };
            tokio::time::sleep(delay).await;
        }
    });
}

async fn refresh_month(daemon: &Arc<Daemon>) -> Result<Duration> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    reconcile(&mut tx, None, None).await?;
    let end = obs::local_period(&mut tx).await?.end;
    tx.commit().await?;
    drop(db);
    hub::notify(daemon);
    resume_waiting(daemon).await?;
    let end = chrono::DateTime::parse_from_rfc3339(&end).map_err(|_| Error::internal())?;
    let delay = (end.to_utc() - chrono::Utc::now())
        .to_std()
        .unwrap_or_default();
    Ok(delay.max(Duration::from_secs(1)))
}

#[cfg(test)]
mod tests {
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
                !accepts_token_limit(&mut db, Some("eng_codex"))
                    .await
                    .unwrap()
            );
            assert!(!accepts_token_limit(&mut db, None).await.unwrap());

            // Priced engine remains exempt even if a later run ends without usage_update (cost null).
            add_run(&mut db, "eng_codex", "ended", json!(0.25), 100).await;
            add_run(&mut db, "eng_codex", "ended", Value::Null, 50).await;
            assert!(
                !accepts_token_limit(&mut db, Some("eng_codex"))
                    .await
                    .unwrap()
            );
            assert!(!accepts_token_limit(&mut db, None).await.unwrap());

            // Engine that only reports null cost is gated and triggers workspace reconcile.
            add_run(&mut db, "eng_claude", "ended", Value::Null, 80).await;
            assert!(
                accepts_token_limit(&mut db, Some("eng_claude"))
                    .await
                    .unwrap()
            );
            assert!(accepts_token_limit(&mut db, None).await.unwrap());
            // Still does not gate a brand-new third engine.
            assert!(
                !accepts_token_limit(&mut db, Some("eng_gemini"))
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
            let period = obs::local_period(&mut db).await.unwrap();
            add_run(&mut db, "eng_codex", "ended", json!(1.0), 100).await;
            add_run(&mut db, "eng_codex", "ended", Value::Null, 200).await;
            add_run(&mut db, "eng_claude", "ended", Value::Null, 75).await;
            let totals = obs::totals(&mut db, &period.month, Some(&period.end), None, None)
                .await
                .unwrap();
            assert_eq!(totals.tokens, 375);
            assert_eq!(totals.unpriced_tokens, 75);
        })
        .await;
    }
}
