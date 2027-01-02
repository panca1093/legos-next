use domain::chat::ChatKind;
use domain::work::tools as tool_rules;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use laravel::db::sqlx::SqliteConnection;
use laravel::http::{IntoResponse, Response};
use laravel::prelude::*;
use serde_json::{Value, json};

use api::connections::StudioTools;
use api::error::ApiError;
#[cfg(test)]
use application::connections::New;
use application::connections::delivery::{self, Keys, Through};
use application::connections::gateway::{Gateway, GatewayAdapters};
use application::connections::leases::{self, Leases, Session};
use application::connections::ports::{Adapters, Node, Upstreams};
use application::connections::{self, report::About};
use application::connections::{Connections, SignIns};
#[cfg(test)]
use domain::connections::servers::Provenance;
use domain::connections::servers::Server;
#[cfg(test)]
use infrastructure::connections::record::{self, Record};
#[cfg(test)]
use infrastructure::connections::secrets;
use infrastructure::connections::sources::At;
use infrastructure::connections::sqlite::{ActivityCalls, Tools};
use infrastructure::connections::upstream::{self, Pool};
use infrastructure::connections::{
    ComposioService, HarnessConfigs, NodeSecrets, SessionKeys, acp_servers,
    skill_files::SkillLibrary,
};
use infrastructure::db::Session as DbSession;
use infrastructure::db::SqliteDatabase;

use crate::{
    Daemon,
    chat::Chat,
    harness,
    http::{self, Error, Result, json_response},
    hub::{ActivityLog, Running},
    store::{self, field},
};

pub struct Wired;

