use std::any::Any;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::prelude::Inject;
use serde_json::{Value, json};

use application::chat::run::{
    self as turn_run, Ask, Identity, IssueChat, Measured, Opened, Stage, StoredChat, Turn,
    TurnChat, Writing,
};
use domain::chat::prompt::{Source, Space};
use domain::chat::turn::EngineUsage;
use infrastructure::chat::listen::{self, Listener, RunStats, Scene};
use infrastructure::chat::peers::{self, Delivery, Live, Seat, Tools};
use infrastructure::chat::turns;
use infrastructure::db::OwnSession;

#[cfg(test)]
pub(crate) use infrastructure::chat::files::file_request;

use crate::{
    Daemon, acp,
    chat::{self, Chat, Kind},
    chat_area,
    http::{Error, Result, workspace},
    hub::{self, ActivityLog, Running},
    mcp, ops, permission,
    store::{self, field},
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

/// The chat's own choice (a handoff sets one), else the model in the agent's settings.
async fn wanted_model(chat: &Chat, agent: &str, engine: &str) -> anyhow::Result<Value> {
    let fits = |model: &Value| model["engine_id"] == engine && model["agent_id"] == agent;
    let mut model = if fits(&chat.data["model"]) {
        chat.data["model"].clone()
    } else {
        let mut db = store::connection().await?;
        let home = crate::chat::lookup(&mut db, crate::chat::Kind::Agent, agent).await?;
        home.map(|data| data["model"].clone())
            .filter(fits)
            .unwrap_or(Value::Null)
    };
    if fits(&chat.data["effort"]) {
        model["effort_id"] = chat.data["effort"]["id"].clone();
    }
    Ok(model)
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
    let plan = crate::access::level(&mut db, chat).await? == "plan";
    Ok(strict_read_only(chat, engine, plan))
}

pub fn can_start(engine: &acp::Engine, read_only: bool) -> Result<()> {
    let installed = crate::exec::executable(Path::new(&engine.command)).is_some();
    Ok(domain::chat::turn::can_start(
        read_only,
        engine.read_only(),
        installed,
    )?)
}

pub fn launch(
    daemon: &Inject<Daemon>,
    chat: Chat,
    reservation: Reservation,
    text: String,
    trigger: String,
) {
    start(Arc::from(daemon.clone()), chat, reservation, text, trigger);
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

/// Runs a turn to its end. A goal reads the state, the error and the tokens of the answer.
pub async fn run(
    daemon: &Arc<Daemon>,
    chat: Chat,
    reservation: Reservation,
    text: &str,
    trigger: &str,
) -> Value {
    let turn = Turn {
        chat,
        place: reservation,
    };
    let ended = chat_area::cases(daemon.clone())
        .run(turn, text, trigger)
        .await;
    let usage = ended.usage.map_or(Value::Null, |usage| {
        json!({"inputTokens":usage.input,"outputTokens":usage.output,
            "totalTokens":usage.total,"cachedReadTokens":usage.cached})
    });
    let mut outcome = json!({"state":ended.state.name(),"usage":usage});
    if let Some(error) = ended.error {
        outcome["error"] = json!(error);
    }
    outcome
}

pub async fn mark_queued(
    tx: &mut SqliteConnection,
    chat: &Chat,
    items: &[QueuedTurn],
    state: &str,
    error: Option<&str>,
) {
    for item in items {
        if let Ok(Some((seq, raw))) =
            sqlx::query_as::<_, (i64, String)>("SELECT seq, data FROM messages WHERE id = ?")
                .bind(&item.message_id)
                .fetch_optional(&mut *tx)
                .await
            && let Ok(mut msg) = store::parse(&raw)
        {
            msg["seq"] = json!(seq);
            msg["state"] = json!(state);
            if let Some(error) = error {
                msg["error"] = json!(error);
            }
            let _ = chat::save_message(tx, &msg).await;
            let _ = hub::emit(tx, &chat.topic(), "message.completed", &msg).await;
        }
    }
}

pub(crate) async fn next_queued(
    daemon: &Arc<Daemon>,
    chat: &Chat,
    agent_id: &str,
) -> Option<(Reservation, String, String)> {
    let chats = chat_area::cases(daemon.clone());
    application::chat::send::next(&chats.db, &chats.node, chat, agent_id).await
}

pub async fn side_question(
    daemon: &Daemon,
    agent: &Value,
    engine: &acp::Engine,
    question: &str,
    quote: Option<&str>,
    history: &[(String, String)],
) -> Result<String> {
    // TODO: side questions are not counted against the engine's two-turn limit or budget accounting
    can_start(engine, true)?;
    let identity = crate::agents::sync(daemon, field(agent, "id"), None).await?;
    let cwd = daemon.config.data.join("scratch").join("side-question");
    let engine_auth = daemon.apikeys.engine_auth(&engine.key).map_err(|err| {
        Error::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "keychain_unavailable",
            err.to_string(),
        )
    })?;

    let mut prompt = format!(
        "Agent: {} ({})\n{}",
        field(agent, "name"),
        field(agent, "role"),
        crate::agents::prompt(&identity)
    );
    prompt.push_str(
        "Answer the following isolated side question concisely and directly. This is a read-only side panel: do not modify files or run commands.\n\n",
    );
    if let Some(quote) = quote.filter(|q| !q.is_empty()) {
        prompt.push_str("Quoted excerpt:\n");
        for line in quote.lines() {
            prompt.push_str("> ");
            prompt.push_str(line);
            prompt.push('\n');
        }
        prompt.push('\n');
    }
    if !history.is_empty() {
        prompt.push_str("Side-question history:\n");
        for (role, text) in history {
            prompt.push_str(&format!("{role}: {text}\n"));
        }
        prompt.push('\n');
    }
    prompt.push_str(&format!("Question:\n{question}"));
    Ok(peers::ask_apart(engine, &cwd, engine_auth, prompt).await?)
}

async fn cwd(daemon: &Daemon, chat: &Chat, agent: &str) -> Result<PathBuf> {
    if chat.kind == Kind::Issue {
        return Ok(PathBuf::from(field(&chat.data, "cwd")));
    }
    if chat.kind == Kind::Session
        && let Some(id) = chat.data["worktree_id"].as_str()
    {
        let tree = {
            let mut db = store::connection().await?;
            match store::get(&mut db, "worktree", id).await {
                Ok((tree, _)) => tree,
                Err(error) if error.0 == axum::http::StatusCode::NOT_FOUND => {
                    return Err(Error::conflict("The session worktree is unavailable"));
                }
                Err(error) => return Err(error),
            }
        };
        let path = PathBuf::from(field(&tree, "path"));
        if tree["state"] != "active" || !path.is_dir() {
            return Err(Error::conflict("The session worktree is unavailable"));
        }
        if tree["external"] == true
            && workspace::git(&path, &["branch", "--show-current"]).await? != tree["branch"]
        {
            return Err(Error::conflict(
                "The attached checkout is no longer on the session branch",
            ));
        }
        return Ok(path);
    }
    let path = daemon
        .config
        .data
        .join("scratch")
        .join(chat.id())
        .join(agent);
    tokio::fs::create_dir_all(&path).await?;
    Ok(path)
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
        mcp::select(
            &mut db,
            &self.daemon.config.data,
            &self.engine.key,
            self.agent,
            self.chat_kind,
            mcp::negotiated(&self.engine.key),
        )
        .await
    }
}

