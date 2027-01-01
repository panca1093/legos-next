//! The record of one turn. It is answered as it is stored, so fields such as `wake` pass through.

use domain::Result;
use domain::chat::Usage;
use domain::chat::turn::TurnState;
use laravel::db::sqlx::SqliteConnection;
use serde_json::{Value, json};

use crate::db::{add, new_id, now};

/// Token counts from what an engine sent.
pub fn usage(raw: &Value) -> Value {
    if !raw.is_object() {
        return Value::Null;
    }
    let cached = raw["cachedReadTokens"]
        .as_i64()
        .or_else(|| {
            raw["cachedReadTokens"]
                .as_f64()
                .filter(|v| v.is_finite() && *v >= 0.0)
                .map(|v| v as i64)
        })
        .filter(|&n| n >= 0);
    json!(Usage::new(
        raw["inputTokens"].as_i64(),
        raw["outputTokens"].as_i64(),
        raw["totalTokens"].as_i64(),
        cached,
    ))
}

/// Records of older versions have another name for the time, and usage as the engine sent it.
pub fn run_view(mut row: Value) -> Value {
    if row["created_at"].is_null() {
        row["created_at"] = row["started_at"].clone();
    }
    if !row["usage"].is_null() && row["usage"].get("total_tokens").is_none() {
        row["usage"] = usage(&row["usage"]);
    }
    if let Some(usage) = row["usage"].as_object_mut() {
        usage.entry("cached_tokens").or_insert(Value::Null);
    }
    if let Some(object) = row.as_object_mut() {
        object.entry("context_used").or_insert(Value::Null);
        object.entry("context_size").or_insert(Value::Null);
    }
    row
}

/// The record of a run that no chat holds, such as a test of a skill.
#[allow(clippy::too_many_arguments)]
pub async fn save_run(
    db: &mut SqliteConnection,
    issue_id: Option<&str>,
    session_id: Option<&str>,
    agent_id: &str,
    wake_reason: &str,
    engine: &str,
    stop_reason: Option<&str>,
    usage: Option<&Value>,
    skills: &[Value],
    elapsed_ms: i64,
) -> Result<String> {
    let run_id = new_id("run");
    let now = now();
    let state = TurnState::of(stop_reason.unwrap_or_default()).run_name();
    let parent = issue_id.or(session_id).unwrap_or(agent_id);
    let record = json!({
        "id": run_id,
        "issue_id": issue_id,
        "goal_id": Value::Null,
        "space_id": Value::Null,
        "session_id": session_id,
        "agent_id": agent_id,
        "state": state,
        "wake_reason": wake_reason,
        "engine": engine,
        "stop_reason": stop_reason,
        "usage": usage.cloned().unwrap_or(Value::Null),
        "context_used": Value::Null,
        "context_size": Value::Null,
        "skills": skills,
        "elapsed_ms": elapsed_ms,
        "started_at": now,
        "created_at": now,
    });
    add(db, "run", parent, &record).await?;
    Ok(run_id)
}
