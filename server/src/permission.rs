use std::time::Duration;

use axum::http::StatusCode;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::http::{IntoResponse, Response};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::{
    Daemon, acp,
    chat::{self, Chat},
    http::{self, Error, Result, device},
    hub,
    store::{self, field},
};

pub fn routes(route: &mut Router) {
    route.get("/permissions", list);
    route.post("/permissions/{id}/answer", answer);
    route.get("/permission-rules", rules);
    route.delete("/permission-rules/{id}", revoke);
}

fn option(params: &Value, prefix: &str) -> Option<String> {
    params["options"]
        .as_array()?
        .iter()
        .find(|o| field(o, "kind").starts_with(prefix))
        .map(|o| field(o, "optionId").to_owned())
}

fn pushes(text: &str) -> bool {
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|word| matches!(word, "gh" | "push"))
}

fn exact(chat: &Chat, agent: &str, engine: &acp::Engine, tool: &Value) -> Option<Value> {
    let raw = &tool["rawInput"];
    let command = raw["command"].as_str()?.trim();
    if field(tool, "kind") != "execute" || command.is_empty() || command.len() > 4096 {
        return None;
    }
    let fingerprint = device::hash(
        &json!([
            agent,
            chat.space(),
            chat.data["source_id"],
            engine.probe_key(),
            raw
        ])
        .to_string(),
    );
    Some(
        json!({"fingerprint":fingerprint,"agent_id":agent,"space_id":chat.space(),
        "source_id":chat.data["source_id"],"engine_id":engine.id(),"tool_kind":"execute","pattern":command}),
    )
}

fn is_safe_legos_mcp_tool(chat: &Chat, tool: &Value) -> bool {
    // Reject file-mutation kinds or any shell/exec-like rawInput keys.
    if matches!(field(tool, "kind"), "edit" | "delete" | "move") {
        return false;
    }
    if let Some(server) = tool["server"]
        .as_str()
        .or_else(|| tool["_meta"]["server"].as_str())
        && !server.eq_ignore_ascii_case("legos")
    {
        return false;
    }
    if let Some(obj) = tool["rawInput"].as_object() {
        const FORBIDDEN_KEYS: &[&str] = &[
            "command",
            "cmd",
            "argv",
            "script",
            "path",
            "file_path",
            "url",
        ];
        if FORBIDDEN_KEYS.iter().any(|key| obj.contains_key(*key)) {
            return false;
        }
    }
    let title = field(tool, "title").trim();
    let name = title
        .strip_prefix("mcp.legos.")
        .or_else(|| title.strip_prefix("mcp__legos__"))
        .or_else(|| title.strip_prefix("legos/"));
    // Only allow non-mutating built-in Legos MCP tools valid for this chat kind.
    // Write tools (memory_save, issue_create, a2a_send) stay subject to the full broker.
    match chat.kind {
        chat::Kind::Issue => matches!(name, Some("issue_report" | "memory_search")),
        chat::Kind::Session | chat::Kind::Agent => matches!(
            name,
            Some("draft_propose" | "goal_propose" | "ask_user" | "handoff" | "memory_search")
        ),
    }
}