impl Tools for Around<'_> {
    async fn revision(&self) -> anyhow::Result<String> {
        Ok(self.selection().await?.revision)
    }

    async fn deliver(&self, http: bool, skill_dirs: bool) -> anyhow::Result<Delivery> {
        let selection = self.selection().await?;
        let (extra_mcp, skill_refs) = (selection.servers, selection.skills);
        let (skill_dirs, delivered_skills) = if skill_dirs {
            (
                crate::skills::skill_dirs(&self.daemon.config.data, &skill_refs),
                crate::skills::delivered_skill_records(&skill_refs),
            )
        } else {
            (vec![], vec![])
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
    let mut model = wanted_model(chat, &reservation.agent, &engine.id()).await?;
    // The model picker must still open when a required model is missing, or no other can be picked.
    if !strict && model.is_object() {
        model["required"] = json!(false);
    }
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
    };
    daemon.peers.acquire(seat, &around, stderr).await
}

pub async fn configure_model(
    daemon: &Inject<Daemon>,
    chat: &Chat,
    reservation: &Reservation,
    wanted: Option<&str>,
    effort: Option<&str>,
) -> Result<Value> {
    let daemon = Arc::from(daemon.clone());
    let cwd = cwd(&daemon, chat, &reservation.agent).await?;
    let (mut live, _) = acquire(&daemon, chat, reservation, &cwd, &mut None, false)
        .await
        .map_err(|error| Error::engine(error.to_string()))?;
    if let Some(wanted) = wanted {
        infrastructure::engines::models::select(&mut live.peer, wanted).await?;
    }
    if let Some(effort) = effort {
        infrastructure::engines::models::select_effort(&mut live.peer, effort).await?;
    }
    let models = live.peer.models.response();
    daemon.peers.keep(reservation.slot.key(), live);
    Ok(models)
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
        run_id: text("run_id"),
    })
}

fn engine_usage(raw: &Value) -> Option<EngineUsage> {
    raw.is_object().then(|| EngineUsage {
        input: raw["inputTokens"].as_i64(),
        output: raw["outputTokens"].as_i64(),
        total: raw["totalTokens"].as_i64(),
        cached: raw["cachedReadTokens"].as_f64().map(|cached| cached as i64),
    })
}

/// The transaction of the chat use cases.
type Tx = OwnSession<ActivityLog>;

impl Stage<Tx> for Running {
    /// The engine, and whether it remembers the chat.
    type Open = (Live, bool);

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
        let images = infrastructure::chat::attachments::deliver(
            &self.0.config.data,
            ask.trigger,
            &reservation.agent,
            live.images,
            &mut ask.text,
        )
        .await?;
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
            input,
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
                if stop_reason != "end_turn" && stop_reason != "cancelled" {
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
        agent: &str,
        state: &str,
        error: Option<&str>,
        words: &str,
    ) -> Result<()> {
        crate::goal::handoff::on_turn(tx.conn(), chat, agent, state, error, words).await
    }

    async fn broke(&self, chat: &Chat, agent: &str, error: &str) {
        let _ = crate::goal::handoff::turn_failed(&self.0, chat, agent, error).await;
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
        Ok(store::list(tx.conn(), "goal", Some(chat.space()))
            .await?
            .iter()
            .filter(|goal| goal["status"] == "proposed" && field(goal, "session_id") == chat.id())
            .map(|goal| (field(goal, "id").into(), field(goal, "title").into()))
            .collect())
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
    async fn delta(&self, msg: &Value, delta: &Value) -> domain::Result<()> {
        let told = async {
            let mut db = store::connection().await?;
            let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
            chat::save_message(&mut tx, msg).await?;
            hub::emit(&mut tx, &self.chat.topic(), "message.delta", delta).await?;
            tx.commit().await?;
            hub::notify(self.daemon);
            Ok::<_, Error>(())
        };
        told.await.map_err(chat_area::failed)
    }

    async fn permission(&self, params: &Value) -> anyhow::Result<Value> {
        let answer =
            permission::request(self.daemon, self.chat, self.agent, self.engine, params).await?;
        Ok(answer)
    }
}
