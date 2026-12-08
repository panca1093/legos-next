use std::process::Stdio;
use std::sync::Weak;
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::http::{IntoResponse, Response};
use laravel::prelude::*;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use crate::{
    Daemon,
    chat::{self, Chat, Kind},
    http::{self, Error, Result, assert_etag, body, device, json_response, required, snapshot},
    hub,
    store::{self, field},
};

pub fn routes(route: &mut Router) {
    route.get("/mcp-servers", list_servers);
    route.post("/mcp-servers", create_server);
    route.get("/mcp-servers/{id}", get_server);
    route.patch("/mcp-servers/{id}", update_server);
    route.delete("/mcp-servers/{id}", delete_server);
    route.post("/mcp-servers/{id}/confirm", confirm_server);
    route.post("/mcp-servers/{id}/test", test_server);
}

#[derive(Clone)]
pub struct Scope {
    pub chat: Chat,
    pub agent: String,
}

pub struct Lease {
    daemon: Weak<Daemon>,
    digest: Option<String>,
    pub servers: Value,
}
impl Lease {
    pub fn issue(
        daemon: &std::sync::Arc<Daemon>,
        scope: Scope,
        include_legos_http: bool,
        extra: Vec<Value>,
    ) -> Result<Self> {
        let mut servers = Vec::new();
        let digest = if include_legos_http {
            let token = device::token()?;
            let digest = device::hash(&token);
            daemon
                .mcp
                .lock()
                .map_err(|_| Error::internal())?
                .insert(digest.clone(), scope);
            let url = format!("http://127.0.0.1:{}/mcp", daemon.config.port);
            servers.push(json!({
                "type": "http",
                "name": "legos",
                "url": url,
                "headers": [{"name": "Authorization", "value": format!("Bearer {token}")}]
            }));
            Some(digest)
        } else {
            None
        };
        servers.extend(extra);
        Ok(Self {
            daemon: std::sync::Arc::downgrade(daemon),
            digest,
            servers: Value::Array(servers),
        })
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(digest) = &self.digest
            && let Some(daemon) = self.daemon.upgrade()
            && let Ok(mut scopes) = daemon.mcp.lock()
        {
            scopes.remove(digest);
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
            let allowed_tool = tools.iter().any(|tool| tool["name"] == name);
            let a2a = if memory.is_none() && allowed_tool && daemon.turns.busy(scope.chat.id()) {
                crate::a2a::call(&std::sync::Arc::from(daemon.clone()), &scope, name, args).await
            } else {
                None
            };
            let outcome = if let Some(outcome) = memory.or(a2a) {
                outcome
            } else if allowed_tool {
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
    let mut list = match kind {
        Kind::Session | Kind::Goals => vec![propose, ask],
        Kind::Issue => vec![report],
        Kind::Agent => vec![],
    };
    list.extend(crate::a2a::tools(kind));
    list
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

pub async fn pending_question(db: &mut SqliteConnection, chat: &Chat) -> Result<Option<Value>> {
    let mut pending = store::list(db, "question", Some(chat.id()))
        .await?
        .into_iter()
        .filter(|question| question["state"] == "pending");
    Ok(pending.next().filter(|_| pending.next().is_none()))
}

pub async fn answer_question(
    db: &mut SqliteConnection,
    mut question: Value,
    answer: &str,
) -> Result<String> {
    question["answer"] = json!(answer);
    question["state"] = json!("answered");
    store::save(db, &question).await?;
    hub::emit(db, "needs", "question.resolved", &question).await?;
    Ok(field(&question, "id").to_owned())
}

pub async fn questions(req: Request) -> Result<Response> {
    device::auth(req.headers()).await?;
    let session = crate::http::query(&req, "session_id");
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let mut rows: Vec<Value> = store::list(&mut tx, "question", session.as_deref())
        .await?
        .into_iter()
        .filter(|q| q["state"] == "pending")
        .collect();
    if session.is_none() {
        let now = store::now();
        rows.extend(
            store::list(&mut tx, "budget", None)
                .await?
                .into_iter()
                .filter(|card| {
                    card["state"] == "pending" && field(card, "resets_at") > now.as_str()
                }),
        );
        rows.extend(crate::a2a::pending_human_packets(&mut tx).await?);
    }
    Ok(http::snapshot(store::items(rows), seq, None))
}

fn split_command(input: &str) -> Result<(String, Vec<String>)> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut chars = input.chars().peekable();
    let mut quote: Option<char> = None;
    let mut in_token = false;
    while let Some(c) = chars.next() {
        match quote {
            Some(q) if c == q => quote = None,
            Some('"') if c == '\\' => {
                if let Some(next) = chars.next() {
                    current.push(next);
                } else {
                    return Err(Error::invalid("Unterminated escape in stdio command"));
                }
            }
            Some(_) => current.push(c),
            None => match c {
                '\'' | '"' => {
                    quote = Some(c);
                    in_token = true;
                }
                '\\' => {
                    if let Some(next) = chars.next() {
                        current.push(next);
                        in_token = true;
                    } else {
                        return Err(Error::invalid("Unterminated escape in stdio command"));
                    }
                }
                c if c.is_whitespace() => {
                    if in_token {
                        parts.push(std::mem::take(&mut current));
                        in_token = false;
                    }
                }
                _ => {
                    current.push(c);
                    in_token = true;
                }
            },
        }
    }
    if quote.is_some() {
        return Err(Error::invalid("Unterminated quote in stdio command"));
    }
    if in_token {
        parts.push(current);
    }
    if parts.is_empty() || parts[0].is_empty() {
        return Err(Error::invalid("Stdio endpoint must specify a command"));
    }
    let cmd = parts.remove(0);
    Ok((cmd, parts))
}

fn validate_endpoint(transport: &str, endpoint: &str) -> Result<()> {
    match transport {
        "http" | "sse" => {
            if !url::Url::parse(endpoint)
                .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
            {
                return Err(Error::invalid(
                    "HTTP/SSE endpoint must be a valid HTTP(S) URL",
                ));
            }
        }
        "stdio" => {
            split_command(endpoint)?;
        }
        _ => return Err(Error::invalid("transport must be stdio, http, or sse")),
    }
    Ok(())
}

fn compute_status(data: &Value) -> &'static str {
    if data["confirmed"] != true {
        "unconfirmed"
    } else if data["enabled"] != true {
        "paused"
    } else if data["last_error"].as_bool() == Some(true) {
        "error"
    } else {
        "connected"
    }
}

fn server_view(mut data: Value) -> Value {
    let status = compute_status(&data);
    data["status"] = json!(status);
    if let Some(obj) = data.as_object_mut() {
        obj.remove("last_error");
        obj.remove("confirmed_at");
    }
    data
}

pub async fn enabled_acp_servers(
    db: &mut SqliteConnection,
    allow_http: bool,
    allow_sse: bool,
) -> Result<Vec<Value>> {
    let rows = store::list(db, "mcp_server", None).await?;
    let mut out = Vec::new();
    for srv in rows {
        if srv["enabled"] != true || srv["confirmed"] != true {
            continue;
        }
        let name = field(&srv, "name");
        let transport = field(&srv, "transport");
        let endpoint = field(&srv, "endpoint");
        match transport {
            "http" if allow_http => {
                out.push(json!({
                    "type": "http",
                    "name": name,
                    "url": endpoint,
                    "headers": [],
                }));
            }
            "sse" if allow_sse => {
                out.push(json!({
                    "type": "sse",
                    "name": name,
                    "url": endpoint,
                    "headers": [],
                }));
            }
            "stdio" => {
                if let Ok((command, args)) = split_command(endpoint) {
                    out.push(json!({
                        "type": "stdio",
                        "name": name,
                        "command": command,
                        "args": args,
                        "env": [],
                    }));
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

async fn list_servers(req: Request) -> Result<Response> {
    device::auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let rows = store::list(&mut tx, "mcp_server", None)
        .await?
        .into_iter()
        .map(server_view)
        .collect();
    Ok(snapshot(store::items(rows), seq, None))
}

async fn get_server(Params(id): Params<String>, req: Request) -> Result<Response> {
    device::auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let (data, version) = store::get(&mut tx, "mcp_server", &id).await?;
    Ok(snapshot(server_view(data), seq, Some(version)))
}

async fn create_server(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    device::auth(req.headers()).await?;
    let input = body(&req)?;
    let name = required(&input, "name", 128)?;
    let transport = required(&input, "transport", 16)?;
    let endpoint = required(&input, "endpoint", 4096)?;
    validate_endpoint(transport, endpoint)?;
    let description = input["description"].as_str().unwrap_or("").trim();
    if description.chars().count() > 500 {
        return Err(Error::invalid("description must be at most 500 characters"));
    }
    let enabled = input["enabled"].as_bool().unwrap_or(true);
    let confirmed = matches!(transport, "http" | "sse");
    let id = store::id("mcs");
    let data = json!({
        "id": id,
        "name": name,
        "transport": transport,
        "endpoint": endpoint,
        "description": description,
        "enabled": enabled,
        "confirmed": confirmed,
        "confirmed_at": if confirmed { json!(store::now()) } else { Value::Null },
        "latency_ms": Value::Null,
        "tools": [],
        "last_error": false,
        "created_at": store::now(),
    });
    let view = server_view(data.clone());
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    store::add(&mut tx, "mcp_server", "", &data).await?;
    store::record_activity(
        &mut tx,
        "",
        "you",
        "mcp_server.created",
        "mcp_server",
        &id,
        Some(&json!({"name": name, "transport": transport})),
    )
    .await?;
    hub::emit(&mut tx, "node", "mcp_server.updated", &view).await?;
    tx.commit().await?;
    daemon.invalidate_peers();
    hub::notify(&daemon);
    let mut res = json_response(StatusCode::CREATED, view);
    if let Ok(val) = axum::http::HeaderValue::from_str(&http::etag(1)) {
        res.headers_mut().insert("etag", val);
    }
    Ok(res)
}

async fn update_server(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    device::auth(req.headers()).await?;
    let input = body(&req)?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (before, version) = store::get(&mut tx, "mcp_server", &id).await?;
    assert_etag(req.headers(), version)?;
    let mut after = before.clone();
    if input.get("name").is_some() {
        after["name"] = json!(required(&input, "name", 128)?);
    }
    if input.get("transport").is_some() {
        after["transport"] = json!(required(&input, "transport", 16)?);
    }
    if input.get("endpoint").is_some() {
        after["endpoint"] = json!(required(&input, "endpoint", 4096)?);
    }
    if let Some(desc) = input.get("description") {
        let s = desc
            .as_str()
            .ok_or_else(|| Error::invalid("description must be a string"))?
            .trim();
        if s.chars().count() > 500 {
            return Err(Error::invalid("description must be at most 500 characters"));
        }
        after["description"] = json!(s);
    }
    if let Some(enabled) = input.get("enabled") {
        if !enabled.is_boolean() {
            return Err(Error::invalid("enabled must be a boolean"));
        }
        after["enabled"] = enabled.clone();
    }
    let transport = field(&after, "transport").to_owned();
    let endpoint = field(&after, "endpoint").to_owned();
    validate_endpoint(&transport, &endpoint)?;
    let endpoint_changed = after["endpoint"] != before["endpoint"];
    let transport_changed = after["transport"] != before["transport"];
    if transport == "stdio" && (endpoint_changed || transport_changed) {
        after["confirmed"] = json!(false);
        after["confirmed_at"] = Value::Null;
        after["latency_ms"] = Value::Null;
        after["tools"] = json!([]);
        after["last_error"] = json!(false);
    } else if matches!(transport.as_str(), "http" | "sse")
        && (endpoint_changed || transport_changed)
    {
        after["confirmed"] = json!(true);
        after["confirmed_at"] = json!(store::now());
        after["latency_ms"] = Value::Null;
        after["tools"] = json!([]);
        after["last_error"] = json!(false);
    }
    store::save(&mut tx, &after).await?;
    let view = server_view(after);
    store::record_activity(
        &mut tx,
        "",
        "you",
        "mcp_server.updated",
        "mcp_server",
        &id,
        Some(&json!({"name": view["name"], "enabled": view["enabled"]})),
    )
    .await?;
    hub::emit(&mut tx, "node", "mcp_server.updated", &view).await?;
    let seq = store::head(&mut tx).await?;
    tx.commit().await?;
    daemon.invalidate_peers();
    hub::notify(&daemon);
    Ok(snapshot(view, seq, Some(version + 1)))
}

async fn delete_server(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    device::auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    store::get(&mut tx, "mcp_server", &id).await?;
    sqlx::query("DELETE FROM entities WHERE id = ? AND kind = 'mcp_server'")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    store::record_activity(
        &mut tx,
        "",
        "you",
        "mcp_server.deleted",
        "mcp_server",
        &id,
        None,
    )
    .await?;
    hub::emit(
        &mut tx,
        "node",
        "mcp_server.updated",
        &json!({"server_id": id, "deleted": true}),
    )
    .await?;
    tx.commit().await?;
    daemon.invalidate_peers();
    hub::notify(&daemon);
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn confirm_server(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    device::auth(req.headers()).await?;
    let input = body(&req)?;
    let expected_endpoint = required(&input, "endpoint", 4096)?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut data, version) = store::get(&mut tx, "mcp_server", &id).await?;
    assert_etag(req.headers(), version)?;
    if field(&data, "endpoint") != expected_endpoint {
        return Err(Error::conflict(
            "MCP server command changed since it was displayed; reload and confirm again",
        ));
    }
    if let Some(expected_transport) = input["transport"].as_str()
        && field(&data, "transport") != expected_transport
    {
        return Err(Error::conflict(
            "MCP server transport changed since it was displayed; reload and confirm again",
        ));
    }
    data["confirmed"] = json!(true);
    data["confirmed_at"] = json!(store::now());
    store::save(&mut tx, &data).await?;
    let view = server_view(data);
    store::record_activity(
        &mut tx,
        "",
        "you",
        "mcp_server.updated",
        "mcp_server",
        &id,
        Some(&json!({"confirmed": true, "endpoint": expected_endpoint})),
    )
    .await?;
    hub::emit(&mut tx, "node", "mcp_server.updated", &view).await?;
    let seq = store::head(&mut tx).await?;
    tx.commit().await?;
    daemon.invalidate_peers();
    hub::notify(&daemon);
    Ok(snapshot(view, seq, Some(version + 1)))
}

async fn test_server(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    device::auth(req.headers()).await?;
    let server = {
        let mut db = store::connection().await?;
        store::get(&mut db, "mcp_server", &id).await?.0
    };
    if server["transport"] == "stdio" && server["confirmed"] != true {
        return Err(Error::new(
            StatusCode::CONFLICT,
            "confirmation_required",
            "Confirm this stdio MCP server command before testing",
        ));
    }
    let started = Instant::now();
    let probe = match field(&server, "transport") {
        "stdio" => probe_stdio(field(&server, "endpoint")).await,
        "http" => probe_http(field(&server, "endpoint")).await,
        "sse" => probe_sse(field(&server, "endpoint")).await,
        _ => Err(anyhow::anyhow!("Unsupported MCP transport")),
    };
    let latency_ms = started.elapsed().as_millis() as i64;
    let (ok, tools, error_text) = match probe {
        Ok(tools) => (true, tools, None),
        Err(err) => (false, vec![], Some(err.to_string())),
    };
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut current, _) = store::get(&mut tx, "mcp_server", &id).await?;
    current["latency_ms"] = json!(latency_ms);
    current["tools"] = json!(tools);
    current["last_error"] = json!(!ok);
    store::save(&mut tx, &current).await?;
    let view = server_view(current);
    let status = field(&view, "status").to_owned();
    hub::emit(&mut tx, "node", "mcp_server.updated", &view).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    let mut reply = json!({
        "ok": ok,
        "status": status,
        "latency_ms": latency_ms,
        "tools": tools,
    });
    if let Some(err) = error_text {
        reply["error"] = json!(err);
    }
    Ok(json_response(StatusCode::OK, reply))
}

async fn probe_stdio(endpoint: &str) -> anyhow::Result<Vec<String>> {
    let (program, args) = split_command(endpoint).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut cmd = Command::new(&program);
    cmd.args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    for (key, _) in std::env::vars_os() {
        let name = key.to_string_lossy();
        if name.starts_with("FACTORY_")
            || matches!(
                name.as_ref(),
                "GH_TOKEN" | "GITHUB_TOKEN" | "GH_ENTERPRISE_TOKEN" | "GITHUB_ENTERPRISE_TOKEN"
            )
        {
            cmd.env_remove(key);
        }
    }
    let mut child = cmd.spawn()?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| anyhow::anyhow!("missing stdin"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| anyhow::anyhow!("missing stdout"))?;
    let mut lines = BufReader::new(stdout).lines();

    let res = tokio::time::timeout(Duration::from_secs(10), async {
        let init = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": {"name": "legos", "version": env!("CARGO_PKG_VERSION")}
            }
        });
        stdin.write_all(format!("{init}\n").as_bytes()).await?;
        stdin.flush().await?;
        read_rpc_response(&mut lines, 1).await?;

        let notif = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        stdin.write_all(format!("{notif}\n").as_bytes()).await?;
        let list = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}});
        stdin.write_all(format!("{list}\n").as_bytes()).await?;
        stdin.flush().await?;
        let tools_res = read_rpc_response(&mut lines, 2).await?;
        anyhow::Ok(extract_tools(&tools_res))
    })
    .await;
    let _ = child.kill().await;
    res.map_err(|_| anyhow::anyhow!("MCP stdio server timed out"))?
}

