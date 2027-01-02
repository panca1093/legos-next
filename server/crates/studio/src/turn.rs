use std::any::Any;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use laravel::db::sqlx::SqliteConnection;
use serde_json::{Value, json};

use application::chat::run::{
    self as turn_run, Ask, Identity, IssueChat, Measured, Opened, Stage, StoredChat, Turn,
    TurnChat, Writing,
};
use domain::chat::prompt::{Source, Space};
use domain::chat::turn::{EngineUsage, TurnState};
use infrastructure::chat::listen::{self, Listener, Progress, RunStats, Scene, Task};
use infrastructure::chat::peers::{self, Delivery, Live, Seat, Tools};
use infrastructure::chat::running;
use infrastructure::chat::turns;
use infrastructure::chat::worktrees;
use infrastructure::db::OwnSession;

pub mod left;

#[cfg(test)]
pub(crate) use infrastructure::chat::files::file_request;

use application::work::ending;
use left::Left;

use crate::{
    Daemon, acp,
    chat::{Chat, Kind},
    chat_area,
    http::{Error, Result, workspace},
    hub::{self, ActivityLog, Running},
    mcp, ops, permission,
    store::{self, field},
    work_area,
};

/// The registry of `infrastructure`, with what old code asks of it in its own types.
#[derive(Default)]
pub struct Turns(turns::Turns<QueuedTurn>);

impl std::ops::Deref for Turns {
    type Target = turns::Turns<QueuedTurn>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

pub struct QueuedTurn {
    pub chat: Chat,
    pub agent: Value,
    pub engine: acp::Engine,
    pub message_id: String,
    pub text: String,
    pub has_files: bool,
    pub _ticket: Arc<()>,
}

impl turns::Queued for QueuedTurn {
    fn chat_id(&self) -> &str {
        self.chat.id()
    }
    fn agent_id(&self) -> &str {
        field(&self.agent, "id")
    }
    fn message_id(&self) -> &str {
        &self.message_id
    }
}

pub struct Reservation {
    slot: turns::Slot,
    pub agent: String,
    profile: Value,
    engine: acp::Engine,
}

impl Reservation {
    pub fn key(&self) -> &turns::Key {
        self.slot.key()
    }
}

impl Turns {
    pub fn reserve(&self, chat: &Chat, agent: &Value, engine: &acp::Engine) -> Result<Reservation> {
        Ok(self.place(chat, agent, engine)?)
    }

    pub(crate) fn place(
        &self,
        chat: &Chat,
        agent: &Value,
        engine: &acp::Engine,
    ) -> domain::Result<Reservation> {
        let id = field(agent, "id").to_owned();
        let slot = self.take_slot(chat.id(), &id, chat.read_only(), engine.id())?;
        Ok(Reservation {
            slot,
            agent: id,
            profile: agent.clone(),
            engine: engine.clone(),
        })
    }