pub async fn request(
    daemon: &Daemon,
    chat: &Chat,
    agent: &Value,
    engine: &acp::Engine,
    params: &Value,
) -> Result<Value> {
    let tool = &params["toolCall"];
    let allow = option(params, "allow_once").or_else(|| option(params, "allow_"));
    // Safe built-in Legos MCP tools for this chat kind are also gated by per-chat tokens in mcp.rs.
    if is_safe_legos_mcp_tool(chat, tool) {
        return Ok(match allow.as_deref() {
            Some(id) => acp::outcome(Some(id)),
            None => acp::reject(params),
        });
    }
    let ask = crate::turn::ask_mode(chat, engine);
    if chat.read_only() && !ask {
        return Ok(acp::reject(params));
    }
    let command = field(&tool["rawInput"], "command");
    // Only known harmless reads bypass the broker; adapter input can hide shell invocations.
    let ordinary = field(tool, "kind") == "read" && command.is_empty();
    let mutation = matches!(field(tool, "kind"), "edit" | "delete" | "move") && command.is_empty();
    if allow.is_none() {
        return Ok(acp::reject(params));
    }
    let level = {
        let mut db = store::connection().await?;
        crate::access::level(&mut db, chat).await.unwrap_or("plan")
    };
    if level == "plan" {
        return Ok(if ordinary {
            acp::outcome(allow.as_deref())
        } else {
            acp::reject(params)
        });
    }
    let hard_limit = pushes(command) || pushes(field(tool, "title"));
    if ordinary || (!ask && (mutation || (level == "full-access" && !hard_limit))) {
        return Ok(acp::outcome(allow.as_deref()));
    }

    let agent_id = field(agent, "id");
    let exact = if ask {
        None
    } else {
        exact(chat, agent_id, engine, tool).filter(|rule| !pushes(field(rule, "pattern")))
    };
    let id = store::id("prm");
    let mut data = json!({"id":id,"session_id":chat.id(),"agent_id":agent_id,"tool_call":tool,"options":params["options"],
        "can_remember":exact.is_some(),"state":"pending","outcome":null,"answered_by":null,"selected_option_id":null,
        "requested_at":store::now(),"expires_at":store::time(300),"rule":exact});
    {
        let mut db = store::connection().await?;
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        if let Some(rule) = &exact {
            let id: Option<String> =
                sqlx::query_scalar("SELECT id FROM entities WHERE kind='rule' AND parent=?")
                    .bind(field(rule, "fingerprint"))
                    .fetch_optional(&mut *tx)
                    .await?;
            if id.is_some() {
                return Ok(acp::outcome(allow.as_deref()));
            }
        }
        store::add(&mut tx, "permission", chat.id(), &data).await?;
        let mut public = data.clone();
        public
            .as_object_mut()
            .expect("permission object")
            .remove("rule");
        permission_event(&mut tx, chat.id(), "permission.requested", &public).await?;
        chat::write_message(
            &mut tx,
            chat,
            json!({"kind":"system"}),
            json!([{"type":"card","card":"permission","ref":id}]),
            "completed",
        )
        .await?;
        tx.commit().await?;
    }
    daemon.turns.waiting(chat.id(), agent_id, true);
    hub::notify(daemon);
    let mut changed = daemon.changed.subscribe();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(300);
    loop {
        {
            let mut db = store::connection().await?;
            data = store::get(&mut db, "permission", &id).await?.0;
        }
        if data["state"] == "resolved" {
            break;
        }
        tokio::select! {
            _ = changed.changed() => {}
            _ = tokio::time::sleep_until(deadline) => {
                let mut db = store::connection().await?;
                let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
                data = store::get(&mut tx,"permission",&id).await?.0;
                if data["state"] == "pending" {
                    settle(&mut tx,&mut data,option(params,"reject_").as_deref(),"timed_out",None).await?;
                }
                tx.commit().await?;
                hub::notify(daemon);
                break;
            }
        }
    }
    daemon.turns.waiting(chat.id(), agent_id, false);
    Ok(acp::outcome(data["selected_option_id"].as_str()))
}

async fn permission_event(
    db: &mut SqliteConnection,
    session: &str,
    kind: &str,
    data: &Value,
) -> Result<()> {
    hub::emit(db, "needs", kind, data).await?;
    hub::emit(db, &format!("session:{session}"), kind, data).await?;
    Ok(())
}

async fn settle(
    db: &mut SqliteConnection,
    data: &mut Value,
    option: Option<&str>,
    outcome: &str,
    by: Option<&str>,
) -> Result<()> {
    data["selected_option_id"] = json!(option);
    data["answered_by"] = json!(by);
    data["state"] = json!("resolved");
    data["outcome"] = json!(outcome);
    store::save(db, data).await?;
    permission_event(
        db,
        field(data, "session_id"),
        "permission.resolved",
        &json!({"permission_id":data["id"],"outcome":outcome,"option_id":option,"by":by}),
    )
    .await
}

async fn list(req: Request) -> Result<Response> {
    device::auth(req.headers()).await?;
    let state = crate::http::query(&req, "state").unwrap_or_else(|| "pending".into());
    if !matches!(state.as_str(), "pending" | "resolved" | "all") {
        return Err(Error::invalid("Unknown permission state"));
    }
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let mut rows = store::list(&mut tx, "permission", None).await?;
    rows.retain(|row| row["state"] == state || state == "all");
    for row in &mut rows {
        if let Some(object) = row.as_object_mut() {
            object.remove("rule");
        }
    }
    Ok(http::snapshot(store::items(rows), seq, None))
}

async fn answer(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    let (device, _) = device::auth(req.headers()).await?;
    let input = http::body(&req)?;
    let option = http::required(&input, "option_id", 256)?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut data, _) = store::get(&mut tx, "permission", &id).await?;
    if data["state"] != "pending" {
        return Err(Error::new(
            StatusCode::CONFLICT,
            "already_answered",
            "Permission was already answered",
        ));
    }
    let selected = data["options"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|candidate| candidate["optionId"] == option)
        .ok_or_else(|| Error::invalid("Unknown permission option"))?;
    if input["remember"] == true {
        if !field(selected, "kind").starts_with("allow_") || !data["rule"].is_object() {
            return Err(Error::invalid("This permission cannot be remembered"));
        }
        let mut rule = data["rule"].clone();
        let fingerprint = field(&rule, "fingerprint").to_owned();
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM entities WHERE kind='rule' AND parent=?)",
        )
        .bind(&fingerprint)
        .fetch_one(&mut *tx)
        .await?;
        if !exists {
            rule["id"] = json!(store::id("rul"));
            rule["created_at"] = json!(store::now());
            store::add(&mut tx, "rule", &fingerprint, &rule).await?;
        }
    }
    settle(&mut tx, &mut data, Some(option), "selected", Some(&device)).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    if let Some(object) = data.as_object_mut() {
        object.remove("rule");
    }
    Ok(http::json_response(StatusCode::OK, data))
}