async fn read_rpc_response(
    lines: &mut tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
    want_id: i64,
) -> anyhow::Result<Value> {
    while let Some(line) = lines.next_line().await? {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(frame) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if frame["id"].as_i64() == Some(want_id)
            || frame["id"].as_str().and_then(|s| s.parse::<i64>().ok()) == Some(want_id)
        {
            if let Some(err) = frame.get("error") {
                anyhow::bail!(
                    "MCP error: {}",
                    err["message"].as_str().unwrap_or("unknown error")
                );
            }
            return Ok(frame["result"].clone());
        }
    }
    anyhow::bail!("MCP stdio server closed stdout")
}

async fn probe_http(endpoint: &str) -> anyhow::Result<Vec<String>> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()?;
    let init = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": {"name": "legos", "version": env!("CARGO_PKG_VERSION")}
        }
    });
    let resp = client
        .post(endpoint)
        .header("Accept", "application/json, text/event-stream")
        .json(&init)
        .send()
        .await?;
    if !resp.status().is_success() {
        anyhow::bail!("HTTP {}", resp.status());
    }
    let session_id = resp
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(ToOwned::to_owned);
    let _ = parse_mcp_http_body(&resp.text().await?)?;

    let mut notif = client
        .post(endpoint)
        .header("Accept", "application/json, text/event-stream")
        .json(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    if let Some(sid) = &session_id {
        notif = notif.header("Mcp-Session-Id", sid);
    }
    let notif_resp = notif.send().await?;
    if !notif_resp.status().is_success() {
        anyhow::bail!("HTTP {} on notifications/initialized", notif_resp.status());
    }

    let mut req = client
        .post(endpoint)
        .header("Accept", "application/json, text/event-stream")
        .json(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}}));
    if let Some(sid) = &session_id {
        req = req.header("Mcp-Session-Id", sid);
    }
    let list_resp = req.send().await?;
    if !list_resp.status().is_success() {
        anyhow::bail!("HTTP {}", list_resp.status());
    }
    let result = parse_mcp_http_body(&list_resp.text().await?)?;
    Ok(extract_tools(&result))
}