    pub fn is_busy_for(&self, chat: &Chat, agent: &str) -> bool {
        self.taken(chat.id(), agent, chat.read_only())
    }
}

pub fn strict_read_only(chat: &Chat, engine: &acp::Engine, plan: bool) -> bool {
    let info = chat_area::info(chat);
    domain::chat::strict_read_only(info.kind, info.read_only, engine.read_only(), plan)
}

#[cfg(test)]
pub fn ask_mode(chat: &Chat, engine: &acp::Engine) -> bool {
    let info = chat_area::info(chat);
    domain::chat::ask_mode(info.kind, info.read_only, engine.read_only())
}

pub async fn effective_read_only(chat: &Chat, engine: &acp::Engine) -> Result<bool> {
    let mut db = store::connection().await?;
    let plan = domain::chat::plans_only(crate::access::level(&mut db, chat).await?);
    Ok(strict_read_only(chat, engine, plan))
}

#[cfg(test)]
pub fn can_start(engine: &acp::Engine, read_only: bool) -> Result<()> {
    let installed = crate::exec::executable(Path::new(&engine.command)).is_some();
    Ok(domain::chat::turn::can_start(
        read_only,
        engine.read_only(),
        installed,
    )?)
}

pub(crate) fn start(
    daemon: Arc<Daemon>,
    chat: Chat,
    reservation: Reservation,
    text: String,
    trigger: String,
) {
    laravel::task::spawn(async move {
        run(&daemon, chat, reservation, &text, &trigger).await;
    });
}

/// Starts the turn of the messages that wait, if one may start.
pub(crate) fn spawn_drain(daemon: Arc<Daemon>, chat: Chat, agent_id: String) {
    laravel::task::spawn(async move {
        if let Some((reservation, text, trigger)) = next_queued(&daemon, &chat, &agent_id).await {
            run(&daemon, chat, reservation, &text, &trigger).await;
        }
    });
}

/// Runs a turn to its end. A goal reads why it failed, if it did.
pub async fn run(
    daemon: &Arc<Daemon>,
    chat: Chat,
    reservation: Reservation,
    text: &str,
    trigger: &str,
) -> Option<String> {
    let turn = Turn {
        chat,
        place: reservation,
    };
    let ended = chat_area::cases(daemon.clone())
        .run(turn, text, trigger)
        .await;
    ended.error
}

pub async fn mark_queued(
    tx: &mut SqliteConnection,
    chat: &Chat,
    items: &[QueuedTurn],
    state: &str,
    error: Option<&str>,
) {
    let ids: Vec<&str> = items.iter().map(|item| item.message_id.as_str()).collect();
    let topic = chat.topic();
    infrastructure::chat::end_queued(tx, &ActivityLog, &topic, &ids, state, error).await;
}

pub(crate) async fn next_queued(
    daemon: &Arc<Daemon>,
    chat: &Chat,
    agent_id: &str,
) -> Option<(Reservation, String, String)> {
    let chats = chat_area::cases(daemon.clone());
    application::chat::send::next(&chats.db, &chats.node, chat, agent_id).await
}

async fn cwd(daemon: &Daemon, chat: &Chat, agent: &str) -> Result<PathBuf> {
    let kind = chat_area::kind(chat.kind);
    Ok(worktrees::folder(&daemon.config.data, kind, &chat.data, agent).await?)
}

/// What a turn gets from the areas that have not moved.
struct Around<'a> {
    daemon: &'a Arc<Daemon>,
    chat: &'a Chat,
    agent: &'a str,
    engine: &'a acp::Engine,
    chat_kind: &'a str,
}

impl Around<'_> {
    async fn selection(&self) -> Result<mcp::Selection> {
        let mut db = store::connection().await?;
        let mut selected = mcp::select(
            &mut db,
            &self.daemon.config.data,
            &self.engine.key,
            self.agent,
            self.chat_kind,
            mcp::negotiated(&self.engine.key),
        )
        .await?;
        if self.chat.kind == Kind::Issue && self.chat.data["wake"]["look"] == true {
            selected.servers.clear();
            selected.skills.clear();
            selected.installed.clear();
        }
        Ok(selected)
    }
}

impl Tools for Around<'_> {
    async fn revision(&self) -> anyhow::Result<String> {
        Ok(self.selection().await?.revision)
    }

    async fn deliver(&self, http: bool, skill_dirs: bool) -> anyhow::Result<Delivery> {
        let selection = self.selection().await?;
        let (extra_mcp, skill_refs) = (selection.servers, selection.skills);
        let mut delivered_skills = crate::skills::delivered_skill_records(&selection.installed);
        let skill_dirs = if skill_dirs {
            delivered_skills.extend(crate::skills::delivered_skill_records(&skill_refs));
            crate::skills::skill_dirs(&self.daemon.config.data, &skill_refs)
        } else {
            vec![]
        };
        let lease = if http || !extra_mcp.is_empty() {
            Some(mcp::Lease::issue(
                self.daemon,
                mcp::Scope {
                    chat: self.chat.clone(),
                    agent: self.agent.into(),
                },
                http,
                extra_mcp,
                &self.engine.key,
            )?)
        } else {
            None
        };
        Ok(Delivery {
            servers: lease
                .as_ref()
                .map_or_else(|| json!([]), |lease| lease.servers.clone()),
            skill_dirs,
            delivered_skills,
            lease_record: lease
                .as_ref()
                .map_or(Value::Null, |lease| lease.record.clone()),
            lease: lease.map(|lease| Box::new(lease) as Box<dyn Any + Send + Sync>),
            revision: selection.revision,
        })
    }
}

