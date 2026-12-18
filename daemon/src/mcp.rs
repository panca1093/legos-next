use std::path::Path;
use std::sync::Weak;
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::http::{IntoResponse, Response};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::{
    Daemon,
    chat::{self, Chat, Kind},
    harness,
    http::{self, Error, Result, assert_etag, body, device, json_response, required, snapshot},
    hub,
    mcp_transport::Upstream,
    store::{self, field},
};

pub fn routes(route: &mut Router) {
    route.get("/gateway", gateway_status);
    route.put("/mcp-servers/{id}/sync/{harness}", sync_server);
    route.put("/skills/{slug}/sync/{harness}", sync_skill);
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
    let home = {
        let mut db = store::connection().await?;
        crate::home::is_home(&mut db, &scope.chat).await
    };
    let mut tools = if home {
        crate::draft::tools()
    } else {
        tools(scope.chat.kind)
    };
    tools.push(http::identity::tool());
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
            let memory = if let Some(turn) = daemon.turns.memory(scope.chat.id(), &scope.agent) {
                crate::memory::call(&daemon, &scope, &turn, name, args).await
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
                    "instructions_propose"
                        if daemon.turns.agent_running(scope.chat.id(), &scope.agent) =>
                    {
                        http::identity::propose(&daemon, &scope, args).await
                    }
                    "draft_propose" if daemon.turns.busy(scope.chat.id()) => {
                        crate::draft::propose(&daemon, &scope, args).await
                    }
                    "goal_propose" => crate::goal::propose(&daemon, &scope, args).await,
                    "issue_report" => crate::goal::report(&daemon, &scope, args).await,
                    "handoff" if daemon.turns.busy(scope.chat.id()) => {
                        crate::goal::handoff::offer_from_mcp(&daemon, &scope, args).await
                    }
                    "ask_user" if daemon.turns.busy(scope.chat.id()) => {
                        ask(&daemon, &scope, args).await
                    }
                    _ => Err(unavailable()),
                }
            } else if home {
                Err(Error::new(
                    StatusCode::FORBIDDEN,
                    "forbidden",
                    "The home chat can only propose drafts; nothing starts until the user accepts a card",
                ))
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
    let propose = json!({"name":"goal_propose","description":"Propose a goal: issues, checks and limits. The user starts it. Pass goal_id to edit an existing proposed goal in place. Use it for deep reviews and for work that changes files or ends in a PR; answer quick read-only requests directly. A review is one `review` issue. Do not add issues or checks that change anything the user did not ask for.",
        "inputSchema":{"type":"object","required":["title","issues"],"properties":{
        "goal_id":{"type":"string","description":"Optional id of an existing proposed goal to revise in place instead of creating a new one"},
        "title":{"type":"string"},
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
    let handoff = json!({"name":"handoff","description":"Offer to hand off work to another engine and optional model. Posts an offer card that the user must accept before any issue is created.",
        "inputSchema":{"type":"object","required":["engine","title","brief"],"properties":{
            "engine":{"type":"string","description":"Target engine id, key, or name"},
            "model":{"type":"string","description":"Optional model id advertised by the target engine"},
            "title":{"type":"string"},
            "brief":{"type":"string"}}}});
    let mut list = match kind {
        Kind::Session => vec![propose, ask, handoff],
        Kind::Issue => vec![report],
        Kind::Agent => vec![handoff],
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
            if !url::Url::parse(endpoint).is_ok_and(|u| {
                matches!(u.scheme(), "http" | "https")
                    && u.host_str().is_some()
                    && u.username().is_empty()
                    && u.password().is_none()
            }) {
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
        obj.remove("harness_sync");
        let has_authorization = obj
            .remove("sealed_authorization")
            .is_some_and(|value| value.is_string());
        obj.insert("has_authorization".into(), json!(has_authorization));
    }
    data
}

pub async fn enabled_acp_servers(
    db: &mut SqliteConnection,
    engine: &str,
    allow_http: bool,
    allow_sse: bool,
) -> Result<Vec<Value>> {
    let rows = store::list(db, "mcp_server", None).await?;
    let mut out = Vec::new();
    for srv in rows {
        if srv["enabled"] != true
            || srv["confirmed"] != true
            || srv["harness_sync"][engine].is_string()
            || srv["sealed_authorization"].is_string()
        {
            continue;
        }
        let name = field(&srv, "name");
        if name.eq_ignore_ascii_case("legos") {
            continue;
        }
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
    if name.eq_ignore_ascii_case("legos") {
        return Err(Error::invalid(
            "The name 'legos' is reserved for the built-in Legos MCP server",
        ));
    }
    let confirmed = matches!(transport, "http" | "sse");
    let id = store::id("mcs");
    let mut data = json!({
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
    apply_authorization(&daemon.config.data, &input, &mut data, false)?;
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
        let next_name = required(&input, "name", 128)?;
        if next_name.eq_ignore_ascii_case("legos") {
            return Err(Error::invalid(
                "The name 'legos' is reserved for the built-in Legos MCP server",
            ));
        }
        after["name"] = json!(next_name);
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
    apply_authorization(
        &daemon.config.data,
        &input,
        &mut after,
        endpoint_changed || transport_changed,
    )?;
    if (endpoint_changed
        || transport_changed
        || after["sealed_authorization"] != before["sealed_authorization"]
        || after["enabled"] != before["enabled"])
        && let Some(sync) = after["harness_sync"].as_object_mut()
    {
        for revision in sync.values_mut().filter(|revision| revision.is_string()) {
            *revision = json!(uuid::Uuid::new_v4().to_string());
        }
    }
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
    let (mut server, _) = store::get(&mut tx, "mcp_server", &id).await?;
    let mut cleanup_error = None;
    for name in harness::HARNESSES {
        if server["harness_sync"].get(name).is_some() && harness::supported(name) {
            if let Err(error) = write_harness_server(&daemon, name, &id, false) {
                cleanup_error = Some(error);
                server["harness_sync"][name] = json!(false);
            } else if let Some(sync) = server["harness_sync"].as_object_mut() {
                sync.remove(name);
            }
        }
    }
    if let Some(error) = cleanup_error {
        server["enabled"] = json!(false);
        store::save(&mut tx, &server).await?;
        hub::emit(&mut tx, "node", "mcp_server.updated", &server_view(server)).await?;
        tx.commit().await?;
        daemon.invalidate_peers();
        hub::notify(&daemon);
        return Err(Error::conflict(format!(
            "Server disabled at the node. Config cleanup failed: {error}. Retry delete after repairing the harness config."
        )));
    }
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
    let probe = tokio::time::timeout(Duration::from_secs(10), probe(&daemon.config.data, &server))
        .await
        .unwrap_or_else(|_| Err(anyhow::anyhow!("MCP server timed out")));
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

fn authorization_key(data: &Path) -> Result<ring::aead::LessSafeKey> {
    let key = std::fs::read(data.join("secret.key")).map_err(|_| Error::internal())?;
    let key = ring::aead::UnboundKey::new(&ring::aead::CHACHA20_POLY1305, &key)
        .map_err(|_| Error::internal())?;
    Ok(ring::aead::LessSafeKey::new(key))
}

fn seal_authorization(data: &Path, server: &str, plaintext: &str) -> Result<String> {
    use base64::Engine as _;
    use ring::aead::{Aad, Nonce};
    let mut nonce = [0_u8; 12];
    getrandom::fill(&mut nonce).map_err(|_| Error::internal())?;
    let mut ciphertext = plaintext.as_bytes().to_vec();
    authorization_key(data)?
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(server),
            &mut ciphertext,
        )
        .map_err(|_| Error::internal())?;
    Ok(base64::engine::general_purpose::STANDARD.encode([nonce.as_slice(), &ciphertext].concat()))
}

fn open_authorization(data: &Path, server: &str, sealed: &str) -> Result<String> {
    use base64::Engine as _;
    use ring::aead::{Aad, Nonce};
    let mut ciphertext = base64::engine::general_purpose::STANDARD
        .decode(sealed)
        .map_err(|_| Error::internal())?;
    let (nonce, body) = ciphertext
        .split_at_mut_checked(12)
        .ok_or_else(Error::internal)?;
    let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| Error::internal())?;
    let plaintext = authorization_key(data)?
        .open_in_place(nonce, Aad::from(server), body)
        .map_err(|_| Error::internal())?;
    String::from_utf8(plaintext.to_vec()).map_err(|_| Error::internal())
}

fn apply_authorization(
    data: &Path,
    input: &Value,
    server: &mut Value,
    endpoint_changed: bool,
) -> Result<()> {
    match input.get("authorization") {
        Some(Value::Null) => server["sealed_authorization"] = Value::Null,
        Some(Value::String(value)) if server["transport"] != "stdio" => {
            if value.is_empty()
                || value.len() > 8192
                || reqwest::header::HeaderValue::from_str(value).is_err()
            {
                return Err(Error::invalid("Invalid Authorization header"));
            }
            server["sealed_authorization"] =
                json!(seal_authorization(data, field(server, "id"), value)?);
        }
        Some(_) => {
            return Err(Error::invalid(
                "Authorization requires an HTTP or SSE server",
            ));
        }
        None if endpoint_changed => server["sealed_authorization"] = Value::Null,
        None => {}
    }
    Ok(())
}

pub fn gateway_revision<'a>(server: &'a Value, harness: &str) -> Option<&'a str> {
    if server["enabled"] == true && server["confirmed"] == true {
        server["harness_sync"][harness].as_str()
    } else {
        None
    }
}

fn sync_error(error: anyhow::Error) -> Error {
    Error::conflict(error.to_string())
}

fn write_harness_server(daemon: &Daemon, name: &str, id: &str, enabled: bool) -> Result<()> {
    let home = harness::default_home().map_err(sync_error)?;
    harness::sync_server(
        &home,
        name,
        id,
        daemon.config.port,
        &daemon.config.data,
        enabled,
    )
    .map_err(sync_error)
}

fn harness_state(
    name: &str,
    enabled: bool,
    available: bool,
    current: impl FnOnce() -> anyhow::Result<bool>,
) -> Value {
    let status = if !harness::supported(name) {
        "unsupported"
    } else if !enabled {
        "off"
    } else {
        match current() {
            Ok(false) => "drift",
            Ok(true) if available => "synced",
            Ok(true) | Err(_) => "unavailable",
        }
    };
    json!({"harness":name,"enabled":enabled,"status":status})
}

async fn gateway_status(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    device::auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let home = harness::default_home();
    let mut servers = serde_json::Map::new();
    for server in store::list(&mut tx, "mcp_server", None).await? {
        let id = field(&server, "id");
        let states: Vec<_> = harness::HARNESSES
            .into_iter()
            .map(|name| {
                if harness::supported(name) && server["harness_sync"][name] == false {
                    return json!({"harness":name,"enabled":false,"status":"drift"});
                }
                harness_state(
                    name,
                    server["harness_sync"][name].is_string(),
                    gateway_revision(&server, name).is_some(),
                    || {
                        harness::server_status(
                            home.as_ref().map_err(|e| anyhow::anyhow!("{e}"))?,
                            name,
                            id,
                            daemon.config.port,
                            &daemon.config.data,
                        )
                    },
                )
            })
            .collect();
        servers.insert(id.into(), json!(states));
    }
    let mut skills = serde_json::Map::new();
    let versions: Vec<(String, String)> = sqlx::query_as(
        "SELECT slug,hash FROM skill_versions WHERE seq IN (SELECT max(seq) FROM skill_versions GROUP BY slug)"
    ).fetch_all(&mut *tx).await?;
    for (slug, hash) in versions {
        let source = daemon.config.data.join("skills").join(&slug).join(hash);
        let on: Vec<String> =
            sqlx::query_scalar("SELECT harness FROM skill_harness_sync WHERE slug=?")
                .bind(&slug)
                .fetch_all(&mut *tx)
                .await?;
        let enabled = crate::skills::skill_enabled(&mut tx, &slug).await?;
        let states: Vec<_> = harness::HARNESSES
            .into_iter()
            .map(|name| {
                harness_state(name, on.iter().any(|h| h == name), enabled, || {
                    harness::skill_status(
                        home.as_ref().map_err(|e| anyhow::anyhow!("{e}"))?,
                        name,
                        &slug,
                        &source,
                    )
                })
            })
            .collect();
        skills.insert(slug, json!(states));
    }
    Ok(snapshot(
        json!({"servers":servers,"skills":skills}),
        seq,
        None,
    ))
}

fn sync_input(req: &Request, name: &str) -> Result<bool> {
    if !harness::supported(name) {
        return Err(Error::conflict("This harness is not supported yet"));
    }
    body(req)?["enabled"]
        .as_bool()
        .ok_or_else(|| Error::invalid("enabled must be a boolean"))
}

async fn sync_server(
    daemon: Inject<Daemon>,
    Params((id, name)): Params<(String, String)>,
    req: Request,
) -> Result<Response> {
    device::auth(req.headers()).await?;
    let enabled = sync_input(&req, &name)?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut server, _) = store::get(&mut tx, "mcp_server", &id).await?;
    if enabled && server["transport"] == "stdio" && server["confirmed"] != true {
        return Err(Error::conflict(
            "Confirm this stdio MCP server before syncing",
        ));
    }
    let cleanup_error = if enabled {
        write_harness_server(&daemon, &name, &id, true)?;
        if !server["harness_sync"][&name].is_string() {
            server["harness_sync"][&name] = json!(uuid::Uuid::new_v4().to_string());
        }
        None
    } else if server["harness_sync"].get(&name).is_some() {
        match write_harness_server(&daemon, &name, &id, false) {
            Ok(()) => {
                if let Some(sync) = server["harness_sync"].as_object_mut() {
                    sync.remove(&name);
                }
                None
            }
            Err(error) => {
                server["harness_sync"][&name] = json!(false);
                Some(error)
            }
        }
    } else {
        None
    };
    store::save(&mut tx, &server).await?;
    hub::emit(&mut tx, "node", "mcp_server.updated", &server_view(server)).await?;
    tx.commit().await?;
    daemon.invalidate_peers();
    hub::notify(&daemon);
    if let Some(error) = cleanup_error {
        return Err(Error::conflict(format!(
            "Server disabled for this harness. Config cleanup failed: {error}"
        )));
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn sync_skill(
    daemon: Inject<Daemon>,
    Params((slug, name)): Params<(String, String)>,
    req: Request,
) -> Result<Response> {
    device::auth(req.headers()).await?;
    let enabled = sync_input(&req, &name)?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (hash, trust): (String, String) = sqlx::query_as(
        "SELECT hash,trust FROM skill_versions WHERE slug=? ORDER BY seq DESC LIMIT 1",
    )
    .bind(&slug)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(Error::not_found)?;
    if enabled && (trust != "text" || !crate::skills::skill_enabled(&mut tx, &slug).await?) {
        return Err(Error::conflict(
            "Only enabled text skills can be installed into harnesses",
        ));
    }
    let source = daemon.config.data.join("skills").join(&slug).join(hash);
    let home = harness::default_home().map_err(sync_error)?;
    let peers: Vec<String> =
        sqlx::query_scalar("SELECT harness FROM skill_harness_sync WHERE slug=? AND harness!=?")
            .bind(&slug)
            .bind(&name)
            .fetch_all(&mut *tx)
            .await?;
    let shared = peers
        .iter()
        .any(|peer| harness::shares_skill_dir(&name, peer));
    if enabled || !shared {
        harness::sync_skill(&home, &name, &slug, enabled.then_some(source.as_path()))
            .map_err(sync_error)?;
    }
    if enabled {
        sqlx::query("INSERT OR IGNORE INTO skill_harness_sync(slug,harness) VALUES(?,?)")
            .bind(&slug)
            .bind(&name)
            .execute(&mut *tx)
            .await?;
    } else {
        sqlx::query("DELETE FROM skill_harness_sync WHERE slug=? AND harness=?")
            .bind(&slug)
            .bind(&name)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

pub async fn upstream(data: &Path, server: &Value) -> anyhow::Result<Upstream> {
    let authorization = server["sealed_authorization"]
        .as_str()
        .map(|sealed| open_authorization(data, field(server, "id"), sealed))
        .transpose()?;
    let endpoint = field(server, "endpoint");
    match field(server, "transport") {
        "stdio" => {
            let (program, args) = split_command(endpoint)?;
            Upstream::stdio(&program, &args)
        }
        transport => Upstream::http(endpoint, transport == "sse", authorization.as_deref()).await,
    }
}

async fn probe(data: &Path, server: &Value) -> anyhow::Result<Vec<String>> {
    let mut peer = upstream(data, server).await?;
    let protocol = if server["transport"] == "sse" {
        "2024-11-05"
    } else {
        "2025-03-26"
    };
    let init = peer.call(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "protocolVersion":protocol,"capabilities":{},"clientInfo":{"name":"studio","version":env!("CARGO_PKG_VERSION")}
    }})).await?;
    probe_result(server, &init)?;
    peer.call(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
        .await?;
    let response = peer
        .call(&json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}))
        .await?;
    peer.close().await;
    probe_result(server, &response)?;
    Ok(response["result"]["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect())
}

fn probe_result(server: &Value, reply: &Value) -> anyhow::Result<()> {
    if reply.get("result").is_some() {
        return Ok(());
    }
    let message = if server["sealed_authorization"].is_string() {
        "Upstream request failed"
    } else {
        reply["error"]["message"]
            .as_str()
            .unwrap_or("Upstream request failed")
    };
    anyhow::bail!("MCP error: {message}")
}

#[cfg(test)]
mod gateway_tests {
    use super::*;

    #[test]
    fn gateway_requires_current_toggle_and_confirmation() {
        let mut server = json!({
            "transport": "stdio", "enabled": true, "confirmed": false,
            "harness_sync": {"claude":"lease-1"}
        });
        assert!(gateway_revision(&server, "claude").is_none());
        server["confirmed"] = json!(true);
        assert_eq!(gateway_revision(&server, "claude"), Some("lease-1"));
        assert!(gateway_revision(&server, "codex").is_none());
        server["harness_sync"]["claude"] = Value::Null;
        assert!(gateway_revision(&server, "claude").is_none());
    }

    #[test]
    fn credentials_are_authenticated_and_bound_to_server() {
        let data = tempfile::tempdir().unwrap();
        std::fs::write(data.path().join("secret.key"), [4_u8; 32]).unwrap();
        let sealed = seal_authorization(data.path(), "mcs_a", "Bearer example").unwrap();
        assert!(!sealed.contains("example"));
        assert_eq!(
            open_authorization(data.path(), "mcs_a", &sealed).unwrap(),
            "Bearer example"
        );
        assert!(open_authorization(data.path(), "mcs_b", &sealed).is_err());
    }
}
