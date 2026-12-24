//! The routes of settings, metrics and the activity log.

use application::ops::ports::{ActivityFilter, Adapters};
use application::ops::{Edit, Ops, Shown, Switches};
use domain::ops::{Bucket, Card, Dollars, Entry, Level, Spend, Whose};
use domain::{Error, Kind, Result};
use laravel::http::Response;
use laravel::prelude::{Inject, Params, Request, Router};
use serde::Serialize;
use serde_json::{Value, json};

use crate::error::ApiError;
use crate::http::{body, if_match, page, query, snapshot, timestamp};

type Answer = std::result::Result<Response, ApiError>;

fn invalid(detail: impl Into<String>) -> Error {
    Error::new(Kind::Validation, detail)
}

/// `WorkspaceSettings` of the contract.
#[derive(Serialize)]
pub struct SettingsResponse<'a> {
    pub monthly_spend_limit_usd: &'a Option<Dollars>,
    pub token_budget: Option<i64>,
    pub default_policy: &'a str,
    pub auto_memory: bool,
    pub auto_clean_worktrees: bool,
    pub spend: &'a Spend,
}

fn settings(shown: &Shown) -> Response {
    let response = SettingsResponse {
        monthly_spend_limit_usd: &shown.settings.monthly_spend_limit_usd,
        token_budget: shown.settings.token_budget,
        default_policy: shown.settings.default_policy.name(),
        auto_memory: shown.settings.auto_memory,
        auto_clean_worktrees: shown.settings.auto_clean_worktrees,
        spend: &shown.spend,
    };
    snapshot(json!(response), shown.head, Some(shown.version))
}

/// `ActivityRow` of the contract.
#[derive(Serialize)]
pub struct EntryResponse<'a> {
    pub seq: i64,
    pub id: &'a str,
    pub space_id: &'a str,
    pub actor: &'a str,
    pub action: &'a str,
    pub entity: &'a str,
    pub entity_id: &'a str,
    pub at: &'a str,
    pub data: Value,
}

fn entry(row: &Entry) -> Result<Value> {
    let data = row.data.as_deref().map(serde_json::from_str).transpose();
    Ok(json!(EntryResponse {
        seq: row.seq,
        id: &row.id,
        space_id: &row.space_id,
        actor: &row.actor,
        action: &row.action,
        entity: &row.entity,
        entity_id: &row.entity_id,
        at: &row.at,
        data: data.map_err(|_| Error::internal())?.unwrap_or(Value::Null),
    }))
}

pub fn routes<A: Adapters>(route: &mut Router) {
    route.get("/workspace/settings", get_settings::<A>);
    route.patch("/workspace/settings", patch_settings::<A>);
    route.get("/activity", activity::<A>);
    route.get("/agents/{id}/stats", agent_stats::<A>);
    route.get("/metrics/summary", summary::<A>);
    route.get("/metrics/agents", agent_metrics::<A>);
    route.get("/metrics/throughput", throughput::<A>);
}

/// An amount of dollars in a request. `None` when it is null or left out.
pub fn amount(data: &Value, field: &str) -> Result<Option<Dollars>> {
    if data[field].is_null() {
        return Ok(None);
    }
    serde_json::from_value::<Dollars>(data[field].clone())
        .ok()
        .filter(|amount| amount.micros().is_some())
        .map(Some)
        .ok_or_else(|| invalid(format!("{field} must be a non-negative USD amount or null")))
}

/// What a refused turn says about the limit that stopped it.
pub fn exhausted(card: &Card) -> (String, Value) {
    let number = |amount| match amount {
        domain::ops::Amount::Usd(amount) => json!(domain::ops::dollars(amount)),
        domain::ops::Amount::Tokens(amount) => json!(amount),
    };
    (
        format!(
            "{} reached its monthly budget. Raise the limit to resume.",
            card.name
        ),
        json!({"scope":card.scope.name(),"scope_id":card.scope_id,"unit":card.limit.unit(),
            "limit":number(card.limit),"spent":number(card.spent),"resets_at":card.resets_at}),
    )
}

async fn get_settings<A: Adapters>(ops: Inject<Ops<A>>, _req: Request) -> Answer {
    Ok(settings(&ops.settings().await?))
}

