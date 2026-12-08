use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::http::Response;
use laravel::prelude::Request;
use serde_json::{Value, json};

use crate::{
    http::{self, Result, device::auth, snapshot},
    observability as obs,
    store::{self, field},
};

pub async fn record(
    db: &mut SqliteConnection,
    topic: &str,
    action: &str,
    data: &Value,
) -> Result<()> {
    let (entity, _) = action.split_once('.').unwrap_or_default();
    let canonical = match entity {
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
    if !canonical {
        return Ok(());
    }
    let id_key = format!("{entity}_id");
    let id = data["id"]
        .as_str()
        .or_else(|| data[&id_key].as_str())
        .or_else(|| topic.strip_prefix("goal:"))
        .unwrap_or_default();
    let mut space = field(data, "space_id").to_owned();
    if space.is_empty() && entity == "terminal" {
        space = topic.strip_prefix("space:").unwrap_or_default().to_owned();
    }
    if space.is_empty() && entity == "space" {
        space = id.to_owned();
    } else if space.is_empty() && entity == "budget" && data["scope"] == "space" {
        space = field(data, "scope_id").to_owned();
    } else if space.is_empty() && matches!(entity, "goal" | "issue" | "check" | "permission") {
        let target = if entity == "check" {
            topic.strip_prefix("goal:").unwrap_or(id)
        } else {
            id
        };
        space = sqlx::query_scalar::<_, Option<String>>(
            "SELECT json_extract(data,'$.space_id') FROM entities WHERE id=?",
        )
        .bind(target)
        .fetch_optional(&mut *db)
        .await?
        .flatten()
        .unwrap_or_default();
    }
    let actor = match action {
        "goal.proposed" | "issue.created" | "permission.requested" => data["proposed_by"]
            .as_str()
            .or_else(|| data["agent_id"].as_str())
            .map_or_else(|| "daemon".to_owned(), |id| format!("agent:{id}")),
        "space.created"
        | "space.updated"
        | "space.archived"
        | "agent.created"
        | "agent.updated"
        | "agent.deleted"
        | "workspace.settings_changed"
        | "goal.accepted"
        | "terminal.created"
        | "terminal.permission_changed" => "you".to_owned(),
        "permission.resolved" if field(data, "by").starts_with("dev_") => "you".to_owned(),
        "packet.created" => match field(&data["from"], "kind") {
            "agent" => format!("agent:{}", field(&data["from"], "agent_id")),
            "human" => "you".to_owned(),
            _ => "daemon".to_owned(),
        },
        "packet.updated" => match field(data, "completed_by") {
            "" => "daemon".to_owned(),
            by => by.to_owned(),
        },
        _ => "daemon".to_owned(),
    };
    append_activity(db, &space, &actor, action, entity, id, data).await?;
    if action == "goal.status_changed" && data["to"] == "done" && data["from"] != "done" {
        append_activity(db, &space, "you", "goal.accepted", entity, id, data).await?;
    }
    if action == "goal.delivery_updated" {
        let delivery = match field(&data["delivery"], "state") {
            "pr_open" => Some("goal.pr_opened"),
            "branch_ready" => Some("goal.branch_ready"),
            _ => None,
        };
        if let Some(delivery) = delivery {
            append_activity(db, &space, "daemon", delivery, entity, id, data).await?;
        }
    }
    obs::dirty(db).await
}

async fn append_activity(
    db: &mut SqliteConnection,
    space: &str,
    actor: &str,
    action: &str,
    entity: &str,
    id: &str,
    data: &Value,
) -> Result<()> {
    sqlx::query("INSERT INTO activity (id,space_id,actor,action,entity,entity_id,at,data) VALUES (?,?,?,?,?,?,?,?)")
        .bind(store::id("act")).bind(space).bind(actor).bind(action).bind(entity).bind(id)
        .bind(store::now()).bind(data.to_string()).execute(db).await?;
    Ok(())
}

pub async fn terminal_denied(detail: &str) -> Result<()> {
    let mut db = store::connection().await?;
    append_activity(
        &mut db,
        "",
        "you",
        "terminal.open_denied",
        "terminal",
        "",
        &json!({"detail":detail}),
    )
    .await
}

pub async fn list(req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let (after, limit, latest) = http::page(&req)?;
    let space = http::query(&req, "space_id");
    let actor = http::query(&req, "actor");
    let entity = http::query(&req, "entity");
    let id = http::query(&req, "entity_id");
    let action = http::query(&req, "action");
    let state = http::query(&req, "to");
    let from = obs::timestamp(&req, "from")?;
    let until = obs::timestamp(&req, "until")?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    type Activity = (
        i64,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        Option<String>,
    );
    let rows: Vec<Activity> = sqlx::query_as(
        "SELECT seq,id,space_id,actor,action,entity,entity_id,at,data FROM activity WHERE seq>?
         AND (? IS NULL OR space_id=?) AND (? IS NULL OR actor=?) AND (? IS NULL OR entity=?)
         AND (? IS NULL OR entity_id=?) AND (? IS NULL OR action=?) AND (? IS NULL OR json_extract(data,'$.to')=?)
         AND (? IS NULL OR at>=?) AND (? IS NULL OR at<?)
         ORDER BY CASE WHEN ? THEN -seq ELSE seq END LIMIT ?",
    )
    .bind(after)
    .bind(&space)
    .bind(&space)
    .bind(&actor)
    .bind(&actor)
    .bind(&entity)
    .bind(&entity)
    .bind(&id)
    .bind(&id)
    .bind(&action)
    .bind(&action)
    .bind(&state)
    .bind(&state)
    .bind(&from)
    .bind(&from)
    .bind(&until)
    .bind(&until)
    .bind(latest)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await?;
    let cursor = rows.iter().map(|r| r.0).max().unwrap_or(after);
    let mut items = rows.into_iter().map(|(seq,id,space,actor,action,entity,entity_id,at,data)|
        Ok(json!({"seq":seq,"id":id,"space_id":space,"actor":actor,"action":action,"entity":entity,
            "entity_id":entity_id,"at":at,"data":data.as_deref().map(store::parse).transpose()?.unwrap_or(Value::Null)}))).collect::<Result<Vec<_>>>()?;
    if latest {
        items.reverse();
    }
    Ok(snapshot(
        json!({"items":items,"next_after_seq":cursor}),
        store::head(&mut tx).await?,
        None,
    ))
}
