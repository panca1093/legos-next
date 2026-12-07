use std::sync::Weak;

use axum::http::StatusCode;
use laravel::db::sqlx::{Connection, SqliteConnection};
use laravel::http::{IntoResponse, Response};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::{
    Daemon,
    chat::{self, Chat, Kind},
    http::{self, Error, Result, device},
    hub,
    store::{self, field},
};

#[derive(Clone)]
pub struct Scope {
    pub chat: Chat,
    pub agent: String,
}

pub struct Lease {
    daemon: Weak<Daemon>,
    digest: String,
    pub servers: Value,
}
impl Lease {
    pub fn issue(daemon: &std::sync::Arc<Daemon>, scope: Scope) -> Result<Self> {
        let token = device::token()?;
        let digest = device::hash(&token);
        daemon
            .mcp
            .lock()
            .map_err(|_| Error::internal())?
            .insert(digest.clone(), scope);
        let url = format!("http://127.0.0.1:{}/mcp", daemon.config.port);
        Ok(Self {
            daemon: std::sync::Arc::downgrade(daemon),
            digest,
            servers: json!([{"type":"http","name":"legos","url":url,"headers":[{"name":"Authorization","value":format!("Bearer {token}")}]}]),
        })
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(daemon) = self.daemon.upgrade()
            && let Ok(mut scopes) = daemon.mcp.lock()
        {
            scopes.remove(&self.digest);
        }
    }
}

pub async fn handle(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    let scope = device::bearer(req.headers())
        .and_then(|token| daemon.mcp.lock().ok()?.get(&device::hash(token)).cloned())
        .ok_or_else(|| {
            Error::new(
                StatusCode::UNAUTHORIZED,
                "unauthenticated",
                "A valid ACP session token is required",
            )
        })?;
    let request = http::body(&req)?;
    let id = request.get("id");
    if id.is_none() {
        return Ok(StatusCode::ACCEPTED.into_response());
    }
    let valid_tool = scope.chat.kind != Kind::Agent;
    let tool = json!({"name":"ask_user","description":"Ask the user a question in this conversation, then end the turn.",
        "inputSchema":{"type":"object","required":["question"],"properties":{"question":{"type":"string"},"options":{"type":"array","items":{"type":"string"}}}}});
    let result = match field(&request, "method") {
        "initialize" => {
            json!({"protocolVersion":if request["params"]["protocolVersion"] == "2024-11-05" {"2024-11-05"} else {"2025-03-26"},
            "capabilities":{"tools":{}},"serverInfo":{"name":"legos","version":env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools":if valid_tool {vec![tool]} else {vec![]}}),
        "tools/call" => {
            let outcome = if valid_tool
                && request["params"]["name"] == "ask_user"
                && daemon.turns.busy(scope.chat.id())
            {
                ask(&daemon, &scope, &request["params"]["arguments"]).await
            } else {
                Err(Error::new(
                    StatusCode::FORBIDDEN,
                    "forbidden",
                    "Tool is unavailable in this session",
                ))
            };
            match outcome {
                Ok(result) => json!({"content":[{"type":"text","text":result.to_string()}]}),
                Err(error) => {
                    json!({"isError":true,"content":[{"type":"text","text":json!({"code":error.1,"detail":error.2}).to_string()}]})
                }
            }
        }
        _ => {
            return Ok(http::json_response(
                StatusCode::OK,
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Unknown method"}}),
            ));
        }
    };
    Ok(http::json_response(
        StatusCode::OK,
        json!({"jsonrpc":"2.0","id":id,"result":result}),
    ))
}

async fn ask(daemon: &Daemon, scope: &Scope, args: &Value) -> Result<Value> {
    let text = http::required(args, "question", 4000)?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    if store::list(&mut tx, "question", Some(scope.chat.id()))
        .await?
        .iter()
        .any(|q| q["state"] == "pending")
    {
        return Err(Error::conflict(
            "A question already awaits an answer in this conversation",
        ));
    }
    let id = store::id("qst");
    let q = json!({"id":id,"session_id":scope.chat.id(),"agent_id":scope.agent,"question":text,
        "state":"pending","created_at":store::now(),"options":args["options"].as_array().cloned().unwrap_or_default()});
    store::add(&mut tx, "question", scope.chat.id(), &q).await?;
    hub::emit(&mut tx, "needs", "question.requested", &q).await?;
    chat::write_message(
        &mut tx,
        &scope.chat,
        json!({"kind":"system"}),
        json!([{"type":"text","text":text},{"type":"card","card":"question","ref":id}]),
        "completed",
    )
    .await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(json!({"question_id":id}))
}

pub async fn answer_question(
    db: &mut SqliteConnection,
    chat: &Chat,
    answer: &str,
) -> Result<Option<String>> {
    let mut pending = store::list(db, "question", Some(chat.id()))
        .await?
        .into_iter()
        .filter(|q| q["state"] == "pending");
    let Some(mut q) = pending.next() else {
        return Ok(None);
    };
    if pending.next().is_some() {
        return Ok(None);
    }
    q["answer"] = json!(answer);
    q["state"] = json!("answered");
    store::save(db, &q).await?;
    hub::emit(db, "needs", "question.resolved", &q).await?;
    Ok(Some(field(&q, "id").into()))
}

pub async fn questions(req: Request) -> Result<Response> {
    device::auth(req.headers()).await?;
    let session = crate::http::query(&req, "session_id");
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let rows = store::list(&mut tx, "question", session.as_deref())
        .await?
        .into_iter()
        .filter(|q| q["state"] == "pending")
        .collect();
    Ok(http::snapshot(store::items(rows), seq, None))
}