fn edit(input: &Value) -> Result<Edit> {
    let sent = |key: &str| input.get(key).is_some();
    let limit = amount(input, "monthly_spend_limit_usd")?;
    let tokens = input["token_budget"].as_i64().filter(|tokens| *tokens >= 0);
    if tokens.is_none() && !input["token_budget"].is_null() {
        return Err(invalid(
            "token_budget must be a non-negative integer or null",
        ));
    }
    Ok(Edit {
        monthly_spend_limit_usd: sent("monthly_spend_limit_usd").then_some(limit),
        token_budget: sent("token_budget").then_some(tokens),
        default_policy: input
            .get("default_policy")
            .map(|level| Level::named(level.as_str().unwrap_or_default()))
            .transpose()?,
    })
}

fn switches(input: &Value) -> Result<Switches> {
    let switch = |key: &str| {
        input
            .get(key)
            .map(|value| {
                value
                    .as_bool()
                    .ok_or_else(|| invalid(format!("{key} must be a boolean")))
            })
            .transpose()
    };
    Ok(Switches {
        auto_memory: switch("auto_memory")?,
        auto_clean_worktrees: switch("auto_clean_worktrees")?,
    })
}

async fn patch_settings<A: Adapters>(ops: Inject<Ops<A>>, req: Request) -> Answer {
    let input = body(&req)?;
    let shown = ops
        .change_settings(if_match(&req), edit(&input)?, switches(&input))
        .await?;
    Ok(settings(&shown))
}

async fn activity<A: Adapters>(ops: Inject<Ops<A>>, req: Request) -> Answer {
    let (after_seq, limit, latest) = page(&req)?;
    let filter = ActivityFilter {
        space_id: query(&req, "space_id"),
        actor: query(&req, "actor"),
        entity: query(&req, "entity"),
        entity_id: query(&req, "entity_id"),
        action: query(&req, "action"),
        to: query(&req, "to"),
        from: timestamp(&req, "from")?,
        until: timestamp(&req, "until")?,
        after_seq,
        limit,
        latest,
    };
    let (rows, head) = ops.activity(&filter).await?;
    let next = rows.last().map_or(after_seq, |row| row.seq);
    let items = rows.iter().map(entry).collect::<Result<Vec<_>>>()?;
    let data = json!({"items":items,"next_after_seq":next});
    Ok(snapshot(data, head, None))
}

fn hours(req: &Request, default: i64) -> Result<i64> {
    match query(req, "range").as_deref() {
        None => Ok(default),
        Some("1h") => Ok(1),
        Some("24h") => Ok(24),
        Some("7d") => Ok(7 * 24),
        Some("30d") => Ok(30 * 24),
        Some("90d") => Ok(90 * 24),
        Some(_) => Err(invalid("Invalid range")),
    }
}

async fn agent_stats<A: Adapters>(
    ops: Inject<Ops<A>>,
    Params(id): Params<String>,
    _req: Request,
) -> Answer {
    let (stats, head) = ops.agent_stats(&id).await?;
    Ok(snapshot(json!(stats), head, None))
}

async fn summary<A: Adapters>(ops: Inject<Ops<A>>, req: Request) -> Answer {
    let space = query(&req, "space_id");
    let (summary, head) = ops.summary(hours(&req, 90 * 24)?, space.as_deref()).await?;
    Ok(snapshot(json!(summary), head, None))
}

async fn agent_metrics<A: Adapters>(ops: Inject<Ops<A>>, req: Request) -> Answer {
    let space = query(&req, "space_id");
    let (items, head) = ops
        .agent_metrics(hours(&req, 7 * 24)?, space.as_deref())
        .await?;
    let data = json!({"items":items,"next_cursor":null});
    Ok(snapshot(data, head, None))
}