async fn acquire(
    daemon: &Arc<Daemon>,
    chat: &Chat,
    reservation: &Reservation,
    cwd: &Path,
    stderr: &mut Option<String>,
    strict: bool,
) -> anyhow::Result<(Live, bool)> {
    let engine = &reservation.engine;
    let read_only = effective_read_only(chat, engine).await?;
    let chat_kind = {
        let mut db = store::connection().await?;
        if crate::home::is_home(&mut db, chat).await {
            "home"
        } else {
            chat.kind.name()
        }
    };
    let mut model = {
        let mut db = store::connection().await?;
        application::chat::model::wanted(
            &mut chat_area::within(&mut db),
            &chat.data["model"],
            &chat.data["effort"],
            &reservation.agent,
            &engine.id(),
        )
        .await?
    };
    application::chat::model::optional_unless_strict(&mut model, strict);
    let around = Around {
        daemon,
        chat,
        agent: &reservation.agent,
        engine,
        chat_kind,
    };
    let seat = Seat {
        key: reservation.slot.key(),
        engine,
        cwd,
        data: &daemon.config.data,
        keys: &daemon.apikeys,
        config_rev: daemon.config_rev(),
        read_only,
        chat_read_only: chat.read_only(),
        model,
        host: Some(&daemon.terminals),
    };
    daemon.peers.acquire(seat, &around, stderr).await
}

fn turn_chat(chat: &Chat) -> TurnChat {
    let data = &chat.data;
    let text = |key: &str| data[key].as_str().map(str::to_owned);
    if chat.kind == Kind::Issue {
        return TurnChat::Issue(IssueChat {
            issue_id: chat.id().into(),
            space_id: chat.space().into(),
            goal_id: field(data, "goal_id").into(),
            session_id: text("session_id"),
            source_id: text("source_id"),
            kind: field(data, "kind").into(),
            cwd: field(data, "cwd").into(),
            run_id: field(data, "run_id").into(),
            wake_reason: field(data, "wake_reason").into(),
            wake: data.get("wake").cloned().unwrap_or(Value::Null),
        });
    }
    TurnChat::Stored(StoredChat {
        info: chat_area::info(chat),
        lead_agent_id: field(data, "lead_agent_id").into(),
        worktree_id: text("worktree_id"),
        handoff_id: text("handoff_id"),
        model: data["model"].clone(),
        effort: data["effort"].clone(),
        run_id: text("report_run").or_else(|| text("run_id")),
    })
}

fn engine_usage(raw: &Value) -> Option<EngineUsage> {
    raw.is_object().then(|| EngineUsage {
        input: raw["inputTokens"].as_i64(),
        output: raw["outputTokens"].as_i64(),
        total: raw["totalTokens"].as_i64(),
        cached: raw["cachedReadTokens"]
            .as_i64()
            .or_else(|| {
                raw["cachedReadTokens"]
                    .as_f64()
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .map(|v| v as i64)
            })
            .filter(|&n| n >= 0),
    })
}

/// The transaction of the chat use cases.
type Tx = OwnSession<ActivityLog>;

impl Stage<Tx> for Running {
    /// The engine, and whether it remembers the chat.
    type Open = (Live, bool);
    type Left = Left;

    fn turn_chat(&self, chat: &Chat) -> TurnChat {
        turn_chat(chat)
    }

    fn engine_of(&self, reservation: &Reservation) -> acp::Engine {
        reservation.engine.clone()
    }

