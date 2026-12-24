use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Weak;
use std::time::Duration;

use axum::http::StatusCode;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::http::{IntoResponse, Response};
use laravel::prelude::*;
use serde_json::{Value, json};

use application::connections::ports::{Adapters, Node, Upstreams};
use application::connections::{Connections, New};
use domain::connections::Scope as Grants;
use domain::connections::servers::{Provenance, Server};
use infrastructure::connections::record::{self, Record};
use infrastructure::connections::{HarnessConfigs, NodeSecrets, secrets};
use infrastructure::db::SqliteDatabase;

use crate::{
    Daemon,
    chat::{self, Chat, Kind},
    harness,
    http::{self, Error, Result, body, json_response, snapshot},
    hub,
    hub::{ActivityLog, Running},
    mcp_gateway,
    mcp_transport::Upstream,
    security,
    store::{self, field},
};

pub struct Legacy;

impl Adapters for Legacy {
    type Db = SqliteDatabase<ActivityLog>;
    type Secrets = NodeSecrets;
    type Harness = HarnessConfigs;
    type Upstreams = Reach;
    type Node = Running;
}

/// Asks servers on the way that the gateway takes, and signs out, until sign-in has moved.
pub struct Reach(std::path::PathBuf);

impl Upstreams for Reach {
    fn is_web_address(&self, address: &str) -> bool {
        infrastructure::connections::is_web_address(address)
    }
    fn is_header_name(&self, name: &str) -> bool {
        infrastructure::connections::is_header_name(name)
    }
    fn is_header_value(&self, value: &str) -> bool {
        infrastructure::connections::is_header_value(value)
    }
    async fn probe(&self, server: &Server) -> std::result::Result<Vec<String>, String> {
        let stored = json!(Record::of(server, None));
        tokio::time::timeout(Duration::from_secs(10), probe(&self.0, &stored))
            .await
            .unwrap_or_else(|_| Err(anyhow::anyhow!("MCP server timed out")))
            .map_err(|error| error.to_string())
    }
    async fn sign_out(&self, id: &str) {
        let _ = crate::mcp_oauth::sign_out(&self.0, id).await;
    }
}

impl Node for Running {
    fn restart_engines(&self) {
        self.0.invalidate_peers();
    }
}

