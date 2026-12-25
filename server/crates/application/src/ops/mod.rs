//! Settings, budgets, metrics and the activity log. Each use case owns its transaction;
//! the functions beside them work in the transaction of a caller.

use domain::ops::{
    AgentMetrics, AgentStats, Amount, Bucket, Card, Dollars, Entry, Event, Level, MonthSpent,
    Point, Sample, Scope, Settings, Spend, Summary, Waiting, Whose, dollars, health, percentile,
    success,
};
use domain::{Error, Result};

pub mod ports;

use ports::{
    ActivityFilter, Adapters, Calendar, Issue, Ledger, Limits, Neighbours, Node, OpsStore,
};

use crate::ports::{Changes, Database, Events, Moment, Transaction};
use crate::require_version;

const WORKSPACE: &str = "workspace";
const STATS_DAYS: i64 = 7;

pub struct Ops<A: Adapters> {
    pub db: A::Db,
    pub node: A::Node,
    pub calendar: A::Calendar,
}

/// The settings as they are answered.
pub struct Shown {
    pub settings: Settings,
    pub spend: Spend,
    pub version: i64,
    pub head: i64,
}

/// Fields that a request left out stay as they are.
#[derive(Default)]
pub struct Edit {
    pub monthly_spend_limit_usd: Option<Option<Dollars>>,
    pub token_budget: Option<Option<i64>>,
    pub default_policy: Option<Level>,
}

#[derive(Default)]
pub struct Switches {
    pub auto_memory: Option<bool>,
    pub auto_clean_worktrees: Option<bool>,
}

async fn shown(tx: &mut impl OpsStore) -> Result<Shown> {
    let (settings, version) = tx.settings().await?;
    Ok(Shown {
        settings,
        spend: spend(tx, Whose::default()).await?,
        version,
        head: tx.head().await?,
    })
}

/// The access level of chats that do not set their own.
pub async fn default_level(tx: &mut impl OpsStore) -> Result<Level> {
    Ok(tx.settings().await?.0.default_policy)
}

pub async fn spend(tx: &mut impl OpsStore, whose: Whose<'_>) -> Result<Spend> {
    let period = tx.period().await?;
    let today = tx.totals(&period.day, None, whose).await?;
    let month = tx.totals(&period.month, Some(&period.end), whose).await?;
    Ok(Spend {
        today: today.into(),
        month: MonthSpent {
            spent: month.into(),
            starts_at: period.month,
            resets_at: period.end,
        },
    })
}

/// The space and the agent whose own limits count, each with only itself as a filter.
fn owners(whose: Whose<'_>) -> impl Iterator<Item = (Scope, &str, Whose<'_>)> {
    let alone = Whose::default();
    let space = whose.space.map(|id| {
        let only = Whose {
            space: Some(id),
            ..alone
        };
        (Scope::Space, id, only)
    });
    let agent = whose.agent.map(|id| {
        let only = Whose {
            agent: Some(id),
            ..alone
        };
        (Scope::Agent, id, only)
    });
    [space, agent]
        .into_iter()
        .flatten()
        .filter(|(_, id, _)| !id.is_empty())
}

/// The limits that are reached: the workspace first, then the space, then the agent.
async fn reached(
    tx: &mut impl OpsStore,
    whose: Whose<'_>,
    engine: Option<&str>,
) -> Result<Vec<Card>> {
    let period = tx.period().await?;
    let (settings, _) = tx.settings().await?;
    let all = tx
        .totals(&period.month, Some(&period.end), Whose::default())
        .await?;
    let spent = all.cost_micros.unwrap_or(0);
    let mut cards = vec![];
    let workspace = match (settings.spend_limit(), settings.token_budget) {
        (Some(cap), _) if spent >= cap => Some((Amount::Usd(cap), Amount::Usd(spent))),
        // An engine that reports its cost is held by the dollar limit only.
        (_, Some(cap)) if all.unpriced_tokens >= cap && tx.has_unpriced(engine).await? => {
            Some((Amount::Tokens(cap), Amount::Tokens(all.unpriced_tokens)))
        }
        _ => None,
    };
    if let Some(amounts) = workspace {
        let name = "Workspace".into();
        let now = tx.now();
        cards.push(Card::new(
            Scope::Workspace,
            WORKSPACE,
            name,
            amounts,
            &period,
            now,
        ));
    }
    for (scope, id, only) in owners(whose) {
        let Some(cap) = tx.cap(scope, id).await? else {
            continue;
        };
        let totals = tx.totals(&period.month, Some(&period.end), only).await?;
        let spent = totals.cost_micros.unwrap_or(0);
        if spent >= cap.micros {
            let amounts = (Amount::Usd(cap.micros), Amount::Usd(spent));
            let now = tx.now();
            cards.push(Card::new(scope, id, cap.name, amounts, &period, now));
        }
    }
    Ok(cards)
}

