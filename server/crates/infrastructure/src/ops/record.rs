//! Settings and budget cards as they are stored, which is also what their events carry.

use domain::ops::{Amount, Card, Dollars, Level, Scope, Settings, dollars, micros};
use domain::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::db::internal;

pub(super) const WORKSPACE: &str = "workspace";

#[derive(Serialize, Deserialize)]
pub(super) struct SettingsRecord {
    id: String,
    #[serde(default)]
    monthly_spend_limit_usd: Option<Dollars>,
    #[serde(default)]
    token_budget: Option<i64>,
    #[serde(default)]
    default_policy: String,
    #[serde(default = "on")]
    auto_memory: bool,
    #[serde(default)]
    auto_clean_worktrees: bool,
}

fn on() -> bool {
    true
}

impl From<SettingsRecord> for Settings {
    fn from(r: SettingsRecord) -> Self {
        Self {
            monthly_spend_limit_usd: r.monthly_spend_limit_usd,
            token_budget: r.token_budget,
            default_policy: Level::stored(&r.default_policy),
            auto_memory: r.auto_memory,
            auto_clean_worktrees: r.auto_clean_worktrees,
        }
    }
}

impl From<&Settings> for SettingsRecord {
    fn from(settings: &Settings) -> Self {
        Self {
            id: WORKSPACE.into(),
            monthly_spend_limit_usd: settings.monthly_spend_limit_usd.clone(),
            token_budget: settings.token_budget,
            default_policy: settings.default_policy.name().into(),
            auto_memory: settings.auto_memory,
            auto_clean_worktrees: settings.auto_clean_worktrees,
        }
    }
}

pub(super) fn settings(data: &str) -> Result<Settings> {
    let record: SettingsRecord = serde_json::from_str(data).map_err(internal)?;
    Ok(record.into())
}

#[derive(Serialize, Deserialize)]
pub(super) struct CardRecord {
    id: String,
    kind: String,
    scope: String,
    scope_id: String,
    name: String,
    unit: String,
    limit: Value,
    spent: Value,
    resets_at: String,
    state: String,
    question: String,
    created_at: String,
}

fn stored(amount: Amount) -> Value {
    match amount {
        Amount::Usd(amount) => json!(dollars(amount)),
        Amount::Tokens(amount) => json!(amount),
    }
}

fn amount(unit: &str, value: &Value) -> Result<Amount> {
    match unit {
        "usd" => value.as_f64().and_then(micros).map(Amount::Usd),
        "tokens" => value.as_i64().map(Amount::Tokens),
        _ => None,
    }
    .ok_or_else(Error::internal)
}

impl TryFrom<CardRecord> for Card {
    type Error = Error;

    fn try_from(r: CardRecord) -> Result<Self> {
        Ok(Self {
            scope: Scope::ALL
                .into_iter()
                .find(|scope| scope.name() == r.scope)
                .ok_or_else(Error::internal)?,
            limit: amount(&r.unit, &r.limit)?,
            spent: amount(&r.unit, &r.spent)?,
            open: r.state == "pending",
            id: r.id,
            scope_id: r.scope_id,
            name: r.name,
            resets_at: r.resets_at,
            created_at: r.created_at,
        })
    }
}

impl From<&Card> for CardRecord {
    fn from(card: &Card) -> Self {
        Self {
            id: card.id.clone(),
            kind: "budget".into(),
            scope: card.scope.name().into(),
            scope_id: card.scope_id.clone(),
            name: card.name.clone(),
            unit: card.limit.unit().into(),
            limit: stored(card.limit),
            spent: stored(card.spent),
            resets_at: card.resets_at.clone(),
            state: if card.open { "pending" } else { "closed" }.into(),
            question: card.question(),
            created_at: card.created_at.clone(),
        }
    }
}

pub(super) fn card(data: &str) -> Result<Card> {
    serde_json::from_str::<CardRecord>(data)
        .map_err(internal)?
        .try_into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stored_card_is_read_and_written_back_unchanged() {
        for (unit, limit, spent) in [
            ("usd", json!(0.1), json!(12.345678)),
            ("tokens", json!(90), json!(91)),
        ] {
            let old = json!({"id":"bgt_1","kind":"budget","scope":"agent","scope_id":"agt_1","name":"Kai",
                "unit":unit,"limit":limit,"spent":spent,"resets_at":"2027-01-01T00:00:00.000Z","state":"closed",
                "question":"Monthly budget exhausted for Kai","created_at":"2026-12-24T00:00:00.000Z"});
            let read = card(&old.to_string()).unwrap();
            assert_eq!(json!(CardRecord::from(&read)), old);
        }
    }
}