pub fn cases(daemon: Arc<Daemon>) -> Connections<Legacy> {
    let data = daemon.config.data.clone();
    Connections {
        db: SqliteDatabase {
            activity: ActivityLog,
        },
        secrets: NodeSecrets(data.clone()),
        harness: HarnessConfigs {
            data: data.clone(),
            port: daemon.config.port,
        },
        upstreams: Reach(data),
        node: Running(daemon),
        clock: now,
    }
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

pub fn routes(route: &mut Router) {
    route.get("/gateway", gateway_status);
    route.get("/agents/{agent_id}/capabilities", agent_capabilities);
    route.put("/skills/{slug}/install/{harness}", sync_skill);
    route.put("/skills/{slug}/sync/{harness}", sync_skill);
    route.post("/mcp-servers", create_server);
    api::connections::routes::<Legacy>(route);
}

#[derive(Clone)]
pub struct Scope {
    pub chat: Chat,
    pub agent: String,
}

pub struct Lease {
    daemon: Weak<Daemon>,
    digest: Option<String>,
    gateway: Vec<String>,
    pub servers: Value,
}
impl Lease {
    pub fn issue(
        daemon: &std::sync::Arc<Daemon>,
        scope: Scope,
        include_legos_http: bool,
        extra: Vec<Value>,
        engine: &str,
    ) -> Result<Self> {
        let mut servers = Vec::new();
        let mut gateway = Vec::new();
        let digest = if include_legos_http {
            let token = security::token()?;
            let digest = security::hash(&token);
            daemon
                .mcp
                .lock()
                .map_err(|_| Error::internal())?
                .insert(digest.clone(), scope.clone());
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
        for entry in extra {
            let Some(server) = entry["gateway"].as_str() else {
                servers.push(entry);
                continue;
            };
            let token = security::token()?;
            let digest = security::hash(&token);
            mcp_gateway::register(
                digest.clone(),
                mcp_gateway::Grant {
                    scope: scope.clone(),
                    server: server.into(),
                    harness: harness_of(engine).map(str::to_owned),
                },
            );
            gateway.push(digest);
            let port = daemon.config.port;
            servers.push(if entry["mode"] == "http" {
                json!({
                    "type": "http", "name": entry["name"],
                    "url": format!("http://127.0.0.1:{port}/mcp/s/{server}"),
                    "headers": [{"name": "Authorization", "value": format!("Bearer {token}")}]
                })
            } else {
                let exe = std::env::current_exe().map_err(|_| Error::internal())?;
                json!({
                    "type": "stdio", "name": entry["name"],
                    "command": exe.to_string_lossy(), "args": ["mcp-proxy", server],
                    "env": [
                        {"name": "STUDIO_MCP_TOKEN", "value": token},
                        {"name": "STUDIO_MCP_PORT", "value": port.to_string()}
                    ]
                })
            });
        }
        Ok(Self {
            daemon: std::sync::Arc::downgrade(daemon),
            digest,
            gateway,
            servers: Value::Array(servers),
        })
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        mcp_gateway::revoke(&self.gateway);
        if let Some(digest) = &self.digest
            && let Some(daemon) = self.daemon.upgrade()
            && let Ok(mut scopes) = daemon.mcp.lock()
        {
            scopes.remove(digest);
        }
    }
}

pub async fn handle(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    let scope = security::bearer(req.headers())
        .and_then(|token| daemon.mcp.lock().ok()?.get(&security::hash(token)).cloned())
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
    // The user already approved a handoff's brief, so its session does the work itself.
    if !scope.chat.data["handoff_id"].is_null() {
        tools.retain(|tool| tool["name"] != "goal_propose");
    }
    tools.push(api::agents::tool());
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
                tools.extend(api::memory::tools());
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
                        crate::agents::propose(&daemon, &scope, args).await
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
    let handoff = json!({"name":"handoff","description":"Offer to hand off separate work to another agent. Pass exactly one of agent, new_agent or engine. Posts an offer card; nothing starts until the user accepts it, and accepting opens a new session led by that agent in its own branch, which cannot see unmerged work.",
        "inputSchema":{"type":"object","required":["title","summary","brief","reason"],"properties":{
            "agent":{"type":"string","description":"Name or id of an existing agent"},
            "new_agent":{"type":"object","required":["name","purpose","engine"],"properties":{
                "name":{"type":"string"},"purpose":{"type":"string","description":"At most 80 characters"},
                "engine":{"type":"string","description":"Engine id, key, or name"}}},
            "engine":{"type":"string","description":"Engine id, key, or name, when no particular agent is needed"},
            "model":{"type":"string","description":"Optional model id advertised by the target engine"},
            "title":{"type":"string"},
            "summary":{"type":"string","description":"One sentence for the user: what is handed off"},
            "reason":{"type":"string","description":"Why this agent"},
            "brief":{"type":"string","description":"The full instruction for the agent; it sees nothing else from this chat"}}}});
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
    Ok(domain::connections::servers::split_command(input)?)
}

#[derive(Clone, Copy)]
pub(crate) struct Negotiated {
    pub http: bool,
    pub skill_dirs: bool,
}

static NEGOTIATED: std::sync::Mutex<Option<std::collections::HashMap<String, Negotiated>>> =
    std::sync::Mutex::new(None);

pub(crate) fn remember_negotiated(engine: &str, negotiated: Negotiated) {
    if let Ok(mut map) = NEGOTIATED.lock() {
        map.get_or_insert_default()
            .insert(engine.into(), negotiated);
    }
}

pub(crate) fn negotiated(engine: &str) -> Option<Negotiated> {
    NEGOTIATED.lock().ok()?.as_ref()?.get(engine).copied()
}

pub(crate) struct Selection {
    pub servers: Vec<Value>,
    pub skills: Vec<crate::skills::SkillRef>,
    pub items: Vec<Value>,
    pub revision: String,
}

pub(crate) fn harness_of(engine: &str) -> Option<&str> {
    [
        "claude",
        "codex",
        "gemini",
        "antigravity",
        "pi",
        "opencode",
        "kimi",
        "copilot",
    ]
    .into_iter()
    .find(|name| *name == engine)
}

/// Skill-directory support checked for each engine (g12-plan §2); `None` means unverified.
fn known_skill_dirs(harness: Option<&str>) -> Option<bool> {
    match harness? {
        "claude" | "codex" | "antigravity" | "opencode" => Some(true),
        "gemini" => Some(false),
        _ => None,
    }
}

/// One selection feeds both the session and GET /agents/{id}/capabilities.
pub(crate) async fn select(
    db: &mut SqliteConnection,
    data: &Path,
    engine: &str,
    agent: &str,
    chat_kind: &str,
    negotiated: Option<Negotiated>,
) -> Result<Selection> {
    let harness = harness_of(engine);
    let mut servers = Vec::new();
    let mut items = Vec::new();
    let mut revision = Vec::new();
    for srv in store::list(db, "mcp_server", None).await? {
        let name = field(&srv, "name");
        if name.eq_ignore_ascii_case("legos") {
            continue;
        }
        let installed: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM harness_ledger WHERE kind='server' AND id=? AND harness=?)",
        )
        .bind(field(&srv, "id"))
        .bind(engine)
        .fetch_one(&mut *db)
        .await?;
        let (delivery, reason, entry) = classify(&srv, harness, agent, negotiated, installed);
        let mut item = json!({
            "kind": "server", "name": name, "origin": "managed", "delivery": delivery,
            "managed": {"kind": "server", "id": field(&srv, "id")},
        });
        if let Some(reason) = reason {
            item["reason"] = json!(reason);
        }
        let policy = tool_policy(&srv, agent);
        item["tool_policy"] = policy.as_ref().map_or(json!("all"), |list| json!(list));
        if let (Some(list), "gateway_http" | "gateway_stdio") = (&policy, delivery) {
            item["tools"] = json!(list);
        }
        revision.push(json!([
            field(&srv, "id"),
            name,
            field(&srv, "transport"),
            field(&srv, "endpoint"),
            delivery,
            policy,
            srv["sealed_authorization"],
            srv["sealed_headers"],
            srv["sealed_env"],
        ]));
        servers.extend(entry);
        items.push(item);
    }
    let skills = crate::skills::agent_skills_for(db, agent, harness).await?;
    let dirs = negotiated
        .map(|n| n.skill_dirs)
        .or_else(|| known_skill_dirs(harness));
    for skill in &skills {
        let private =
            crate::skills::skill_policy(db, &skill.slug).await?["private_agent_id"] == agent;
        let installed: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM harness_ledger WHERE kind='skill' AND id=? AND harness=?)",
        )
        .bind(&skill.slug)
        .bind(engine)
        .fetch_one(&mut *db)
        .await?;
        let (delivery, reason) = if !skill.enabled {
            ("omitted", Some("Turned off"))
        } else if !skill.delivered() {
            ("omitted", Some("Waiting for confirmation"))
        } else if installed {
            (
                "harness_install",
                Some("Installed in the harness's own skills folder"),
            )
        } else {
            match dirs {
                Some(true) => ("session_skills", None),
                Some(false) => (
                    "omitted",
                    Some("This harness needs an explicit skill install"),
                ),
                None => (
                    "uncertain",
                    Some("Skill directory support is not verified for this harness"),
                ),
            }
        };
        let mut item = json!({
            "kind": "skill", "name": skill.name,
            "origin": if private { "private" } else { "managed" }, "delivery": delivery,
        });
        if !private {
            item["managed"] = json!({"kind": "skill", "id": skill.slug});
        }
        if let Some(reason) = reason {
            item["reason"] = json!(reason);
        }
        if delivery == "session_skills" {
            item["skill_directory"] =
                json!(data.join("skills").join(&skill.slug).join(&skill.hash));
        }
        revision.push(json!([skill.slug, skill.hash, delivery]));
        items.push(item);
    }
    let legos = match negotiated.map(|n| n.http) {
        Some(false) => (
            "omitted",
            Some("This engine does not accept HTTP session servers"),
        ),
        Some(true) => ("builtin", None),
        None => (
            "uncertain",
            Some("HTTP session support is not negotiated yet"),
        ),
    };
    let mut legos_tools = if chat_kind == "home" {
        crate::draft::tools()
    } else {
        tools(match chat_kind {
            "session" => Kind::Session,
            "issue" => Kind::Issue,
            _ => Kind::Agent,
        })
    };
    legos_tools.push(api::agents::tool());
    if crate::memory::memory_on(db, agent).await {
        legos_tools.extend(api::memory::tools());
    }
    let mut legos_item = json!({
        "kind": "legos", "name": "legos", "origin": "builtin", "delivery": legos.0,
        "tools": legos_tools.iter().filter_map(|tool| tool["name"].as_str()).collect::<Vec<_>>(),
    });
    if let Some(reason) = legos.1 {
        legos_item["reason"] = json!(reason);
    }
    items.insert(0, legos_item);
    Ok(Selection {
        servers,
        skills,
        items,
        revision: security::hash(&Value::Array(revision).to_string()),
    })
}

