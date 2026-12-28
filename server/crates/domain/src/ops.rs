//! Spending and its limits, the node's settings, what is measured, and what is logged.

use serde::{Deserialize, Serialize};

use crate::{Error, Kind, Result};

const MICROS: f64 = 1_000_000.0;

pub fn dollars(micros: i64) -> f64 {
    micros as f64 / MICROS
}

/// Dollars in millionths. `None` when it cannot be an amount.
pub fn micros(dollars: f64) -> Option<i64> {
    (dollars.is_finite() && dollars >= 0.0 && dollars < i64::MAX as f64 / MICROS)
        .then(|| (dollars * MICROS).round() as i64)
}

/// An amount as the owner wrote it, so that it is stored and shown unchanged.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Dollars {
    Whole(u64),
    Decimal(f64),
    Text(String),
}

impl Dollars {
    pub fn micros(&self) -> Option<i64> {
        micros(match self {
            Self::Whole(amount) => *amount as f64,
            Self::Decimal(amount) => *amount,
            Self::Text(amount) => amount.parse().ok()?,
        })
    }
}

/// The level a client sends.
pub fn parse_level(value: Option<&str>) -> Result<Level> {
    value
        .and_then(|value| Level::named(value).ok())
        .ok_or_else(|| {
            Error::new(
                Kind::Validation,
                "level must be plan, accept-edits or full-access",
            )
        })
}

/// What agents may do in a chat that does not say it itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Plan,
    AcceptEdits,
    FullAccess,
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Self::Plan => "plan",
            Self::AcceptEdits => "accept-edits",
            Self::FullAccess => "full-access",
        }
    }

    pub fn named(name: &str) -> Result<Self> {
        [Self::Plan, Self::AcceptEdits, Self::FullAccess]
            .into_iter()
            .find(|level| level.name() == name)
            .ok_or_else(|| Error::new(Kind::Validation, "Invalid default_policy"))
    }

    /// Also understands the names of older versions.
    pub fn stored(name: &str) -> Self {
        match name {
            "plan" | "read-only" => Self::Plan,
            "full-access" => Self::FullAccess,
            _ => Self::AcceptEdits,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub monthly_spend_limit_usd: Option<Dollars>,
    pub token_budget: Option<i64>,
    pub default_policy: Level,
    pub auto_memory: bool,
    pub auto_clean_worktrees: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            monthly_spend_limit_usd: None,
            token_budget: None,
            default_policy: Level::AcceptEdits,
            auto_memory: true,
            auto_clean_worktrees: false,
        }
    }
}

impl Settings {
    pub fn spend_limit(&self) -> Option<i64> {
        self.monthly_spend_limit_usd.as_ref()?.micros()
    }
}

/// Whose runs are counted. Empty means everybody's.
#[derive(Debug, Clone, Copy, Default)]
pub struct Whose<'a> {
    pub space: Option<&'a str>,
    pub agent: Option<&'a str>,
}

/// The current day and month where the node runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Period {
    pub day: String,
    pub month: String,
    pub end: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Totals {
    pub cost_micros: Option<i64>,
    pub tokens: i64,
    /// Tokens of engines that never reported a cost.
    pub unpriced_tokens: i64,
}

/// Plain data: answered as it is.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Spent {
    pub cost: Option<f64>,
    pub tokens: i64,
    pub unpriced_tokens: i64,
}

impl From<Totals> for Spent {
    fn from(totals: Totals) -> Self {
        Self {
            cost: totals.cost_micros.map(dollars),
            tokens: totals.tokens,
            unpriced_tokens: totals.unpriced_tokens,
        }
    }
}

/// Plain data: answered as it is.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MonthSpent {
    #[serde(flatten)]
    pub spent: Spent,
    pub starts_at: String,
    pub resets_at: String,
}

/// Plain data: answered as it is.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Spend {
    pub today: Spent,
    pub month: MonthSpent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Workspace,
    Space,
    Agent,
}

impl Scope {
    pub const ALL: [Self; 3] = [Self::Workspace, Self::Space, Self::Agent];

    pub fn name(self) -> &'static str {
        match self {
            Self::Workspace => "workspace",
            Self::Space => "space",
            Self::Agent => "agent",
        }
    }
}

/// A monthly limit in dollars, in millionths, and whose it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cap {
    pub name: String,
    pub micros: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Amount {
    /// In millionths.
    Usd(i64),
    Tokens(i64),
}

impl Amount {
    pub fn unit(self) -> &'static str {
        match self {
            Self::Usd(_) => "usd",
            Self::Tokens(_) => "tokens",
        }
    }
}

/// The question to the owner that a reached limit opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub id: String,
    pub scope: Scope,
    pub scope_id: String,
    pub name: String,
    pub limit: Amount,
    pub spent: Amount,
    pub resets_at: String,
    pub open: bool,
    pub created_at: String,
}