struct SseReader {
    resp: reqwest::Response,
    buf: String,
    event_name: String,
    data_lines: Vec<String>,
}

impl SseReader {
    fn new(resp: reqwest::Response) -> Self {
        Self {
            resp,
            buf: String::new(),
            event_name: String::new(),
            data_lines: Vec::new(),
        }
    }

    async fn next_event(&mut self) -> anyhow::Result<Option<(String, String)>> {
        loop {
            while let Some(pos) = self.buf.find('\n') {
                let mut line = self.buf.drain(..=pos).collect::<String>();
                if line.ends_with('\n') {
                    line.pop();
                }
                if line.ends_with('\r') {
                    line.pop();
                }
                if line.is_empty() {
                    if !self.data_lines.is_empty() {
                        let ev = if self.event_name.is_empty() {
                            "message".to_owned()
                        } else {
                            std::mem::take(&mut self.event_name)
                        };
                        let data = std::mem::take(&mut self.data_lines).join("\n");
                        return Ok(Some((ev, data)));
                    }
                    self.event_name.clear();
                    continue;
                }
                if line.starts_with(':') {
                    continue;
                }
                if let Some(rest) = line.strip_prefix("event:") {
                    self.event_name = rest.trim().to_owned();
                } else if let Some(rest) = line.strip_prefix("data:") {
                    self.data_lines
                        .push(rest.strip_prefix(' ').unwrap_or(rest).to_owned());
                }
            }
            match self.resp.chunk().await? {
                Some(chunk) => self.buf.push_str(&String::from_utf8_lossy(&chunk)),
                None => {
                    if !self.data_lines.is_empty() {
                        let ev = if self.event_name.is_empty() {
                            "message".to_owned()
                        } else {
                            std::mem::take(&mut self.event_name)
                        };
                        let data = std::mem::take(&mut self.data_lines).join("\n");
                        return Ok(Some((ev, data)));
                    }
                    return Ok(None);
                }
            }
        }
    }