fn classify(
    srv: &Value,
    harness: Option<&str>,
    agent: &str,
    negotiated: Option<Negotiated>,
    installed: bool,
) -> (&'static str, Option<&'static str>, Option<Value>) {
    let name = field(srv, "name");
    let endpoint = field(srv, "endpoint");
    if srv["enabled"] != true {
        return ("omitted", Some("Turned off"), None);
    }
    if srv["confirmed"] != true {
        return ("omitted", Some("Waiting for confirmation"), None);
    }
    if !scope_allows(&srv["scope"], harness, agent) {
        return (
            "omitted",
            Some("Not allowed for this agent or harness"),
            None,
        );
    }
    if installed {
        return (
            "harness_install",
            Some("Installed in the harness's own configuration"),
            None,
        );
    }
    if srv["oauth"].is_object() && crate::mcp_oauth::sign_in_state(srv) != "signed_in" {
        return ("omitted", Some("needs sign-in"), None);
    }
    if harness == Some("pi") {
        return ("omitted", Some("Pi ignores session MCP servers"), None);
    }
    let transport = field(srv, "transport");
    if !matches!(transport, "http" | "sse" | "stdio") {
        return ("omitted", Some("Unknown transport"), None);
    }
    if transport == "stdio" && split_command(endpoint).is_err() {
        return ("omitted", Some("The command cannot be parsed"), None);
    }
    let entry = |mode: &str| Some(json!({"gateway": field(srv, "id"), "name": name, "mode": mode}));
    match (transport, negotiated) {
        ("http" | "sse", None) => (
            "uncertain",
            Some("HTTP session support is not negotiated yet"),
            None,
        ),
        (_, Some(n)) if n.http => ("gateway_http", None, entry("http")),
        _ => ("gateway_stdio", None, entry("stdio")),
    }
}