    async fn identity(&self, reservation: &Reservation, chat: &Chat) -> Result<Identity> {
        let identity = crate::agents::sync(&self.0, &reservation.agent, Some(chat)).await?;
        let mut profile = reservation.profile.clone();
        for key in ["soul", "soul_hash", "instructions", "instructions_hash"] {
            profile[key] = identity[key].clone();
        }
        Ok(who(&profile))
    }

    async fn folder(&self, chat: &Chat, agent: &str) -> Result<PathBuf> {
        cwd(&self.0, chat, agent).await
    }

    async fn start(
        &self,
        chat: &Chat,
        reservation: &mut Reservation,
        folder: &Path,
        measured: &mut Measured,
    ) -> Result<Option<(Live, bool)>> {
        let mut cancelled = reservation.slot.stop.clone();
        let stderr = &mut measured.stderr_tail;
        tokio::select! {
            peer = acquire(&self.0, chat, reservation, folder, stderr, true) => {
                peer.map(Some).map_err(|error| Error::engine(error.to_string()))
            }
            _ = cancelled.wait_for(|stop| *stop) => Ok(None),
        }
    }

    fn opened(&self, (live, resumed): &(Live, bool)) -> Opened {
        Opened {
            resumed: *resumed,
            preamble_hash: live.preamble_hash.clone(),
            studio_tools: live.studio_tools,
            delivered_skills: live.delivered_skills.clone(),
        }
    }

    async fn speak(
        &self,
        (mut live, _): (Live, bool),
        chat: &Chat,
        reservation: &mut Reservation,
        mut ask: Ask<'_>,
        writing: Writing<'_>,
    ) -> Result<turn_run::Reply> {
        let carries_files = match chat.kind {
            Kind::Issue => field(&chat.data, "goal_id"),
            _ => ask.trigger,
        };
        let delivered = infrastructure::chat::attachments::deliver(
            &self.0.config.data,
            carries_files,
            &reservation.agent,
            live.images,
            &mut ask.text,
        )
        .await;
        // Nothing reached the engine, so the reply names no memory.
        if delivered.is_err()
            && let Some(reply) = writing.message.as_object_mut()
        {
            reply.remove("memory");
        }
        let images = delivered?;
        let mut prompt = vec![json!({"type":"text","text":ask.text})];
        prompt.extend(images);
        let input = json!({"sessionId":live.peer.native_id,"prompt":prompt});
        let stats = Mutex::new(RunStats {
            start: Some(std::time::Instant::now()),
            baseline_cost: live.cumulative_cost,
            native_id: Some(live.peer.native_id.clone()),
            ..Default::default()
        });
        self.0.turns.set_memory(
            chat.id(),
            &reservation.agent,
            Some(Arc::new(application::memory::Turn::new(
                field(writing.message, "id"),
                ask.trigger,
            ))),
        );
        let message_id = field(writing.message, "id").to_owned();
        let turn = live.peer.hold().is_some().then_some(message_id);
        if let Some(turn) = &turn {
            let record = json!({
                "chat_kind":chat.kind.name(),"chat":chat.data,"agent":reservation.profile,
                "engine_id":reservation.engine.id(),"run_id":writing.run_id,"trigger":ask.trigger,
                "folder":ask.folder,"read_only":live.read_only,"native_id":live.peer.native_id,
                "request":live.peer.next_request(),"lease":live.lease_record,
                "skills":live.skills.path,"delivered_skills":live.delivered_skills,
                "started_at":chrono::Utc::now().timestamp_millis(),
            });
            let heard = live.peer.heard().load(Ordering::Relaxed);
            let at = stats.lock().map_err(|_| Error::internal())?.at(heard);
            running::begin(turn, &record, &at).await?;
            self.0.turns.survives(chat.id(), &reservation.agent);
        }
        let task = Task::New { input, turn };
        let listener = Telling {
            daemon: &self.0,
            chat,
            agent: &reservation.profile,
            engine: &reservation.engine,
        };
        let scene = Scene {
            listener: &listener,
            cwd: ask.folder,
            read_only: live.read_only || chat.read_only(),
            budget_headroom: ask.headroom,
        };
        let spoken = listen::speak(
            &mut live.peer,
            task,
            writing.message,
            &stats,
            &mut reservation.slot.stop,
            scene,
        )
        .await;
        let mut stats = stats.into_inner().map_err(|_| Error::internal())?;
        let reply = match spoken {
            Ok(listen::Reply::Answered(reply)) => Ok(reply),
            Ok(listen::Reply::OverBudget) => Err("budget"),
            Ok(listen::Reply::Cancelled) => Err("cancelled"),
            Err(error) => {
                writing.measured.take(stats, &reservation.engine);
                return Err(Error::engine(error.to_string()));
            }
        };
        let reply = match reply {
            Ok(reply) => {
                let stop_reason = field(&reply, "stopReason").to_owned();
                if domain::chat::turn::keeps_stderr(&stop_reason) {
                    stats.stderr_tail = live.peer.stderr_tail();
                }
                let usage = engine_usage(&reply["usage"]);
                writing.measured.take(stats, &reservation.engine);
                live.cumulative_cost = writing
                    .measured
                    .total
                    .as_ref()
                    .map(|(_, _, total)| *total)
                    .or(live.cumulative_cost);
                live.preamble_hash = Some(ask.preamble_hash);
                self.0.peers.keep(reservation.slot.key(), live);
                turn_run::Reply { stop_reason, usage }
            }
            Err(stopped) => {
                writing.measured.take(stats, &reservation.engine);
                turn_run::Reply {
                    stop_reason: stopped.into(),
                    usage: None,
                }
            }
        };
        Ok(reply)
    }

