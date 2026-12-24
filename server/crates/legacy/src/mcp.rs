use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::http::{IntoResponse, Response};
use laravel::prelude::*;
use serde_json::{Value, json};

use api::connections::StudioTools;
use api::error::ApiError;
use application::connections::delivery::{self, Keys, Through};
use application::connections::gateway::{Gateway, GatewayAdapters};
use application::connections::leases::{self, Leases, Session};
use application::connections::ports::{Adapters, Node, Upstreams};
use application::connections::{Connections, New, SignIns};
use domain::connections::servers::{Provenance, Server};
use domain::connections::{HarnessState, Scope as Grants};
use infrastructure::connections::record::{self, Record};
use infrastructure::connections::sqlite::{ActivityCalls, Tools};
use infrastructure::connections::upstream::{self, Pool};
use infrastructure::connections::{
    ComposioService, HarnessConfigs, NodeSecrets, SessionKeys, acp_servers, secrets,
    skill_files::SkillLibrary,
};
use infrastructure::db::Session as DbSession;
use infrastructure::db::SqliteDatabase;

use crate::{
    Daemon,
    chat::{self, Chat, Kind},
    harness,
    http::{self, Error, Result, json_response},
    hub,
    hub::{ActivityLog, Running},
    store::{self, field},
};

pub struct Legacy;

impl Adapters for Legacy {
    type Db = SqliteDatabase<ActivityLog>;
    type Secrets = NodeSecrets;
    type Harness = HarnessConfigs;
    type Upstreams = Reach;
    type Composio = ComposioService;
    type Skills = SkillLibrary;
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
        let signed = crate::mcp_oauth::cases_of(self.0.clone(), 0);
        tokio::time::timeout(
            Duration::from_secs(10),
            upstream::probe(&self.0, server, &signed),
        )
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
        upstreams: Reach(data.clone()),
        composio: ComposioService(data.clone()),
        library: SkillLibrary(data),
        node: Running(daemon),
        clock: now,
    }
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Where the browser returns from a sign-in, with the adapters of this node.
pub async fn callback(
    connections: Inject<Connections<Legacy>>,
    sign_ins: Inject<SignIns<crate::mcp_oauth::Legacy>>,
    req: Request,
) -> Response {
    api::connections::callback(connections, sign_ins, req).await
}

pub fn routes(route: &mut Router) {
    route.get("/agents/{agent_id}/capabilities", agent_capabilities);
    api::connections::routes::<Legacy>(route);
}

/// Who a token of Studio's own tools speaks for.
pub type Scope = Session<Chat>;

/// The tokens of one session, and its servers as ACP takes them.
pub struct Lease {
    _lease: leases::Lease<Chat>,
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
        let mut through = Vec::new();
        let mut plain = Vec::new();
        for entry in extra {
            let Some(id) = entry["gateway"].as_str() else {
                plain.push(entry);
                continue;
            };
            through.push(Through {
                id: id.into(),
                name: field(&entry, "name").into(),
                mode: if entry["mode"] == "http" {
                    "http"
                } else {
                    "stdio"
                },
            });
        }
        let space = scope.chat.space().to_owned();
        let lease = daemon.mcp.issue(
            &SessionKeys,
            leases::Issue {
                session: scope,
                space,
                studio: include_legos_http,
                servers: through,
                harness: harness_of(engine).map(str::to_owned),
            },
        )?;
        let mut servers = acp_servers(daemon.config.port, &lease).map_err(|_| Error::internal())?;
        servers.extend(plain);
        Ok(Self {
            _lease: lease,
            servers: Value::Array(servers),
        })
    }
}

/// Studio's own tools, which belong to chats and work.
struct Studio(Arc<Daemon>);

/// The tools a session may call, without those of its memory.
async fn session_tools(scope: &Scope) -> Result<(Vec<Value>, bool)> {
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
    Ok((tools, home))
}

impl StudioTools for Studio {
    type Chat = Chat;

    fn leases(&self) -> &Leases<Chat> {
        &self.0.mcp
    }

    fn keys(&self) -> &impl Keys {
        &SessionKeys
    }

    async fn list(&self, scope: &Scope) -> std::result::Result<Vec<Value>, ApiError> {
        let listed = async {
            let (mut tools, _) = session_tools(scope).await?;
            let mut db = store::connection().await?;
            if crate::memory::memory_on(&mut db, &scope.agent).await {
                tools.extend(api::memory::tools());
            }
            Ok::<_, Error>(tools)
        };
        listed.await.map_err(failed)
    }

    async fn call(
        &self,
        scope: &Scope,
        name: &str,
        args: &Value,
    ) -> std::result::Result<std::result::Result<Value, Value>, ApiError> {
        let daemon = &self.0;
        let (tools, home) = session_tools(scope).await.map_err(failed)?;
        let outcome = call_tool(daemon, scope, &tools, home, name, args).await;
        Ok(outcome.map_err(|error| json!({"code":error.1,"detail":error.2})))
    }
}

fn failed(error: Error) -> ApiError {
    ApiError(domain::Error::new(domain::Kind::Internal, error.2))
}