async fn throughput<A: Adapters>(ops: Inject<Ops<A>>, req: Request) -> Answer {
    let hours = hours(&req, 7 * 24)?;
    let bucket = match query(&req, "bucket").as_deref() {
        Some("hour") => Bucket::Hour,
        None | Some("day") => Bucket::Day,
        Some("month") => Bucket::Month,
        Some(_) => return Err(invalid("Invalid bucket").into()),
    };
    let (space, agent) = (query(&req, "space_id"), query(&req, "agent_id"));
    let whose = Whose {
        space: space.as_deref(),
        agent: agent.as_deref(),
    };
    let (from, items, head) = ops.throughput(hours, bucket, whose).await?;
    Ok(snapshot(json!({"from":from,"items":items}), head, None))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use domain::ops::{AgentMetrics, AgentStats, MonthSpent, Point, Settings, Spent, Summary};

    use super::*;

    /// The names of the first `properties:` after these places in the contract, read by indentation.
    fn listed(places: &[&str]) -> BTreeSet<String> {
        let mut text = include_str!("../../../../api/openapi.yaml");
        for place in places.iter().chain(&["properties:\n"]) {
            text = text.split_once(place).expect(place).1;
        }
        let depth = |line: &str| line.len() - line.trim_start().len();
        let own = text.lines().next().map(depth).expect("a property");
        text.lines()
            .take_while(|line| depth(line) >= own)
            .filter(|line| depth(line) == own)
            .map(|line| line.trim().split(':').next().unwrap().to_owned())
            .collect()
    }

    fn keys(answer: impl Serialize) -> BTreeSet<String> {
        json!(answer).as_object().unwrap().keys().cloned().collect()
    }

    #[test]
    fn every_answer_has_the_fields_of_the_contract() {
        let spent = Spent {
            cost: None,
            tokens: 0,
            unpriced_tokens: 0,
        };
        let month = MonthSpent {
            spent: spent.clone(),
            starts_at: String::new(),
            resets_at: String::new(),
        };
        let spend = Spend {
            today: spent.clone(),
            month: month.clone(),
        };
        let settings = Settings::default();
        let settings = SettingsResponse {
            monthly_spend_limit_usd: &settings.monthly_spend_limit_usd,
            token_budget: None,
            default_policy: "plan",
            auto_memory: true,
            auto_clean_worktrees: true,
            spend: &spend,
        };
        let entry = EntryResponse {
            seq: 1,
            id: "",
            space_id: "",
            actor: "",
            action: "",
            entity: "",
            entity_id: "",
            at: "",
            data: Value::Null,
        };
        let summary = Summary {
            from: String::new(),
            goals_done: 0,
            ttft_p95_ms: None,
            waited_p95_ms: None,
            fanout_p95_ms: None,
            tokens: 0,
            cost: 0.0,
            runs: 0,
            tokens_today: 0,
            spend: spend.clone(),
        };
        let stats = AgentStats {
            window_days: 7,
            issues: 0,
            success_rate: None,
            ttft_p50_ms: None,
            ttft_p95_ms: None,
            turn_p95_ms: None,
            waited_on_you_p95_ms: None,
            waited_ms: 0,
            errors: 0,
        };
        let metrics = AgentMetrics {
            agent_id: String::new(),
            name: String::new(),
            issues: 0,
            success: None,
            runs: 0,
            turn_p95_ms: None,
            waited_ms: 0,
            errors: 0,
            health: "ok",
        };
        let point = Point {
            at: String::new(),
            runs: 0,
            tokens: 0,
            cost: None,
            issues_done: 0,
        };
        let schema = |name: &str| listed(&[&format!("\n    {name}:\n")]);
        let mut month_fields = listed(&["\n    Spend:\n", "        month:\n"]);
        month_fields.extend(schema("SpendPeriod"));
        for (answer, contract) in [
            (keys(settings), schema("WorkspaceSettings")),
            (keys(entry), schema("ActivityRow")),
            (keys(stats), schema("AgentStats")),
            (keys(spent), schema("SpendPeriod")),
            (keys(month), month_fields),
            (keys(spend), schema("Spend")),
            (keys(summary), listed(&["\n  /metrics/summary:\n"])),
            (
                keys(metrics),
                listed(&["\n  /metrics/agents:\n", "items:\n", "items:\n"]),
            ),
            (
                keys(point),
                listed(&["\n  /metrics/throughput:\n", "items:\n", "items:\n"]),
            ),
        ] {
            assert_eq!(answer, contract);
        }
    }
}