    async fn read_rpc_response(&mut self, want_id: i64) -> anyhow::Result<Value> {
        while let Some((event, data)) = self.next_event().await? {
            if event != "message" {
                continue;
            }
            let Ok(frame) = serde_json::from_str::<Value>(data.trim()) else {
                continue;
            };
            if frame["id"].as_i64() == Some(want_id)
                || frame["id"].as_str().and_then(|s| s.parse::<i64>().ok()) == Some(want_id)
            {
                if let Some(err) = frame.get("error") {
                    anyhow::bail!(
                        "MCP error: {}",
                        err["message"].as_str().unwrap_or("unknown error")
                    );
                }
                return Ok(frame["result"].clone());
            }
        }
        anyhow::bail!("MCP SSE stream closed before response {want_id}")
    }
}

async fn probe_sse(endpoint: &str) -> anyhow::Result<Vec<String>> {
    tokio::time::timeout(Duration::from_secs(10), async {
        let client = reqwest::Client::new();
        let stream_resp = client
            .get(endpoint)
            .header("Accept", "text/event-stream")
            .send()
            .await?;
        if !stream_resp.status().is_success() {
            anyhow::bail!("HTTP {} on SSE stream", stream_resp.status());
        }
        let mut reader = SseReader::new(stream_resp);
        let post_target = loop {
            let Some((event, data)) = reader.next_event().await? else {
                anyhow::bail!("SSE stream closed before endpoint event");
            };
            if event == "endpoint" && !data.trim().is_empty() {
                break data.trim().to_owned();
            }
        };
        let base_url = url::Url::parse(endpoint)?;
        let post_url = base_url.join(&post_target)?.to_string();

        let init = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": {"name": "legos", "version": env!("CARGO_PKG_VERSION")}
            }
        });
        let init_resp = client.post(&post_url).json(&init).send().await?;
        if !init_resp.status().is_success() {
            anyhow::bail!("HTTP {} on SSE initialize", init_resp.status());
        }
        let init_body = init_resp.text().await?;
        match try_parse_mcp_http_body(&init_body, Some(1)) {
            RpcBody::Result(_) => {}
            RpcBody::Error(msg) => anyhow::bail!("MCP error: {msg}"),
            RpcBody::None => {
                reader.read_rpc_response(1).await?;
            }
        }

        let notif_resp = client
            .post(&post_url)
            .json(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
            .send()
            .await?;
        if !notif_resp.status().is_success() {
            anyhow::bail!(
                "HTTP {} on SSE notifications/initialized",
                notif_resp.status()
            );
        }

        let list_resp = client
            .post(&post_url)
            .json(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}}))
            .send()
            .await?;
        if !list_resp.status().is_success() {
            anyhow::bail!("HTTP {} on SSE tools/list", list_resp.status());
        }
        let list_body = list_resp.text().await?;
        let result = match try_parse_mcp_http_body(&list_body, Some(2)) {
            RpcBody::Result(val) => val,
            RpcBody::Error(msg) => anyhow::bail!("MCP error: {msg}"),
            RpcBody::None => reader.read_rpc_response(2).await?,
        };
        anyhow::Ok(extract_tools(&result))
    })
    .await
    .map_err(|_| anyhow::anyhow!("MCP SSE probe timed out"))?
}