/// The limit that stops a turn of this agent, if one does.
pub async fn blocked(
    tx: &mut impl OpsStore,
    whose: Whose<'_>,
    engine: &str,
) -> Result<Option<Card>> {
    Ok(reached(tx, whose, Some(engine)).await?.into_iter().next())
}

/// Millionths of a dollar left under the tightest limit. `None` without a dollar limit.
pub async fn headroom(tx: &mut impl OpsStore, whose: Whose<'_>) -> Result<Option<i64>> {
    let period = tx.period().await?;
    let mut caps = vec![];
    if let Some(cap) = tx.settings().await?.0.spend_limit() {
        caps.push((cap, Whose::default()));
    }
    for (scope, id, only) in owners(whose) {
        if let Some(cap) = tx.cap(scope, id).await? {
            caps.push((cap.micros, only));
        }
    }
    let mut left = None;
    for (cap, whose) in caps {
        let totals = tx.totals(&period.month, Some(&period.end), whose).await?;
        let room = (cap - totals.cost_micros.unwrap_or(0)).max(0);
        left = Some(left.map_or(room, |left: i64| left.min(room)));
    }
    Ok(left)
}

async fn tell(tx: &mut impl OpsStore, name: &'static str, card: &Card) -> Result<()> {
    for topic in ["needs", "node"] {
        let card = card.clone();
        tx.publish(&Event::Budget { topic, name, card }).await?;
    }
    Ok(())
}

/// Opens, changes and closes cards after spending or a limit changed.
pub async fn reconcile(tx: &mut impl OpsStore, whose: Whose<'_>) -> Result<()> {
    let reached = reached(tx, whose, None).await?;
    let known = tx.cards().await?;
    let now = tx.now();
    for card in known
        .iter()
        .filter(|card| card.is_over(&now, whose, &reached))
    {
        let mut card = card.clone();
        card.open = false;
        tx.save_card(&card).await?;
        tell(tx, "budget.cleared", &card).await?;
    }
    for mut card in reached {
        let old = known.iter().find(|old| old.id == card.id);
        if let Some(old) = old {
            card.created_at = old.created_at.clone();
        }
        if old == Some(&card) {
            continue;
        }
        tx.save_card(&card).await?;
        if old.is_none_or(|old| !old.open || old.limit.unit() != card.limit.unit()) {
            tell(tx, "budget.exhausted", &card).await?;
        }
    }
    Ok(())
}

fn p95(values: impl Iterator<Item = i64>) -> Option<i64> {
    percentile(values, 95)
}

fn waits<'a>(runs: impl IntoIterator<Item = &'a Sample>) -> impl Iterator<Item = i64> {
    runs.into_iter()
        .filter_map(|run| run.wait)
        .filter(|wait| *wait > 0)
}

/// How many issues there are, and the share of the ended ones that were done.
fn outcome<'a>(issues: impl Iterator<Item = &'a Issue>) -> (usize, Option<f64>) {
    let (mut all, mut done, mut blocked) = (0, 0, 0);
    for issue in issues {
        all += 1;
        done += usize::from(issue.status == "done");
        blocked += usize::from(issue.status == "blocked");
    }
    (all, success(done, blocked))
}

impl<A: Adapters> Ops<A> {
    pub async fn settings(&self) -> Result<Shown> {
        shown(&mut self.db.read().await?).await
    }