impl Card {
    pub fn new(
        scope: Scope,
        scope_id: &str,
        name: String,
        (limit, spent): (Amount, Amount),
        period: &Period,
        created_at: String,
    ) -> Self {
        Self {
            id: format!("bgt_{}_{scope_id}_{}", scope.name(), period.month),
            scope,
            scope_id: scope_id.into(),
            name,
            limit,
            spent,
            resets_at: period.end.clone(),
            open: true,
            created_at,
        }
    }

    pub fn question(&self) -> String {
        format!("Monthly budget exhausted for {}", self.name)
    }

    /// Whether an open card no longer applies, given the limits that `whose` has reached now.
    pub fn is_over(&self, now: &str, whose: Whose<'_>, reached: &[Self]) -> bool {
        let looked_at = self.scope == Scope::Workspace
            || [whose.space, whose.agent].contains(&Some(self.scope_id.as_str()));
        self.open
            && (self.resets_at.as_str() <= now
                || looked_at && !reached.iter().any(|card| card.id == self.id))
    }
}

/// Plain data: an issue that starts when there is budget again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waiting {
    #[serde(default)]
    pub goal_id: String,
    #[serde(default)]
    pub issue_id: String,
    #[serde(default)]
    pub space_id: String,
    #[serde(default)]
    pub agent_id: String,
}

/// One run, as far as it is measured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sample {
    pub at: String,
    pub agent: String,
    pub tokens: i64,
    pub cost: Option<i64>,
    pub elapsed: Option<i64>,
    pub ttft: Option<i64>,
    pub wait: Option<i64>,
    pub failed: bool,
}

pub fn percentile(values: impl Iterator<Item = i64>, pct: usize) -> Option<i64> {
    let mut values = values.collect::<Vec<_>>();
    values.sort_unstable();
    values
        .get((values.len() * pct).div_ceil(100).saturating_sub(1))
        .copied()
}

/// The share of ended issues that were done. `None` when none ended.
pub fn success(done: usize, blocked: usize) -> Option<f64> {
    let ended = done + blocked;
    (ended > 0).then_some(done as f64 / ended as f64)
}

pub fn health(runs: usize, errors: usize) -> &'static str {
    if runs == 0 {
        "idle"
    } else if errors * 4 > runs {
        "degraded"
    } else {
        "ok"
    }
}

/// Plain data: answered as it is.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Summary {
    pub from: String,
    pub goals_done: i64,
    pub ttft_p95_ms: Option<i64>,
    pub waited_p95_ms: Option<i64>,
    /// Not measured yet.
    pub fanout_p95_ms: Option<i64>,
    pub tokens: i64,
    pub cost: f64,
    pub runs: usize,
    pub tokens_today: i64,
    pub spend: Spend,
}

/// Plain data: answered as it is.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AgentStats {
    pub window_days: i64,
    pub issues: usize,
    pub success_rate: Option<f64>,
    pub ttft_p50_ms: Option<i64>,
    pub ttft_p95_ms: Option<i64>,
    pub turn_p95_ms: Option<i64>,
    pub waited_on_you_p95_ms: Option<i64>,
    pub waited_ms: i64,
    pub errors: usize,
}

/// Plain data: answered as it is.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AgentMetrics {
    pub agent_id: String,
    pub name: String,
    pub issues: usize,
    pub success: Option<f64>,
    pub runs: usize,
    pub turn_p95_ms: Option<i64>,
    pub waited_ms: i64,
    pub errors: usize,
    pub health: &'static str,
}

/// Plain data: answered as it is. What happened in one hour, day or month.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Point {
    pub at: String,
    pub runs: usize,
    pub tokens: i64,
    pub cost: Option<f64>,
    pub issues_done: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bucket {
    Hour,
    Day,
    Month,
}

/// A row of the activity log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub seq: i64,
    pub id: String,
    pub space_id: String,
    /// `you`, `agent:<id>` or `daemon`.
    pub actor: String,
    pub action: String,
    pub entity: String,
    pub entity_id: String,
    pub at: String,
    /// The JSON of the event, free in form.
    pub data: Option<String>,
}

/// The kind of thing an event is about, when the event belongs in the activity log.
pub fn logged<'a>(topic: &str, action: &'a str) -> Option<&'a str> {
    let (entity, _) = action.split_once('.')?;
    let belongs = match entity {
        "goal" | "issue" | "check" => topic.starts_with("goal:"),
        "space" | "agent" | "budget" | "workspace" | "node" | "packet" => {
            topic == "node" && action != "agent.status"
        }
        "permission" => topic == "needs",
        "memory" => topic == "node",
        "terminal" => matches!(
            action,
            "terminal.created" | "terminal.closed" | "terminal.permission_changed"
        ),
        _ => false,
    };
    belongs.then_some(entity)
}

/// The parts of an event that decide how it is logged.
#[derive(Debug, Clone, Copy, Default)]
pub struct Facts<'a> {
    pub proposed_by: Option<&'a str>,
    /// The user wrote the goal, and no agent proposed it.
    pub written: bool,
    pub agent_id: Option<&'a str>,
    pub by: &'a str,
    pub sender_kind: &'a str,
    pub sender_agent: &'a str,
    pub completed_by: &'a str,
    pub from: &'a str,
    pub to: &'a str,
    pub delivery: &'a str,
}