    async fn go_on(
        &self,
        left: Left,
        chat: &Chat,
        reservation: &mut Reservation,
        headroom: Option<i64>,
        writing: Writing<'_>,
    ) -> Result<turn_run::Reply> {
        left::go_on(&self.0, left, chat, reservation, headroom, writing).await
    }

    fn settled(&self, chat: &str, agent: &str) {
        let key = (chat.to_owned(), agent.to_owned());
        self.0.peers.rest(&key);
        self.0.left.lock().unwrap().remove(&key);
    }

    async fn offer(
        &self,
        chat: &Chat,
        reservation: &mut Reservation,
        model: Option<&str>,
        effort: Option<&str>,
    ) -> Result<Value> {
        let folder = cwd(&self.0, chat, &reservation.agent).await?;
        let (mut live, _) = acquire(&self.0, chat, reservation, &folder, &mut None, false)
            .await
            .map_err(|error| Error::engine(error.to_string()))?;
        if let Some(model) = model {
            infrastructure::engines::models::select(&mut live.peer, model).await?;
        }
        if let Some(effort) = effort {
            infrastructure::engines::models::select_effort(&mut live.peer, effort).await?;
        }
        let offered = live.peer.models.response();
        self.0.peers.keep(reservation.slot.key(), live);
        Ok(offered)
    }

    async fn identity_apart(&self, agent: &Value) -> Result<Identity> {
        let identity = crate::agents::sync(&self.0, field(agent, "id"), None).await?;
        let mut said = who(agent);
        said.text = crate::agents::prompt(&identity);
        Ok(said)
    }