pub async fn answer_text(
    db: &mut SqliteConnection,
    device: &str,
    chat: &Chat,
    text: &str,
) -> Result<Option<String>> {
    let normalized = text
        .trim()
        .trim_end_matches(['.', '!'])
        .to_ascii_lowercase();
    let prefix = match normalized.as_str() {
        "yes" | "run them" | "yes, run them" | "allow once" => "allow_",
        "no" | "reject" | "deny" => "reject_",
        _ => return Ok(None),
    };
    let mut open = store::list(db, "permission", Some(chat.id()))
        .await?
        .into_iter()
        .filter(|value| value["state"] == "pending" && option(value, prefix).is_some());
    let Some(mut data) = open.next() else {
        return Ok(None);
    };
    if open.next().is_some() {
        return Ok(None);
    }
    let option = option(&data, prefix);
    settle(db, &mut data, option.as_deref(), "selected", Some(device)).await?;
    Ok(Some(field(&data, "id").into()))
}

pub async fn cancel_pending(daemon: &Daemon, chat: &Chat, agent: &str) -> Result<()> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    for mut data in store::list(&mut tx, "permission", Some(chat.id())).await? {
        if data["state"] == "pending" && data["agent_id"] == agent {
            settle(&mut tx, &mut data, None, "cancelled", None).await?;
        }
    }
    tx.commit().await?;
    hub::notify(daemon);
    Ok(())
}

async fn rules(req: Request) -> Result<Response> {
    device::auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let mut rows = store::list(&mut tx, "rule", None).await?;
    for row in &mut rows {
        if let Some(object) = row.as_object_mut() {
            object.remove("fingerprint");
        }
    }
    Ok(http::snapshot(store::items(rows), seq, None))
}

async fn revoke(Params(id): Params<String>, req: Request) -> Result<Response> {
    device::auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let result = sqlx::query("DELETE FROM entities WHERE kind='rule' AND id=?")
        .bind(id)
        .execute(&mut *db)
        .await?;
    if result.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[cfg(test)]
mod tests {
    use super::is_safe_legos_mcp_tool;
    use crate::chat::{Chat, Kind};
    use serde_json::json;

    fn fake_chat(kind: Kind) -> Chat {
        Chat {
            kind,
            data: json!({"id": "test", "space_id": "spc_1", "kind": "read"}),
        }
    }

    #[test]
    fn recognizes_only_safe_legos_mcp_tools_for_chat_kind() {
        let issue = fake_chat(Kind::Issue);
        let session = fake_chat(Kind::Session);
        assert!(is_safe_legos_mcp_tool(
            &issue,
            &json!({"title": "mcp.legos.issue_report", "kind": "execute"})
        ));
        assert!(!is_safe_legos_mcp_tool(
            &session,
            &json!({"title": "mcp.legos.issue_report", "kind": "execute"})
        ));
        assert!(is_safe_legos_mcp_tool(
            &session,
            &json!({"title": "mcp__legos__goal_propose", "kind": "execute"})
        ));
        assert!(is_safe_legos_mcp_tool(
            &session,
            &json!({"title": "legos/draft_propose", "kind": "execute"})
        ));
        // Mutating MCP tools are NOT auto-allowed in read-only/plan mode.
        assert!(!is_safe_legos_mcp_tool(
            &issue,
            &json!({"title": "mcp.legos.memory_save", "kind": "execute"})
        ));
        assert!(!is_safe_legos_mcp_tool(
            &issue,
            &json!({"title": "mcp.legos.issue_create", "kind": "execute"})
        ));
        assert!(!is_safe_legos_mcp_tool(
            &session,
            &json!({"title": "mcp.legos.a2a_send", "kind": "execute"})
        ));
        // Spoofed shell/exec inputs are rejected.
        assert!(!is_safe_legos_mcp_tool(
            &issue,
            &json!({"title": "mcp.legos.issue_report", "kind": "execute", "rawInput": {"command": "rm -rf /"}})
        ));
        assert!(!is_safe_legos_mcp_tool(
            &issue,
            &json!({"title": "mcp.legos.issue_report", "kind": "execute", "rawInput": {"cmd": "sh"}})
        ));
        assert!(!is_safe_legos_mcp_tool(
            &issue,
            &json!({"title": "mcp.codex_apps.github.get_pr_info", "kind": "execute"})
        ));
    }
}