/// Who did it.
pub fn actor(action: &str, facts: &Facts<'_>) -> String {
    match action {
        "goal.proposed" if !facts.by.is_empty() => facts.by.into(),
        "goal.proposed" if facts.written => "you".into(),
        "goal.proposed" | "issue.created" | "permission.requested" => facts
            .proposed_by
            .or(facts.agent_id)
            .map_or_else(|| "daemon".into(), |id| format!("agent:{id}")),
        "space.created"
        | "space.updated"
        | "space.archived"
        | "agent.created"
        | "agent.updated"
        | "agent.deleted"
        | "workspace.settings_changed"
        | "goal.accepted"
        | "terminal.created"
        | "terminal.permission_changed" => "you".into(),
        "permission.resolved" if facts.by.starts_with("dev_") => "you".into(),
        "packet.created" => match facts.sender_kind {
            "agent" => format!("agent:{}", facts.sender_agent),
            "human" => "you".into(),
            _ => "daemon".into(),
        },
        "packet.updated" if !facts.completed_by.is_empty() => facts.completed_by.into(),
        _ => "daemon".into(),
    }
}

/// A second row for an event that says something important in passing: its actor and action.
pub fn milestone(action: &str, facts: &Facts<'_>) -> Option<(&'static str, &'static str)> {
    match (action, facts.delivery) {
        ("goal.status_changed", _) if facts.to == "done" && facts.from != "done" => {
            Some(("you", "goal.accepted"))
        }
        ("goal.delivery_updated", "pr_open") => Some(("daemon", "goal.pr_opened")),
        ("goal.delivery_updated", "branch_ready") => Some(("daemon", "goal.branch_ready")),
        _ => None,
    }
}

/// What changed, for the event log.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    SettingsChanged(Settings),
    Budget {
        topic: &'static str,
        name: &'static str,
        card: Card,
    },
    MetricsTick,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_are_read_in_millionths() {
        for (amount, want) in [
            (Dollars::Whole(5), Some(5_000_000)),
            (Dollars::Decimal(0.25), Some(250_000)),
            (Dollars::Text("12.50".into()), Some(12_500_000)),
            (Dollars::Decimal(-1.0), None),
            (Dollars::Text("abc".into()), None),
            (Dollars::Text("inf".into()), None),
            (Dollars::Whole(u64::MAX), None),
        ] {
            assert_eq!(amount.micros(), want, "{amount:?}");
        }
    }

    #[test]
    fn old_policy_names_read_as_the_new_levels() {
        for (name, want) in [
            ("ask", Level::AcceptEdits),
            ("allow-tests", Level::AcceptEdits),
            ("", Level::AcceptEdits),
            ("read-only", Level::Plan),
            ("full-access", Level::FullAccess),
        ] {
            assert_eq!(Level::stored(name), want, "{name}");
        }
        assert!(
            Level::named("ask").is_err(),
            "a new one must be named right"
        );
    }

    #[test]
    fn a_card_closes_when_its_month_ends_or_its_limit_is_no_longer_reached() {
        let period = Period {
            day: "2026-12-24".into(),
            month: "2026-12-01".into(),
            end: "2027-01-01".into(),
        };
        let usd = (Amount::Usd(1), Amount::Usd(2));
        let card = |id: &str| Card::new(Scope::Space, id, id.into(), usd, &period, String::new());
        let space = |id| Whose {
            space: Some(id),
            agent: None,
        };
        let closed = Card {
            open: false,
            ..card("a")
        };
        for (name, card, now, whose, reached, want) in [
            (
                "still reached",
                card("a"),
                "2026-12-24",
                space("a"),
                vec![card("a")],
                false,
            ),
            (
                "no longer reached",
                card("a"),
                "2026-12-24",
                space("a"),
                vec![],
                true,
            ),
            (
                "another space was checked",
                card("a"),
                "2026-12-24",
                space("b"),
                vec![],
                false,
            ),
            (
                "the month is over",
                card("a"),
                "2027-01-01",
                space("b"),
                vec![],
                true,
            ),
            (
                "already closed",
                closed,
                "2027-01-01",
                space("a"),
                vec![],
                false,
            ),
        ] {
            assert_eq!(card.is_over(now, whose, &reached), want, "{name}");
        }
    }

    #[test]
    fn a_percentile_is_one_of_the_values() {
        for (values, pct, want) in [
            (vec![], 95, None),
            (vec![7], 50, Some(7)),
            (vec![3, 1, 2], 50, Some(2)),
            ((1..=100).collect(), 95, Some(95)),
        ] {
            assert_eq!(percentile(values.into_iter(), pct), want);
        }
    }

    #[test]
    fn health_turns_bad_above_a_quarter_of_errors() {
        for (runs, errors, want) in [(0, 0, "idle"), (4, 1, "ok"), (4, 2, "degraded")] {
            assert_eq!(health(runs, errors), want);
        }
    }
}