    /// `switches` carries its own error, so that an old version is reported first.
    pub async fn change_settings(
        &self,
        expected: Option<i64>,
        edit: Edit,
        switches: Result<Switches>,
    ) -> Result<Shown> {
        let mut tx = self.db.begin().await?;
        let (old, version) = tx.settings().await?;
        require_version(expected, version)?;
        let switches = switches?;
        let settings = Settings {
            monthly_spend_limit_usd: edit
                .monthly_spend_limit_usd
                .unwrap_or(old.monthly_spend_limit_usd),
            token_budget: edit.token_budget.unwrap_or(old.token_budget),
            default_policy: edit.default_policy.unwrap_or(old.default_policy),
            auto_memory: switches.auto_memory.unwrap_or(old.auto_memory),
            auto_clean_worktrees: switches
                .auto_clean_worktrees
                .unwrap_or(old.auto_clean_worktrees),
        };
        tx.save_settings(&settings).await?;
        reconcile(&mut tx, Whose::default()).await?;
        tx.publish(&Event::SettingsChanged(settings)).await?;
        let shown = shown(&mut tx).await?;
        tx.commit().await?;
        self.node.settings_changed();
        Ok(shown)
    }

    pub async fn activity(&self, filter: &ActivityFilter) -> Result<(Vec<Entry>, i64)> {
        let mut tx = self.db.read().await?;
        let rows = tx.activity(filter).await?;
        Ok((rows, tx.head().await?))
    }

    pub async fn summary(&self, hours: i64, space: Option<&str>) -> Result<(Summary, i64)> {
        let from = self.calendar.hours_ago(hours);
        let whose = Whose { space, agent: None };
        let mut tx = self.db.read().await?;
        let runs = tx.samples(&from, whose).await?;
        let spend = spend(&mut tx, whose).await?;
        let summary = Summary {
            goals_done: tx.goals_done(&from, space).await?,
            from,
            ttft_p95_ms: p95(runs.iter().filter_map(|run| run.ttft)),
            waited_p95_ms: p95(waits(&runs)),
            fanout_p95_ms: None,
            tokens: runs.iter().map(|run| run.tokens).sum(),
            cost: dollars(runs.iter().filter_map(|run| run.cost).sum()),
            runs: runs.len(),
            tokens_today: spend.today.tokens,
            spend,
        };
        Ok((summary, tx.head().await?))
    }

    pub async fn agent_stats(&self, id: &str) -> Result<(AgentStats, i64)> {
        let from = self.calendar.hours_ago(STATS_DAYS * 24);
        let mut tx = self.db.read().await?;
        if tx.agent(id).await?.is_none() {
            return Err(Error::not_found());
        }
        let whose = Whose {
            space: None,
            agent: Some(id),
        };
        let runs = tx.samples(&from, whose).await?;
        let issues = tx.issues(&from).await?;
        let (issues, success_rate) = outcome(issues.iter().filter(|issue| issue.agent_id == id));
        let ttft = || runs.iter().filter_map(|run| run.ttft);
        let stats = AgentStats {
            window_days: STATS_DAYS,
            issues,
            success_rate,
            ttft_p50_ms: percentile(ttft(), 50),
            ttft_p95_ms: p95(ttft()),
            turn_p95_ms: p95(runs.iter().filter_map(|run| run.elapsed)),
            waited_on_you_p95_ms: p95(waits(&runs)),
            waited_ms: runs.iter().filter_map(|run| run.wait).sum(),
            errors: runs.iter().filter(|run| run.failed).count(),
        };
        Ok((stats, tx.head().await?))
    }

    pub async fn agent_metrics(
        &self,
        hours: i64,
        space: Option<&str>,
    ) -> Result<(Vec<AgentMetrics>, i64)> {
        let from = self.calendar.hours_ago(hours);
        let mut tx = self.db.read().await?;
        let all_runs = tx.samples(&from, Whose { space, agent: None }).await?;
        let all_issues = tx.issues(&from).await?;
        let mut metrics = vec![];
        for agent in tx.agents().await? {
            if space.is_some_and(|space| !agent.space_ids.iter().any(|id| id == space)) {
                continue;
            }
            let runs: Vec<_> = all_runs
                .iter()
                .filter(|run| run.agent == agent.id)
                .collect();
            let errors = runs.iter().filter(|run| run.failed).count();
            let (issues, success) = outcome(all_issues.iter().filter(|issue| {
                issue.agent_id == agent.id && space.is_none_or(|space| issue.space_id == space)
            }));
            metrics.push(AgentMetrics {
                agent_id: agent.id,
                name: agent.name,
                issues,
                success,
                runs: runs.len(),
                turn_p95_ms: p95(runs.iter().filter_map(|run| run.elapsed)),
                waited_ms: runs.iter().filter_map(|run| run.wait).sum(),
                errors,
                health: health(runs.len(), errors),
            });
        }
        Ok((metrics, tx.head().await?))
    }