async fn agent_capabilities(
    daemon: Inject<Daemon>,
    Params(agent_id): Params<String>,
    req: Request,
) -> Result<Response> {
    let chat_kind = http::query(&req, "chat_kind").unwrap_or_else(|| "agent_chat".into());
    if !matches!(
        chat_kind.as_str(),
        "agent_chat" | "home" | "session" | "issue"
    ) {
        return Err(Error::invalid(
            "chat_kind must be agent_chat, home, session or issue",
        ));
    }
    let home = harness::default_home();
    Ok(json_response(
        StatusCode::OK,
        capability_report(&daemon, home, &agent_id, &chat_kind).await?,
    ))
}

/// The launch selection plus what the agent's harness holds on its own. Observations never change the selection.
pub(crate) async fn capability_report(
    daemon: &Daemon,
    home: anyhow::Result<PathBuf>,
    agent_id: &str,
    chat_kind: &str,
) -> Result<Value> {
    let mut db = store::connection().await?;
    let (agent, _) = store::get(&mut db, "agent", agent_id).await?;
    let engine = daemon.engine(field(&agent, "engine_id"))?;
    let mut items = select(
        &mut db,
        &daemon.config.data,
        &engine.key,
        agent_id,
        chat_kind,
        negotiated(&engine.key),
    )
    .await?
    .items;
    let mut out = json!({
        "agent_id": agent_id, "engine_id": engine.id(), "chat_kind": chat_kind,
    });
    if let Some(harness) = harness_of(&engine.key) {
        out["harness"] = json!(harness);
        match home.as_deref().map(harness::scan) {
            Ok(scan) => {
                out["native_observation"] = scan.observation(Some(harness));
                observe(daemon, &mut db, &home, &scan, harness, agent_id, &mut items).await?;
            }
            Err(_) => {
                out["native_observation"] =
                    json!({"status": "unavailable", "observed_at": chrono::Utc::now().to_rfc3339()})
            }
        }
    }
    out["items"] = json!(items);
    Ok(out)
}