enum RpcBody {
    Result(Value),
    Error(String),
    None,
}

fn match_rpc_frame(frame: &Value, want_id: Option<i64>) -> Option<RpcBody> {
    let has_result = frame.get("result").is_some();
    let has_error = frame.get("error").is_some();
    if !has_result && !has_error {
        return None;
    }
    if let Some(id) = want_id {
        let id_matches = frame["id"].as_i64() == Some(id)
            || frame["id"].as_str().and_then(|s| s.parse::<i64>().ok()) == Some(id);
        let null_error_id = has_error && frame["id"].is_null();
        if !id_matches && !null_error_id {
            return None;
        }
    }
    if let Some(err) = frame.get("error") {
        return Some(RpcBody::Error(
            err["message"]
                .as_str()
                .unwrap_or("unknown error")
                .to_owned(),
        ));
    }
    Some(RpcBody::Result(frame["result"].clone()))
}

fn try_parse_mcp_http_body(body: &str, want_id: Option<i64>) -> RpcBody {
    let trimmed = body.trim();
    if trimmed.starts_with('{') {
        if let Ok(frame) = serde_json::from_str::<Value>(trimmed)
            && let Some(parsed) = match_rpc_frame(&frame, want_id)
        {
            return parsed;
        }
        return RpcBody::None;
    }
    for line in body.lines() {
        if let Some(data) = line.strip_prefix("data:") {
            let data = data.trim();
            if data.starts_with('{')
                && let Ok(frame) = serde_json::from_str::<Value>(data)
                && let Some(parsed) = match_rpc_frame(&frame, want_id)
            {
                return parsed;
            }
        }
    }
    RpcBody::None
}

fn parse_mcp_http_body(body: &str) -> anyhow::Result<Value> {
    match try_parse_mcp_http_body(body, None) {
        RpcBody::Result(val) => Ok(val),
        RpcBody::Error(msg) => anyhow::bail!("MCP error: {msg}"),
        RpcBody::None => anyhow::bail!("Invalid MCP HTTP/SSE response"),
    }
}

fn extract_tools(result: &Value) -> Vec<String> {
    result["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| t["name"].as_str().map(ToOwned::to_owned))
        .collect()
}