    /// The start of the range, its buckets in order, and the newest event.
    pub async fn throughput(
        &self,
        hours: i64,
        bucket: Bucket,
        whose: Whose<'_>,
    ) -> Result<(String, Vec<Point>, i64)> {
        let from = self.calendar.hours_ago(hours);
        let mut tx = self.db.read().await?;
        let runs = tx.samples(&from, whose).await?;
        let done: Vec<String> = tx
            .issues(&from)
            .await?
            .into_iter()
            .filter(|issue| {
                issue.status == "done"
                    && whose.space.is_none_or(|space| issue.space_id == space)
                    && whose.agent.is_none_or(|agent| issue.agent_id == agent)
            })
            .map(|issue| issue.updated_at)
            .collect();
        let points = self.calendar.group(&from, bucket, &runs, &done)?;
        Ok((from, points, tx.head().await?))
    }

    /// Closes cards of a month that ended; returns when the current one does.
    pub async fn roll_over(&self) -> Result<String> {
        let mut tx = self.db.begin().await?;
        reconcile(&mut tx, Whose::default()).await?;
        let end = tx.period().await?.end;
        tx.commit().await?;
        self.node.notify();
        self.resume_waiting().await?;
        Ok(end)
    }

    /// Starts work that waited for budget and has it now. One failure does not stop the rest.
    pub async fn resume_waiting(&self) -> Result<()> {
        let waiting = self.db.read().await?.waiting().await?;
        for waiting in waiting {
            if let Err(error) = self.resume(&waiting).await {
                eprintln!("budget queue {}: {error}", waiting.issue_id);
            }
        }
        Ok(())
    }

    async fn resume(&self, waiting: &Waiting) -> Result<()> {
        let mut tx = self.db.begin().await?;
        if !tx.can_start(waiting).await? {
            tx.stop_waiting(&waiting.issue_id).await?;
            return tx.commit().await;
        }
        let engine = tx
            .agent(&waiting.agent_id)
            .await?
            .map(|agent| agent.engine_id)
            .filter(|engine| self.node.has_engine(engine));
        if let Some(engine) = engine {
            let whose = Whose {
                space: Some(&waiting.space_id),
                agent: Some(&waiting.agent_id),
            };
            if blocked(&mut tx, whose, &engine).await?.is_some() {
                return Ok(());
            }
        } else {
            // The goal itself reports what is wrong with the agent.
            tx.stop_waiting(&waiting.issue_id).await?;
        }
        tx.commit().await?;
        self.node.start_goal(&waiting.goal_id);
        Ok(())
    }

    /// Tells clients that metrics changed, at most every few seconds.
    /// Returns the seconds to wait before trying again, or `None` when all is told.
    pub async fn tick(&self) -> Result<Option<u64>> {
        if !self.db.read().await?.metrics_changed().await? {
            return Ok(None);
        }
        let mut tx = self.db.begin().await?;
        if let Ok(delay @ 1..) = u64::try_from(tx.tick_delay().await?) {
            return Ok(Some(delay));
        }
        tx.clear_metrics_changed().await?;
        tx.publish(&Event::MetricsTick).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(None)
    }
}

/// The budget of an archived owner no longer counts.
pub fn capped(owner: &serde_json::Value) -> bool {
    owner["archived"] != true
}

/// A waiting turn still starts only while its goal runs and its issue is yet to be done.
pub const STARTS_WHILE: [&str; 2] = ["running", "todo"];

#[cfg(test)]
mod capped_tests {
    use super::*;

    #[test]
    fn an_archived_owner_has_no_cap() {
        assert!(capped(&serde_json::json!({})));
        assert!(!capped(&serde_json::json!({"archived":true})));
    }
}