async fn observe(
    daemon: &Daemon,
    db: &mut SqliteConnection,
    home: &anyhow::Result<PathBuf>,
    scan: &harness::DiscoveryScan,
    harness: &str,
    agent: &str,
    items: &mut Vec<Value>,
) -> Result<()> {
    let mut servers = HashMap::new();
    for server in store::list(db, "mcp_server", None).await? {
        servers.insert(field(&server, "id").to_owned(), server);
    }
    let skills: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT v.slug, v.hash, s.provenance FROM skill_versions v LEFT JOIN skill_settings s ON s.slug = v.slug
         WHERE v.seq IN (SELECT max(seq) FROM skill_versions GROUP BY slug) AND (s.owner_agent IS NULL OR s.owner_agent = ?)",
    )
    .bind(agent)
    .fetch_all(&mut *db)
    .await?;
    let skills: HashMap<_, _> = skills
        .into_iter()
        .map(|(slug, hash, provenance)| {
            let provenance: Value = provenance
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or_default();
            (slug, (hash, provenance))
        })
        .collect();
    let mut attached = Vec::new();
    for item in items.iter_mut() {
        let kind = field(&item["managed"], "kind").to_owned();
        let id = field(&item["managed"], "id").to_owned();
        let (provenance, state) =
            if let Some(server) = servers.get(&id).filter(|_| kind == "server") {
                let state = harness::supported(harness)
                    .then(|| server_install_state(daemon, home, server, harness));
                (&server["provenance"], state)
            } else if let Some((hash, provenance)) = skills.get(&id).filter(|_| kind == "skill") {
                let states = skill_install_states(daemon, db, home, &id, hash).await?;
                let state = states.into_iter().find(|state| state["harness"] == harness);
                (provenance, state)
            } else {
                continue;
            };
        if let Some(mut state) = state {
            let gone = || {
                home.as_ref().is_ok_and(|home| {
                    harness::install_missing(home, harness, &kind, &id).unwrap_or(false)
                })
            };
            if state["enabled"] == true && state["status"] == "drift" && gone() {
                state["status"] = json!("missing");
            }
            let reason = match (state["status"].as_str(), state["enabled"] == true) {
                (Some("drift"), false) => {
                    "Removal is pending. The entry may still be in the harness"
                }
                (Some("drift"), _) => "The managed entry changed outside Studio",
                (Some("missing"), _) => "The managed entry is gone from the harness",
                (Some("unavailable"), _) => {
                    "The entry could not be checked or the resource is not active in Studio"
                }
                _ => "",
            };
            if !reason.is_empty() {
                state["reason"] = json!(reason);
            }
            item["installation"] = state;
        }
        if let Some(source) =
            harness::recorded_source(&kind, provenance).filter(|source| source.harness == harness)
        {
            let mut observation = scan.source_observation(&source);
            observation["confidence"] = json!("verified");
            item["source_observation"] = observation;
            attached.push(source);
        }
    }
    for found in scan
        .items
        .iter()
        .filter(|found| found.source.harness == harness && !attached.contains(&found.source))
    {
        let mut observation = scan.source_observation(&found.source);
        let id = observation["source_id"].clone();
        let slug = crate::skills::slug_of(&found.name);
        let imported = servers
            .values()
            .map(|server| &server["provenance"])
            .chain(skills.values().map(|(_, provenance)| provenance))
            .any(|provenance| provenance["source_id"] == id);
        let similar = match observation["kind"].as_str() {
            Some("server") => servers
                .values()
                .any(|server| field(server, "name").eq_ignore_ascii_case(&found.name)),
            Some("skill") => skills.contains_key(&slug),
            _ => false,
        };
        observation["confidence"] = json!(match (imported, similar) {
            (true, _) => "verified",
            (_, true) => "possible",
            _ => "unmatched",
        });
        items.push(json!({
            "kind": observation["kind"],
            "name": found.name,
            "origin": "native",
            "delivery": if found.inherited { "inherited" } else { "uncertain" },
            "source_id": id,
            "reason": "Found in the harness. Studio cannot confirm that the harness loads it",
            "source_observation": observation,
        }));
    }
    Ok(())
}