    async fn ask_apart(&self, engine: &acp::Engine, prompt: String) -> Result<String> {
        let cwd = self.0.config.data.join("scratch").join("side-question");
        let auth = self.0.apikeys.engine_auth(&engine.key).map_err(|error| {
            Error::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "keychain_unavailable",
                error.to_string(),
            )
        })?;
        Ok(peers::ask_apart(engine, &cwd, auth, prompt).await?)
    }

    fn in_space(&self, chat: &mut Chat, space: &str) {
        chat.data["space_id"] = json!(space);
    }

    fn close_memory(&self, chat: &str, agent: &str) -> Option<Arc<application::memory::Turn>> {
        let turn = self.0.turns.memory(chat, agent);
        self.0.turns.set_memory(chat, agent, None);
        turn
    }

    async fn receipt(
        &self,
        tx: &mut Tx,
        turn: Option<&application::memory::Turn>,
        reading: Value,
        learning: &str,
    ) -> Result<Value> {
        Ok(crate::memory::receipt(tx.conn(), turn, reading, learning).await?)
    }

    async fn turn_over(
        &self,
        tx: &mut Tx,
        chat: &Chat,
        ended: &turn_run::TurnEnd<'_>,
        message: &mut Value,
    ) -> Result<()> {
        let stopping = self.0.shutting_down.load(Ordering::Acquire);
        if chat.kind == Kind::Issue {
            let mut tx = work_area::within(tx.conn());
            return Ok(
                ending::on_issue_turn(&mut tx, chat.id(), ended.run, ended.end, stopping).await?,
            );
        }
        // A turn that a stop broke off is no result: the next server finds the handoff lost.
        if stopping && ended.end.state != TurnState::Completed {
            return Ok(());
        }
        if let Some(run) = chat.data["report_run"].as_str() {
            application::work::reports::clear(&mut work_area::within(tx.conn()), chat.id(), run)
                .await?;
        }
        if ended.end.state == TurnState::Completed
            && let Some(goals) = chat.data["report_goals"].as_array()
            && !goals.is_empty()
        {
            let info = chat_area::info(chat);
            application::work::reports::adopt(
                &mut work_area::within(tx.conn()),
                &info,
                goals,
                message,
            )
            .await?;
        }
        let (state, error) = (ended.end.state.name(), ended.end.error.as_deref());
        crate::goal::handoff::on_turn(tx.conn(), chat, ended.agent, state, error, ended.words).await
    }

    async fn broke(&self, chat: &Chat, agent: &str, error: &str) {
        if chat.kind == Kind::Issue {
            let _ = crate::goal::issue_broke(&self.0, chat, error).await;
            return;
        }
        if !self.0.shutting_down.load(Ordering::Acquire) {
            let _ = crate::goal::handoff::turn_failed(&self.0, chat, agent, error).await;
        }
    }

    async fn metrics_changed(&self, tx: &mut Tx) -> Result<()> {
        Ok(ops::metrics_changed(tx.conn()).await?)
    }

    async fn is_home(&self, tx: &mut Tx, chat: &Chat) -> bool {
        crate::home::is_home(tx.conn(), chat).await
    }

    async fn directive(&self, tx: &mut Tx, chat: &Chat) -> Result<Option<String>> {
        crate::home::directive(tx.conn(), chat).await
    }

    async fn try_engine(&self, engine: &acp::Engine, agent: Option<&str>) -> Result<Value> {
        let skills = match agent {
            Some(agent) => {
                let mut db = store::connection().await?;
                let harness = crate::mcp::harness_of(&engine.key);
                crate::skills::agent_skills_for(&mut db, agent, harness).await?
            }
            None => vec![],
        };
        let data = &self.0.config.data;
        Ok(infrastructure::chat::peers::probe(data, engine, &self.0.apikeys, &skills).await?)
    }

    async fn space_name(&self, tx: &mut Tx, space: &str) -> Result<String> {
        let (space, _) = store::get(tx.conn(), "space", space).await?;
        Ok(field(&space, "name").into())
    }

    async fn source_names(&self, tx: &mut Tx, space: &str) -> Result<Vec<String>> {
        let sources = store::list(tx.conn(), "source", Some(space)).await?;
        Ok(sources
            .iter()
            .map(|source| field(source, "name").into())
            .collect())
    }

    async fn space(&self, tx: &mut Tx, space: &str) -> Result<Space> {
        let (stored, _) = workspace::get_space(tx.conn(), space).await?;
        let sources = store::list(tx.conn(), "source", Some(space))
            .await?
            .iter()
            .map(|source| Source {
                id: field(source, "id").into(),
                name: field(source, "name").into(),
                path: field(source, "path").into(),
                url: field(source, "url").into(),
                repo: source["kind"] == "repo",
            })
            .collect();
        Ok(Space {
            name: field(&stored, "name").into(),
            sources,
        })
    }

    async fn roster(&self, tx: &mut Tx, chat: &Chat, agent: &str) -> Result<String> {
        crate::goal::handoff::roster(tx.conn(), &self.0, chat, agent).await
    }

    async fn open_proposals(&self, tx: &mut Tx, chat: &Chat) -> Result<Vec<(String, String)>> {
        let goals = store::list(tx.conn(), "goal", Some(chat.space())).await?;
        Ok(application::work::drafts::proposed_in(&goals, chat.id()))
    }

    async fn outcomes(&self, tx: &mut Tx, chat: &str) -> Result<String> {
        crate::goal::handoff::outcomes(tx.conn(), chat).await
    }

    async fn memory_on(&self, tx: &mut Tx, agent: &str) -> bool {
        crate::memory::memory_on(tx.conn(), agent).await
    }

    async fn recall(&self, agent: &str, space: &str, task: &str) -> (String, Value, &'static str) {
        let (notes, retrieval) = crate::memory::of(&self.0)
            .recall(agent, space, task, application::memory::TOP_K)
            .await
            .map(|found| (found.notes, found.retrieval))
            .unwrap_or_else(|error| {
                eprintln!("memory recall failed: {error}");
                (vec![], "unavailable")
            });
        let (memory, included) = domain::memory::prompt_block(&notes);
        (memory, json!(api::memory::included(&included)), retrieval)
    }
}