impl Adapters for Wired {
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

pub fn cases(daemon: Arc<Daemon>) -> Connections<Wired> {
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
    connections: Inject<Connections<Wired>>,
    sign_ins: Inject<SignIns<crate::mcp_oauth::Wired>>,
    req: Request,
) -> Response {
    api::connections::callback(connections, sign_ins, req).await
}

pub fn routes(route: &mut Router) {
    route.get("/agents/{agent_id}/capabilities", agent_capabilities);
    api::connections::routes::<Wired>(route);
}

/// Who a token of Studio's own tools speaks for.
pub type Scope = Session<Chat>;

/// The tokens of one session, and its servers as ACP takes them.
pub struct Lease {
    _lease: leases::Lease<Chat>,
    pub servers: Value,
    /// For the next server, when the engine outlives this one.
    pub record: Value,
}

impl Lease {
    /// The tokens of an engine that an earlier server started.
    pub fn restore(
        daemon: &std::sync::Arc<Daemon>,
        scope: Scope,
        record: &Value,
        engine: &str,
    ) -> Result<Self> {
        let issue = leases::Issue {
            space: scope.chat.space().to_owned(),
            session: scope,
            studio: false,
            servers: vec![],
            harness: harness_of(engine).map(str::to_owned),
        };
        let studio = record["studio"].as_str().map(str::to_owned);
        let gateway = serde_json::from_value(record["gateway"].clone()).unwrap_or_default();
        Ok(Self {
            _lease: daemon.mcp.restore(issue, studio, gateway)?,
            servers: Value::Null,
            record: record.clone(),
        })
    }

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
        let (studio, gateway) = lease.hashes();
        let record = json!({"studio":studio,"gateway":gateway});
        Ok(Self {
            record,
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
    let tools = api::work::tools::session_tools(
        crate::chat_area::kind(scope.chat.kind),
        home,
        !scope.chat.data["handoff_id"].is_null(),
    );
    Ok((tools, home))
}

fn looking(scope: &Scope) -> bool {
    scope.chat.kind == crate::chat::Kind::Issue && scope.chat.data["wake"]["look"] == true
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
        if looking(scope) {
            return Ok(vec![api::work::tools::repair()]);
        }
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
        let outcome = if looking(scope) {
            if name == "propose_repair" {
                crate::work_area::cases(daemon.clone())
                    .propose_repair(&crate::chat_area::info(&scope.chat), &scope.agent, args)
                    .await
                    .map_err(Error::from)
            } else {
                Err(tool_rules::unavailable().into())
            }
        } else {
            let (tools, home) = session_tools(scope).await.map_err(failed)?;
            call_tool(daemon, scope, &tools, home, name, args).await
        };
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
    let a2a = if memory.is_none()
        && tool_rules::a2a_ready(allowed_tool, daemon.turns.busy(scope.chat.id()))
    {
        crate::a2a::call(daemon, scope, name, args).await
    } else {
        None
    };
    if let Some(outcome) = memory.or(a2a) {
        outcome
    } else if !allowed_tool {
        Err(tool_rules::not_given(home).into())
    } else if !tool_rules::ready(
        name,
        daemon.turns.busy(scope.chat.id()),
        daemon.turns.agent_running(scope.chat.id(), &scope.agent),
    ) {
        Err(tool_rules::unavailable().into())
    } else {
        match name {
            "instructions_propose" => crate::agents::propose(daemon, scope, args).await,
            "draft_propose" => crate::draft::propose(daemon, scope, args).await,
            "goal_propose" => crate::goal::propose(daemon, scope, args).await,
            "issue_report" => crate::goal::report(daemon, scope, args).await,
            "handoff" => crate::goal::handoff::offer_from_mcp(daemon, scope, args).await,
            "ask_user" => {
                let chat = crate::chat_area::info(&scope.chat);
                let cases = crate::work_area::cases(daemon.clone());
                Ok(cases.ask_user(&chat, &scope.agent, args).await?)
            }
            _ => Err(tool_rules::unavailable().into()),
        }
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
    type Relay = Pool<SignIns<crate::mcp_oauth::Wired>>;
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

pub(crate) use application::connections::delivery::negotiated;
pub(crate) use domain::connections::delivery::{Negotiated, harness_of};

pub(crate) struct Selection {
    pub servers: Vec<Value>,
    pub skills: Vec<crate::skills::SkillRef>,
    pub installed: Vec<crate::skills::SkillRef>,
    #[cfg(test)]
    pub items: Vec<Value>,
    pub revision: String,
}

/// Studio's own tools, by name, as a chat of this kind has them.
impl Tools for ActivityLog {
    async fn names(&self, db: &mut SqliteConnection, chat_kind: &str, agent: &str) -> Vec<String> {
        let kind = match chat_kind {
            "session" => ChatKind::Session,
            "issue" => ChatKind::Issue,
            _ => ChatKind::Agent,
        };
        let mut own = api::work::tools::session_tools(kind, chat_kind == "home", false);
        if crate::memory::memory_on(db, agent).await {
            own.extend(api::memory::tools());
        }
        own.iter()
            .filter_map(|tool| tool["name"].as_str().map(Into::into))
            .collect()
    }
}

/// For looking at installed skills only; the port matters to servers.
fn skill_installs(data: &Path) -> HarnessConfigs {
    HarnessConfigs {
        data: data.to_owned(),
        port: 0,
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
        &skill_installs(data),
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
        #[cfg(test)]
        items: selection.items.iter().map(|item| json!(item)).collect(),
        skills: selection.skills,
        installed: selection.installed,
        revision: selection.revision,
    })
}

async fn agent_capabilities(
    daemon: Inject<Daemon>,
    Params(agent_id): Params<String>,
    req: Request,
) -> Result<Response> {
    let chat_kind = api::connections::chat_kind(http::query(&req, "chat_kind"))?;
    let home = harness::default_home();
    Ok(json_response(
        StatusCode::OK,
        capability_report(&daemon, home, &agent_id, &chat_kind).await?,
    ))
}

/// The launch selection plus what the agent's harness holds on its own.
pub(crate) async fn capability_report(
    daemon: &Daemon,
    home: anyhow::Result<PathBuf>,
    agent_id: &str,
    chat_kind: &str,
) -> Result<Value> {
    let mut db = store::connection().await?;
    let (agent, _) = store::get(&mut db, "agent", agent_id).await?;
    let engine = daemon.engine(field(&agent, "engine_id"))?;
    let at = home.map_or(At::Nowhere, At::Folder);
    let report = connections::capability_report(
        &mut DbSession::within(&mut db, ActivityLog),
        &SessionKeys,
        &harness::sources_at(daemon, at),
        &harness::supported,
        &skill_installs(&daemon.config.data),
        &daemon.config.data,
        About {
            engine: &engine.key,
            agent: agent_id,
            chat_kind,
            negotiated: negotiated(&engine.key),
            now: now(),
            time: chrono::Utc::now().to_rfc3339(),
        },
    )
    .await?;
    Ok(api::connections::capabilities(
        agent_id,
        engine.id().to_string(),
        chat_kind,
        report,
    ))
}

#[cfg(test)]
pub(crate) fn import_scope(harness: &str) -> Value {
    json!(domain::connections::Scope::of_harness(harness))
}

#[cfg(test)]
pub(crate) fn catalog_scope(allow_agent: Option<&str>) -> Value {
    json!(domain::connections::Scope::of_agent(allow_agent))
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
#[cfg(test)]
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

#[cfg(test)]
pub(crate) async fn read_server(id: &str) -> Result<Value> {
    let mut db = store::connection().await?;
    let server = Record::server(&store::get(&mut db, "mcp_server", id).await?.0);
    Ok(json!(server.view(now())))
}

/// True when every sealed credential on the stored server opens with this node's key.
#[cfg(test)]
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

pub(crate) async fn migrate(db: &mut SqliteConnection) -> Result<()> {
    Ok(infrastructure::connections::record::migrate(db).await?)
}

#[cfg(test)]
pub(crate) fn open_authorization(data: &Path, server: &str, sealed: &str) -> Result<String> {
    Ok(secrets::open(data, server, sealed)?)
}

/// Seals a per-server secret (headers, env, OAuth tokens, Composio key); the purpose binds it to its use.
#[cfg(test)]
pub(crate) fn seal_secret(data: &Path, purpose: &str, id: &str, plaintext: &str) -> Result<String> {
    Ok(secrets::seal(data, &format!("{purpose}:{id}"), plaintext)?)
}

#[cfg(test)]
pub(crate) fn open_secret(data: &Path, purpose: &str, id: &str, sealed: &str) -> Result<String> {
    Ok(secrets::open(data, &format!("{purpose}:{id}"), sealed)?)
}
