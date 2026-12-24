//! The record of one turn. It is answered as it is stored, so fields such as `wake` pass through.

use domain::chat::Usage;
use serde_json::{Value, json};

/// Token counts from what an engine sent.
pub fn usage(raw: &Value) -> Value {
    if !raw.is_object() {
        return Value::Null;
    }
    json!(Usage::new(
        raw["inputTokens"].as_i64(),
        raw["outputTokens"].as_i64(),
        raw["totalTokens"].as_i64(),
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
    row
}