async fn call_tool(
    daemon: &Arc<Daemon>,
    scope: &Scope,
    tools: &[Value],
    home: bool,
    name: &str,
    args: &Value,
) -> Result<Value> {
    let memory = if let Some(turn) = daemon.turns.memory(scope.chat.id(), &scope.agent) {
        crate::memory::call(daemon, scope, &turn, name, args).await
    } else {
        None
    };
    let allowed_tool = tools.iter().any(|tool| tool["name"] == name);
    let a2a = if memory.is_none() && allowed_tool && daemon.turns.busy(scope.chat.id()) {
        crate::a2a::call(daemon, scope, name, args).await
    } else {
        None
    };
    if let Some(outcome) = memory.or(a2a) {
        outcome
    } else if allowed_tool {
        match name {
            "instructions_propose" if daemon.turns.agent_running(scope.chat.id(), &scope.agent) => {
                crate::agents::propose(daemon, scope, args).await
            }
            "draft_propose" if daemon.turns.busy(scope.chat.id()) => {
                crate::draft::propose(daemon, scope, args).await
            }
            "goal_propose" => crate::goal::propose(daemon, scope, args).await,
            "issue_report" => crate::goal::report(daemon, scope, args).await,
            "handoff" if daemon.turns.busy(scope.chat.id()) => {
                crate::goal::handoff::offer_from_mcp(daemon, scope, args).await
            }
            "ask_user" if daemon.turns.busy(scope.chat.id()) => ask(daemon, scope, args).await,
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
    }
}

pub async fn handle(daemon: Inject<Daemon>, req: Request) -> Response {
    let studio = Studio(daemon.into());
    api::connections::studio(&studio, req)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

/// The gateway on the adapters of this node.
pub struct ToServers;

impl GatewayAdapters for ToServers {
    type Db = SqliteDatabase<ActivityLog>;
    type Relay = Pool<SignIns<crate::mcp_oauth::Legacy>>;
    type Log = ActivityCalls;
}

pub fn gateway_of(data: PathBuf) -> Gateway<ToServers> {
    Gateway {
        db: SqliteDatabase {
            activity: ActivityLog,
        },
        relay: Pool::new(data.clone(), crate::mcp_oauth::cases_of(data, 0)),
        log: ActivityCalls,
    }
}

pub async fn gateway(
    daemon: Inject<Daemon>,
    gateway: Inject<Gateway<ToServers>>,
    Params(server): Params<String>,
    req: Request,
) -> Response {
    api::connections::gateway(&gateway, &daemon.mcp, &SessionKeys, &server, req).await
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

pub(crate) use application::connections::delivery::{negotiated, remember_negotiated};
pub(crate) use domain::connections::delivery::{Negotiated, harness_of};

pub(crate) struct Selection {
    pub servers: Vec<Value>,
    pub skills: Vec<crate::skills::SkillRef>,
    pub items: Vec<Value>,
    pub revision: String,
}

/// Studio's own tools, by name, as a chat of this kind has them.
impl Tools for ActivityLog {
    async fn names(&self, db: &mut SqliteConnection, chat_kind: &str, agent: &str) -> Vec<String> {
        let mut own = if chat_kind == "home" {
            crate::draft::tools()
        } else {
            tools(match chat_kind {
                "session" => Kind::Session,
                "issue" => Kind::Issue,
                _ => Kind::Agent,
            })
        };
        own.push(api::agents::tool());
        if crate::memory::memory_on(db, agent).await {
            own.extend(api::memory::tools());
        }
        own.iter()
            .filter_map(|tool| tool["name"].as_str().map(Into::into))
            .collect()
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
    let mut tx = DbSession::within(db, ActivityLog);
    let selection = delivery::select(
        &mut tx,
        &SessionKeys,
        data,
        delivery::Ask {
            engine,
            agent,
            chat_kind,
            negotiated,
            now: now(),
        },
    )
    .await?;
    Ok(Selection {
        servers: selection
            .servers
            .iter()
            .map(|s| json!({"gateway": s.id, "name": s.name, "mode": s.mode}))
            .collect(),
        items: selection.items.iter().map(|item| json!(item)).collect(),
        skills: selection.skills,
        revision: selection.revision,
    })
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

pub(crate) fn default_scope() -> Value {
    json!(Grants::default())
}

pub(crate) fn import_scope(harness: &str) -> Value {
    json!(Grants::of_harness(harness))
}

#[cfg(test)]
pub(crate) fn catalog_scope(allow_agent: Option<&str>) -> Value {
    json!(Grants::of_agent(allow_agent))
}

#[cfg(test)]
pub(crate) fn server_access(server: &Value, harness: Option<&str>, agent: &str) -> bool {
    Record::server(server).access(harness, agent)
}

#[cfg(test)]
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
#[cfg(test)]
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

// What the capability report asks about installs; it moves with delivery.
fn server_install_state(
    daemon: &Daemon,
    home: &anyhow::Result<PathBuf>,
    server: &Value,
    name: &str,
) -> Value {
    let name = harness::HARNESSES
        .into_iter()
        .find(|known| *known == name)
        .unwrap_or_default();
    if harness::supported(name) && server["harness_sync"][name] == false {
        return json!({"harness":name,"enabled":false,"status":"drift"});
    }
    json!(HarnessState::of(
        name,
        harness::supported(name),
        server["harness_sync"][name].is_string(),
        gateway_revision(server, name).is_some(),
        || {
            harness::server_status(
                home.as_ref().ok()?,
                name,
                field(server, "id"),
                daemon.config.port,
                &daemon.config.data,
            )
            .ok()
        },
    ))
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
            json!(HarnessState::of(
                name,
                harness::supported(name),
                on.iter().any(|h| h == name),
                enabled,
                || harness::skill_status(home.as_ref().ok()?, name, slug, &source).ok(),
            ))
        })
        .collect())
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
