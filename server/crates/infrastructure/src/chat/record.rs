//! Permissions and rules as they are stored.

use domain::chat::{Permission, Rule, StoredRule};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::permissions::choices;

#[derive(Serialize, Deserialize)]
pub(super) struct RuleRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default)]
    fingerprint: String,
    #[serde(default)]
    agent_id: Option<String>,
    #[serde(default)]
    space_id: Option<String>,
    #[serde(default)]
    source_id: Option<String>,
    #[serde(default)]
    engine_id: Option<String>,
    #[serde(default)]
    tool_kind: Option<String>,
    #[serde(default)]
    pattern: Option<String>,
}

impl From<&Rule> for RuleRecord {
    fn from(rule: &Rule) -> Self {
        Self {
            id: None,
            created_at: None,
            fingerprint: rule.fingerprint.clone(),
            agent_id: Some(rule.agent_id.clone()),
            space_id: Some(rule.space_id.clone()),
            source_id: rule.source_id.clone(),
            engine_id: Some(rule.engine_id.clone()),
            tool_kind: Some("execute".into()),
            pattern: Some(rule.pattern.clone()),
        }
    }
}

impl From<RuleRecord> for Rule {
    fn from(r: RuleRecord) -> Self {
        Self {
            fingerprint: r.fingerprint,
            agent_id: r.agent_id.unwrap_or_default(),
            space_id: r.space_id.unwrap_or_default(),
            source_id: r.source_id,
            engine_id: r.engine_id.unwrap_or_default(),
            pattern: r.pattern.unwrap_or_default(),
        }
    }
}

impl From<RuleRecord> for StoredRule {
    fn from(r: RuleRecord) -> Self {
        Self {
            id: r.id.unwrap_or_default(),
            agent_id: r.agent_id,
            space_id: r.space_id,
            source_id: r.source_id,
            engine_id: r.engine_id,
            tool_kind: r.tool_kind,
            pattern: r.pattern,
            created_at: r.created_at,
        }
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct PermissionRecord {
    id: String,
    #[serde(default)]
    session_id: String,
    #[serde(default)]
    agent_id: String,
    #[serde(default)]
    tool_call: Value,
    #[serde(default)]
    options: Value,
    #[serde(default)]
    can_remember: bool,
    #[serde(default)]
    state: String,
    #[serde(default)]
    outcome: Option<String>,
    #[serde(default)]
    answered_by: Option<String>,
    #[serde(default)]
    selected_option_id: Option<String>,
    #[serde(default)]
    requested_at: String,
    #[serde(default)]
    expires_at: String,
    #[serde(default)]
    rule: Option<RuleRecord>,
}

impl PermissionRecord {
    /// What clients see: the rule stays in the database.
    pub(super) fn shown(&self) -> Value {
        let mut data = json!(self);
        if let Some(data) = data.as_object_mut() {
            data.remove("rule");
        }
        data
    }
}

impl From<&Permission> for PermissionRecord {
    fn from(p: &Permission) -> Self {
        let json = |text: &str| serde_json::from_str(text).unwrap_or(Value::Null);
        Self {
            id: p.id.clone(),
            session_id: p.session_id.clone(),
            agent_id: p.agent_id.clone(),
            tool_call: json(&p.tool_call),
            options: json(&p.options),
            can_remember: p.can_remember,
            state: if p.pending { "pending" } else { "resolved" }.into(),
            outcome: p.outcome.clone(),
            answered_by: p.answered_by.clone(),
            selected_option_id: p.selected_option_id.clone(),
            requested_at: p.requested_at.clone(),
            expires_at: p.expires_at.clone(),
            rule: p.rule.as_ref().map(Into::into),
        }
    }
}

impl From<PermissionRecord> for Permission {
    fn from(r: PermissionRecord) -> Self {
        Self {
            choices: choices(&r.options),
            tool_call: r.tool_call.to_string(),
            options: r.options.to_string(),
            id: r.id,
            session_id: r.session_id,
            agent_id: r.agent_id,
            can_remember: r.can_remember,
            pending: r.state == "pending",
            outcome: r.outcome,
            answered_by: r.answered_by,
            selected_option_id: r.selected_option_id,
            requested_at: r.requested_at,
            expires_at: r.expires_at,
            rule: r.rule.map(Into::into),
        }
    }
}