fn who(profile: &Value) -> Identity {
    Identity {
        name: field(profile, "name").into(),
        role: field(profile, "role").into(),
        can_lead: profile["can_lead"] == true,
        text: crate::agents::prompt(profile),
    }
}

/// Adds what the engine's listener measured.
trait Take {
    fn take(&mut self, stats: RunStats, engine: &acp::Engine);
}

impl Take for Measured {
    fn take(&mut self, stats: RunStats, engine: &acp::Engine) {
        self.cost = stats.turn_cost();
        self.ttft_ms = stats.ttft_ms.map(|ms| ms as u64);
        self.permission_wait_ms = stats.permission_wait_ms as u64;
        self.context_used = stats.context_used;
        self.context_size = stats.context_size;
        self.stderr_tail = stats.stderr_tail;
        self.total = stats
            .cumulative_cost
            .zip(stats.native_id)
            .map(|(total, native)| (acp::probe_key(engine), native, total));
    }
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn compose(
    daemon: &Arc<Daemon>,
    chat: &Chat,
    agent: &Value,
    engine: &acp::Engine,
    task: &str,
    trigger: &str,
    resumed: bool,
    last_preamble_hash: Option<&str>,
) -> Result<(String, String)> {
    let composed = chat_area::cases(daemon.clone())
        .compose(application::chat::prompt::Wanted {
            origin: chat,
            chat: &turn_chat(chat),
            agent: field(agent, "id"),
            identity: &who(agent),
            engine_read_only: engine.read_only(),
            task,
            note: None,
            trigger,
            opened: &Opened {
                resumed,
                preamble_hash: last_preamble_hash.map(str::to_owned),
                studio_tools: true,
                delivered_skills: vec![],
            },
        })
        .await?;
    Ok((composed.text, composed.preamble_hash))
}

struct Telling<'a> {
    daemon: &'a Arc<Daemon>,
    chat: &'a Chat,
    agent: &'a Value,
    engine: &'a acp::Engine,
}

impl Listener for Telling<'_> {
    async fn delta(&self, msg: &Value, delta: &Value, at: &Progress) -> domain::Result<()> {
        infrastructure::chat::delta(&ActivityLog, &self.chat.topic(), msg, delta, at).await?;
        hub::notify(self.daemon);
        Ok(())
    }

    async fn permission(&self, params: &Value) -> anyhow::Result<Value> {
        let answer =
            permission::request(self.daemon, self.chat, self.agent, self.engine, params).await?;
        Ok(answer)
    }
}
