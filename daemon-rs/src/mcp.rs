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
    let tools = tools(scope.chat.kind);
    let result = match field(&request, "method") {
        "initialize" => {
            json!({"protocolVersion":if request["params"]["protocolVersion"] == "2024-11-05" {"2024-11-05"} else {"2025-03-26"},
            "capabilities":{"tools":{}},"serverInfo":{"name":"legos","version":env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        "tools/list" => {
            let mut tools = tools.clone();
            let mut db = store::connection().await?;
            if crate::memory::memory_on(&mut db, &scope.agent).await {
                tools.extend(crate::memory::tools());
            }
            json!({"tools":tools})
        }
        "tools/call" => {
            let name = field(&request["params"], "name");
            let args = &request["params"]["arguments"];
            let memory = if daemon.turns.busy(scope.chat.id()) {
                crate::memory::call(&daemon, &scope, name, args).await
            } else {
                None
            };
            let outcome = if let Some(outcome) = memory {
                outcome
            } else if tools.iter().any(|tool| tool["name"] == name) {
                match name {
                    "goal_propose" => crate::goal::propose(&daemon, &scope, args).await,
                    "issue_report" => crate::goal::report(&daemon, &scope, args).await,
                    _ if daemon.turns.busy(scope.chat.id()) => ask(&daemon, &scope, args).await,
                    _ => Err(unavailable()),
                }
            } else {
                Err(unavailable())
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

fn unavailable() -> Error {
    Error::new(
        StatusCode::FORBIDDEN,
        "forbidden",
        "Tool is unavailable in this session",
    )
}

fn tools(kind: Kind) -> Vec<Value> {
    let ask = json!({"name":"ask_user","description":"Ask the user a question in this conversation, then end the turn.",
        "inputSchema":{"type":"object","required":["question"],"properties":{"question":{"type":"string"},"options":{"type":"array","items":{"type":"string"}}}}});
    let propose = json!({"name":"goal_propose","description":"Propose a goal: issues, checks and limits. The user starts it.",
        "inputSchema":{"type":"object","required":["title","issues"],"properties":{"title":{"type":"string"},
        "type":{"enum":["code","doc","research","decision","ops","data"]},
        "checks":{"type":"array","items":{"type":"object","required":["kind"],"properties":{"kind":{"enum":["command","http","review"]},
            "spec":{"type":"object","description":"command: {run (required), timeout_s}; http: {url (required), method, expect_status}; review: {agent}"}}}},
        "issues":{"type":"array","items":{"type":"object","required":["key","agent","title"],"properties":{"key":{"type":"string"},"agent":{"type":"string"},
            "kind":{"enum":["edit","review","read"]},"source":{"type":"string"},"title":{"type":"string"},"brief":{"type":"string"},
            "blocked_by":{"type":"array","items":{"type":"string"}}}}},
        "limits":{"type":"object","properties":{"minutes":{"type":"integer"},"tokens":{"type":"integer"}}}}}});
    let report = json!({"name":"issue_report","description":"Report the result of your issue before you end your turn.",
        "inputSchema":{"type":"object","required":["status","summary"],"properties":{"status":{"enum":["done","blocked"]},"summary":{"type":"string"},
        "reason":{"type":"string"},"verdict":{"enum":["approve","changes"]},
        "notes":{"type":"array","items":{"type":"object","required":["text"],"properties":{"file":{"type":"string"},"line":{"type":"integer"},"text":{"type":"string"}}}}}}});
    match kind {
        Kind::Session | Kind::Goals => vec![propose, ask],
        Kind::Issue => vec![report],
        Kind::Agent => vec![],
    }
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
