//! Writing the activity log.

use domain::Result;
use domain::ops::{Facts, actor, logged, milestone};
use laravel::db::sqlx::{self, SqliteConnection};
use serde_json::Value;

use crate::db::{internal, new_id, now};

fn text<'a>(data: &'a Value, key: &str) -> &'a str {
    data[key].as_str().unwrap_or("")
}

/// Adds a row to the log.
pub async fn append(
    db: &mut SqliteConnection,
    space: &str,
    actor: &str,
    action: &str,
    entity: &str,
    id: &str,
    data: Option<&Value>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO activity(id, space_id, actor, action, entity, entity_id, at, data)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(new_id("act"))
    .bind(space)
    .bind(actor)
    .bind(action)
    .bind(entity)
    .bind(id)
    .bind(now())
    .bind(data.map(ToString::to_string))
    .execute(db)
    .await
    .map_err(internal)?;
    Ok(())
}

async fn space_of(
    db: &mut SqliteConnection,
    topic: &str,
    entity: &str,
    id: &str,
    data: &Value,
) -> Result<String> {
    let named = text(data, "space_id");
    if !named.is_empty() {
        return Ok(named.into());
    }
    let owner = match entity {
        "terminal" => return Ok(topic.strip_prefix("space:").unwrap_or_default().into()),
        "space" => return Ok(id.into()),
        "budget" if data["scope"] == "space" => return Ok(text(data, "scope_id").into()),
        "check" => topic.strip_prefix("goal:").unwrap_or(id),
        "goal" | "issue" | "permission" => id,
        _ => return Ok(String::new()),
    };
    let found: Option<Option<String>> =
        sqlx::query_scalar("SELECT json_extract(data, '$.space_id') FROM entities WHERE id = ?")
            .bind(owner)
            .fetch_optional(db)
            .await
            .map_err(internal)?;
    Ok(found.flatten().unwrap_or_default())
}

/// Logs an event, if it is one that belongs in the log.
pub async fn record(
    db: &mut SqliteConnection,
    topic: &str,
    action: &str,
    data: &Value,
) -> Result<()> {
    let Some(entity) = logged(topic, action) else {
        return Ok(());
    };
    let id = data["id"]
        .as_str()
        .or_else(|| data[format!("{entity}_id")].as_str())
        .or_else(|| topic.strip_prefix("goal:"))
        .unwrap_or_default();
    let space = space_of(db, topic, entity, id, data).await?;
    let facts = Facts {
        proposed_by: data["proposed_by"].as_str(),
        written: data["origin"]["by"] == "user",
        agent_id: data["agent_id"].as_str(),
        by: text(data, "by"),
        sender_kind: text(&data["from"], "kind"),
        sender_agent: text(&data["from"], "agent_id"),
        completed_by: text(data, "completed_by"),
        from: text(data, "from"),
        to: text(data, "to"),
        delivery: text(&data["delivery"], "state"),
    };
    let actor = actor(action, &facts);
    append(db, &space, &actor, action, entity, id, Some(data)).await?;
    if let Some((actor, action)) = milestone(action, &facts) {
        append(db, &space, actor, action, entity, id, Some(data)).await?;
    }
    metrics_changed(db).await
}

/// Notes that clients should be told to read metrics again.
pub async fn metrics_changed(db: &mut SqliteConnection) -> Result<()> {
    sqlx::query("INSERT OR IGNORE INTO settings VALUES ('metrics_pending', 'true')")
        .execute(db)
        .await
        .map_err(internal)?;
    Ok(())
}