async fn create_server(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    let daemon: Arc<Daemon> = daemon.into();
    let input = body(&req)?;
    let view = match input["catalog_id"].as_str() {
        Some(id) if id.starts_with("composio:") => {
            crate::composio::add(&daemon, input["allow_agent"].as_str()).await?
        }
        Some(_) => crate::connectors::add_from_catalog(&daemon, &input).await?,
        None => {
            let scope = input["allow_agent"]
                .as_str()
                .filter(|agent| !agent.is_empty())
                .map(|agent| catalog_scope(Some(agent)));
            save_server(&daemon, &input, scope, None).await?
        }
    };
    let mut res = json_response(StatusCode::CREATED, view);
    if let Ok(val) = axum::http::HeaderValue::from_str(&http::etag(1)) {
        res.headers_mut().insert("etag", val);
    }
    Ok(res)
}

pub(crate) fn default_scope() -> Value {
    json!(Grants::default())
}

pub(crate) fn import_scope(harness: &str) -> Value {
    json!(Grants::of_harness(harness))
}

pub(crate) fn catalog_scope(allow_agent: Option<&str>) -> Value {
    json!(Grants::of_agent(allow_agent))
}

pub(crate) fn validate_scope(scope: &Value) -> Result<Value> {
    Ok(json!(api::connections::scope(scope)?))
}

/// An explicit agent override wins; otherwise the harness selection decides. Legacy items without a scope allow everything.
pub(crate) fn scope_allows(scope: &Value, harness: Option<&str>, agent: &str) -> bool {
    record::scope(scope).allows(harness, agent)
}

pub(crate) fn server_access(server: &Value, harness: Option<&str>, agent: &str) -> bool {
    Record::server(server).access(harness, agent)
}

/// `None` allows every tool; an empty list allows none.
pub(crate) fn tool_policy(server: &Value, agent: &str) -> Option<Vec<String>> {
    Record::server(server).tools_of(agent).map(<[_]>::to_vec)
}

pub(crate) fn tool_permitted(server: &Value, agent: &str, tool: &str) -> bool {
    Record::server(server).permits(agent, tool)
}

/// Creates a Studio-wide server. `initial_scope` and `provenance` let imports and catalog adds start narrower than the manual default.
pub(crate) async fn save_server(
    daemon: &Arc<Daemon>,
    input: &Value,
    initial_scope: Option<Value>,
    provenance: Option<Value>,
) -> Result<Value> {
    let provenance = provenance.map(|p| Provenance {
        source_id: field(&p, "source_id").into(),
        harness: field(&p, "harness").into(),
        path: field(&p, "path").into(),
        key: p["key"].as_str().map(Into::into),
        action: field(&p, "action").into(),
    });
    let new = New {
        change: api::connections::change(input),
        scope: initial_scope.map(|scope| record::scope(&scope)),
        provenance,
        catalog_id: input["catalog_id"].as_str().map(Into::into),
    };
    Ok(json!(cases(daemon.clone()).create(new).await?))
}

pub(crate) async fn read_server(id: &str) -> Result<Value> {
    let mut db = store::connection().await?;
    let server = Record::server(&store::get(&mut db, "mcp_server", id).await?.0);
    Ok(json!(server.view(now())))
}

/// True when every sealed credential on the stored server opens with this node's key.
pub(crate) async fn credentials_usable(data: &Path, id: &str) -> Result<bool> {
    let mut db = store::connection().await?;
    let (server, _) = store::get(&mut db, "mcp_server", id).await?;
    Ok(["authorization", "headers", "env"].into_iter().all(|kind| {
        match server[format!("sealed_{kind}")].as_str() {
            None => true,
            Some(sealed) if kind == "authorization" => open_authorization(data, id, sealed).is_ok(),
            Some(sealed) => open_secret(data, kind, id, sealed).is_ok(),
        }
    }))
}

/// Gives servers stored before scopes existed the all-agents, all-tools default. Idempotent.
pub(crate) async fn migrate(db: &mut SqliteConnection) -> Result<()> {
    for mut server in store::list(db, "mcp_server", None).await? {
        if server["scope"].is_object() && server["tools_allowed"].is_object() {
            continue;
        }
        if !server["scope"].is_object() {
            server["scope"] = default_scope();
        }
        if !server["tools_allowed"].is_object() {
            server["tools_allowed"] = json!({});
        }
        store::save(db, &server).await?;
    }
    Ok(())
}

pub(crate) fn open_authorization(data: &Path, server: &str, sealed: &str) -> Result<String> {
    Ok(secrets::open(data, server, sealed)?)
}

/// Seals a per-server secret (headers, env, OAuth tokens, Composio key); the purpose binds it to its use.
pub(crate) fn seal_secret(data: &Path, purpose: &str, id: &str, plaintext: &str) -> Result<String> {
    Ok(secrets::seal(data, &format!("{purpose}:{id}"), plaintext)?)
}

pub(crate) fn open_secret(data: &Path, purpose: &str, id: &str, sealed: &str) -> Result<String> {
    Ok(secrets::open(data, &format!("{purpose}:{id}"), sealed)?)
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

fn server_install_state(
    daemon: &Daemon,
    home: &anyhow::Result<PathBuf>,
    server: &Value,
    name: &str,
) -> Value {
    if harness::supported(name) && server["harness_sync"][name] == false {
        return json!({"harness":name,"enabled":false,"status":"drift"});
    }
    harness_state(
        name,
        server["harness_sync"][name].is_string(),
        gateway_revision(server, name).is_some(),
        || {
            harness::server_status(
                home.as_ref().map_err(|e| anyhow::anyhow!("{e}"))?,
                name,
                field(server, "id"),
                daemon.config.port,
                &daemon.config.data,
            )
        },
    )
}

async fn skill_install_states(
    daemon: &Daemon,
    db: &mut SqliteConnection,
    home: &anyhow::Result<PathBuf>,
    slug: &str,
    hash: &str,
) -> Result<Vec<Value>> {
    let source = daemon.config.data.join("skills").join(slug).join(hash);
    let on: Vec<String> = sqlx::query_scalar(
        "SELECT harness FROM harness_ledger WHERE kind='skill' AND id=? UNION SELECT harness FROM skill_harness_sync WHERE slug=?1",
    )
    .bind(slug)
    .fetch_all(&mut *db)
    .await?;
    let enabled = crate::skills::skill_enabled(db, slug).await?;
    Ok(harness::HARNESSES
        .into_iter()
        .map(|name| {
            harness_state(name, on.iter().any(|h| h == name), enabled, || {
                harness::skill_status(
                    home.as_ref().map_err(|e| anyhow::anyhow!("{e}"))?,
                    name,
                    slug,
                    &source,
                )
            })
        })
        .collect())
}

async fn gateway_status(daemon: Inject<Daemon>, _req: Request) -> Result<Response> {
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let home = harness::default_home();
    let mut servers = serde_json::Map::new();
    for server in store::list(&mut tx, "mcp_server", None).await? {
        let id = field(&server, "id");
        let states =
            harness::HARNESSES.map(|name| server_install_state(&daemon, &home, &server, name));
        servers.insert(id.into(), json!(states));
    }
    let mut skills = serde_json::Map::new();
    let versions: Vec<(String, String)> = sqlx::query_as(
        "SELECT slug,hash FROM skill_versions WHERE seq IN (SELECT max(seq) FROM skill_versions GROUP BY slug)"
    ).fetch_all(&mut *tx).await?;
    for (slug, hash) in versions {
        let states = skill_install_states(&daemon, &mut tx, &home, &slug, &hash).await?;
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

async fn sync_skill(
    daemon: Inject<Daemon>,
    Params((slug, name)): Params<(String, String)>,
    req: Request,
) -> Result<Response> {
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
    let peers: Vec<String> = sqlx::query_scalar(
        "SELECT harness FROM harness_ledger WHERE kind='skill' AND id=?1 AND harness!=?2
             UNION SELECT harness FROM skill_harness_sync WHERE slug=?1 AND harness!=?2",
    )
    .bind(&slug)
    .bind(&name)
    .fetch_all(&mut *tx)
    .await?;
    let shared = peers
        .iter()
        .any(|peer| harness::shares_skill_dir(&name, peer));
    let owned = harness::ledger_get(&mut tx, "skill", &slug, &name)
        .await
        .map_err(sync_error)?;
    if enabled || !shared {
        harness::sync_skill(
            &home,
            &name,
            &slug,
            enabled.then_some(source.as_path()),
            owned.as_ref().map(harness::WriteGuard::Ledger),
        )
        .map_err(sync_error)?;
    }
    if enabled {
        let next = harness::owned_skill(&home, &name, &slug, &source).map_err(sync_error)?;
        harness::ledger_put(&mut tx, "skill", &slug, &name, &next)
            .await
            .map_err(sync_error)?;
    } else {
        harness::ledger_drop(&mut tx, "skill", &slug, &name)
            .await
            .map_err(sync_error)?;
    }
    sqlx::query("DELETE FROM skill_harness_sync WHERE slug=? AND harness=?")
        .bind(&slug)
        .bind(&name)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[derive(Default)]
pub(crate) struct Credentials {
    pub authorization: Option<String>,
    pub headers: Vec<(String, String)>,
    pub env: Vec<(String, String)>,
}

fn sealed_pairs(data: &Path, server: &Value, kind: &str) -> anyhow::Result<Vec<(String, String)>> {
    let Some(sealed) = server[format!("sealed_{kind}")].as_str() else {
        return Ok(vec![]);
    };
    let plain = open_secret(data, kind, field(server, "id"), sealed)
        .map_err(|_| anyhow::anyhow!("Sealed {kind} cannot be opened"))?;
    Ok(
        serde_json::from_str::<std::collections::BTreeMap<String, String>>(&plain)?
            .into_iter()
            .collect(),
    )
}

/// The one place upstream credentials are resolved: the OAuth bearer wins over a sealed authorization.
pub(crate) async fn credentials(data: &Path, server: &Value) -> anyhow::Result<Credentials> {
    let authorization = if server["oauth"].is_object() {
        crate::mcp_oauth::bearer(data, field(server, "id"))
            .await
            .map(|token| format!("Bearer {token}"))
    } else {
        server["sealed_authorization"]
            .as_str()
            .map(|sealed| open_authorization(data, field(server, "id"), sealed))
            .transpose()
            .map_err(|_| anyhow::anyhow!("Sealed authorization cannot be opened"))?
    };
    Ok(Credentials {
        authorization,
        headers: sealed_pairs(data, server, "headers")?,
        env: sealed_pairs(data, server, "env")?,
    })
}

pub async fn upstream(data: &Path, server: &Value) -> anyhow::Result<Upstream> {
    let mut credentials = credentials(data, server).await?;
    let composio_url;
    let mut endpoint = field(server, "endpoint");
    if server["catalog_id"] == "composio" {
        let (url, headers) = crate::composio::session_upstream(data)
            .await
            .ok_or_else(|| anyhow::anyhow!("Composio is not connected"))?;
        composio_url = url;
        credentials.headers.extend(headers);
        endpoint = &composio_url;
    }
    match field(server, "transport") {
        "stdio" => {
            let (program, args) = split_command(endpoint)?;
            Upstream::stdio(&program, &args, &credentials.env)
        }
        transport => {
            Upstream::http(
                endpoint,
                transport == "sse",
                credentials.authorization.as_deref(),
                &credentials.headers,
            )
            .await
        }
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
}
