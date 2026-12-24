use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::http::StatusCode;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::prelude::Inject;
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::{
    Daemon, acp,
    chat::{self, Chat, Kind},
    http::{self, Error, Result, workspace},
    hub, mcp, ops, permission, runs,
    store::{self, field},
};

type Key = (String, String);

#[derive(Default)]
pub struct Turns {
    active: Arc<Mutex<HashMap<Key, Active>>>,
    queued: Arc<Mutex<HashMap<Key, VecDeque<QueuedTurn>>>>,
}
pub struct QueuedTurn {
    pub chat: Chat,
    pub agent: Value,
    pub engine: acp::Engine,
    pub message_id: String,
    pub text: String,
    pub has_files: bool,
}
struct Active {
    engine: String,
    stop: watch::Sender<bool>,
    waiting: bool,
    memory: Option<Arc<application::memory::Turn>>,
}
pub struct Reservation {
    active: Arc<Mutex<HashMap<Key, Active>>>,
    key: Key,
    pub agent: String,
    profile: Value,
    engine: acp::Engine,
    stop: watch::Receiver<bool>,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        if let Ok(mut active) = self.active.lock() {
            active.remove(&self.key);
        }
    }
}

impl Turns {
    pub async fn admit(
        &self,
        db: &mut SqliteConnection,
        chat: &Chat,
        agent: &Value,
        engine: &acp::Engine,
    ) -> Result<Reservation> {
        if let Some(card) = ops::blocked(db, chat.space(), field(agent, "id"), &engine.id()).await?
        {
            return Err(Error::budget(&card));
        }
        let read_only = strict_read_only(
            chat,
            engine,
            crate::access::level(db, chat).await? == "plan",
        );
        can_start(engine, read_only)?;
        self.reserve(chat, agent, engine)
    }

    pub fn reserve(&self, chat: &Chat, agent: &Value, engine: &acp::Engine) -> Result<Reservation> {
        let id = field(agent, "id").to_owned();
        let key = (chat.id().to_owned(), id.clone());
        let mut active = self.active.lock().map_err(|_| Error::internal())?;
        if active.contains_key(&key)
            || (chat.read_only() && active.keys().any(|(other, _)| other == chat.id()))
        {
            return Err(Error::conflict("A turn is already running in this chat"));
        }
        let engine_id = engine.id();
        if active
            .values()
            .filter(|item| item.engine == engine_id)
            .count()
            >= 2
        {
            return Err(Error::new(
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                "This engine already has two running turns",
            ));
        }
        let (stop, rx) = watch::channel(false);
        active.insert(
            key.clone(),
            Active {
                engine: engine_id,
                stop,
                waiting: false,
                memory: None,
            },
        );
        Ok(Reservation {
            active: self.active.clone(),
            key,
            agent: id,
            profile: agent.clone(),
            engine: engine.clone(),
            stop: rx,
        })
    }

    pub fn agent_running(&self, chat: &str, agent: &str) -> bool {
        self.active
            .lock()
            .is_ok_and(|active| active.contains_key(&(chat.to_owned(), agent.to_owned())))
    }

    pub fn busy(&self, chat: &str) -> bool {
        self.active
            .lock()
            .is_ok_and(|active| active.keys().any(|(id, _)| id == chat))
    }

    pub fn is_busy_for(&self, chat: &Chat, agent: &str) -> bool {
        let Ok(active) = self.active.lock() else {
            return false;
        };
        let key = (chat.id().to_owned(), agent.to_owned());
        active.contains_key(&key)
            || (chat.read_only() && active.keys().any(|(other, _)| other == chat.id()))
    }

    pub fn enqueue(&self, turn: QueuedTurn) -> Result<()> {
        let key = (
            turn.chat.id().to_owned(),
            field(&turn.agent, "id").to_owned(),
        );
        let mut queued = self.queued.lock().map_err(|_| Error::internal())?;
        queued.entry(key).or_default().push_back(turn);
        Ok(())
    }

    pub fn take_queued(&self, chat: &str, agent: &str) -> Vec<QueuedTurn> {
        let Ok(mut queued) = self.queued.lock() else {
            return vec![];
        };
        queued
            .remove(&(chat.to_owned(), agent.to_owned()))
            .map(|items| items.into_iter().collect())
            .unwrap_or_default()
    }

    pub fn cancel_queued(&self, chat: &str, message_id: &str) -> bool {
        let Ok(mut queued) = self.queued.lock() else {
            return false;
        };
        let mut found = false;
        queued.retain(|(chat_id, _), items| {
            if chat_id == chat
                && let Some(pos) = items.iter().position(|item| item.message_id == message_id)
            {
                items.remove(pos);
                found = true;
            }
            !items.is_empty()
        });
        found
    }

    pub fn status(&self, agent: &str) -> &'static str {
        let Ok(active) = self.active.lock() else {
            return "idle";
        };
        let turns = active
            .iter()
            .filter(|((_, id), _)| id == agent)
            .map(|(_, value)| value);
        let mut working = false;
        for turn in turns {
            if turn.waiting {
                return "waiting";
            }
            working = true;
        }
        if working { "working" } else { "idle" }
    }

    pub fn memory(&self, chat: &str, agent: &str) -> Option<Arc<application::memory::Turn>> {
        self.active
            .lock()
            .ok()?
            .get(&(chat.to_owned(), agent.to_owned()))?
            .memory
            .clone()
    }

    fn set_memory(&self, chat: &str, agent: &str, turn: Option<Arc<application::memory::Turn>>) {
        if let Ok(mut active) = self.active.lock()
            && let Some(item) = active.get_mut(&(chat.to_owned(), agent.to_owned()))
        {
            item.memory = turn;
        }
    }

    pub fn waiting(&self, chat: &str, agent: &str, waiting: bool) {
        if let Ok(mut active) = self.active.lock()
            && let Some(turn) = active.get_mut(&(chat.to_owned(), agent.to_owned()))
        {
            turn.waiting = waiting;
        }
    }

    pub fn stop(&self, chat: &str) {
        if let Ok(active) = self.active.lock() {
            for ((id, _), item) in &*active {
                if id == chat {
                    item.stop.send_replace(true);
                }
            }
        }
    }
}

#[derive(Default)]
pub struct Peers(Mutex<HashMap<Key, IdlePeer>>);
impl Peers {
    pub(crate) fn evict(&self, reservation: &Reservation) {
        self.0.lock().unwrap().remove(&reservation.key);
    }

    pub fn clear(&self) {
        if let Ok(mut map) = self.0.lock() {
            map.clear();
        }
    }
}
struct IdlePeer {
    peer: acp::Peer,
    engine: String,
    tag: String,
    cwd: PathBuf,
    _lease: Option<mcp::Lease>,
    images: bool,
    delivered_skills: Vec<Value>,
    config_rev: u64,
    selection_rev: String,
    read_only: bool,
    cumulative_cost: Option<i64>,
    preamble_hash: Option<String>,
    model: Value,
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

async fn apply_model(peer: &mut acp::Peer, model: &Value) -> anyhow::Result<()> {
    // Outside a job, a saved model or effort the engine no longer offers is skipped.
    if let Some(id) = model["id"].as_str()
        && (model["required"] == true || peer.models.items.iter().any(|v| v["id"] == id))
    {
        infrastructure::engines::models::select(peer, id).await?;
    }
    if let Some(effort) = model["effort_id"].as_str()
        && peer.models.efforts.iter().any(|v| v["id"] == effort)
    {
        infrastructure::engines::models::select_effort(peer, effort).await?;
    }
    Ok(())
}

pub fn strict_read_only(chat: &Chat, engine: &acp::Engine, plan: bool) -> bool {
    plan || (chat.read_only() && (engine.read_only() || chat.kind == chat::Kind::Issue))
}

// Codex sends MCP approvals without a title; the earlier tool_call update carries it.
fn fill_tool_title(params: &mut Value, msg: &Value) {
    let call = &params["toolCall"];
    if !field(call, "title").is_empty() {
        return;
    }
    let id = field(call, "toolCallId");
    let title = msg["parts"]
        .as_array()
        .and_then(|parts| parts.iter().find(|part| part["tool_call_id"] == id))
        .map(|part| part["title"].clone());
    if let Some(title) = title.filter(Value::is_string) {
        params["toolCall"]["title"] = title;
    }
}

pub fn ask_mode(chat: &Chat, engine: &acp::Engine) -> bool {
    chat.read_only() && !engine.read_only() && chat.kind != chat::Kind::Issue
}

pub async fn effective_read_only(chat: &Chat, engine: &acp::Engine) -> Result<bool> {
    let mut db = store::connection().await?;
    let plan = crate::access::level(&mut db, chat).await? == "plan";
    Ok(strict_read_only(chat, engine, plan))
}

pub fn read_only_unsupported() -> Error {
    Error::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "engine_unsupported",
        "The engine cannot enforce read-only mode",
    )
}

pub fn can_start(engine: &acp::Engine, read_only: bool) -> Result<()> {
    if read_only && !engine.read_only() {
        return Err(read_only_unsupported());
    }
    if crate::exec::executable(Path::new(&engine.command)).is_none() {
        return Err(Error::engine("Engine executable is missing"));
    }
    Ok(())
}

pub fn launch(
    daemon: &Inject<Daemon>,
    chat: Chat,
    reservation: Reservation,
    text: String,
    trigger: String,
) {
    let daemon = Arc::from(daemon.clone());
    laravel::task::spawn(async move {
        run(&daemon, chat, reservation, &text, &trigger).await;
    });
}

pub fn spawn_drain(daemon: &Inject<Daemon>, chat: Chat, agent_id: String) {
    let daemon = Arc::from(daemon.clone());
    laravel::task::spawn(async move {
        if let Some((reservation, text, trigger)) = next_queued(&daemon, &chat, &agent_id).await {
            run_loop(daemon, chat, reservation, text, trigger).await;
        }
    });
}

pub async fn run(
    daemon: &Arc<Daemon>,
    chat: Chat,
    mut reservation: Reservation,
    text: &str,
    trigger: &str,
) -> Value {
    let agent = reservation.agent.clone();
    let outcome = run_reported(daemon, &chat, &mut reservation, text, trigger).await;
    drop(reservation);
    let _ = status(daemon, &chat, &agent, false).await;
    if let Some((next_res, next_text, next_trigger)) = next_queued(daemon, &chat, &agent).await {
        let daemon = daemon.clone();
        let chat = chat.clone();
        laravel::task::spawn(async move {
            run_loop(daemon, chat, next_res, next_text, next_trigger).await;
        });
    }
    outcome.unwrap_or_else(|error| json!({"state":"failed","error":error.to_string()}))
}

async fn run_loop(
    daemon: Arc<Daemon>,
    chat: Chat,
    mut reservation: Reservation,
    mut text: String,
    mut trigger: String,
) {
    loop {
        let agent = reservation.agent.clone();
        let _ = run_reported(&daemon, &chat, &mut reservation, &text, &trigger).await;
        drop(reservation);
        let _ = status(&daemon, &chat, &agent, false).await;
        let Some((next_res, next_text, next_trigger)) = next_queued(&daemon, &chat, &agent).await
        else {
            break;
        };
        reservation = next_res;
        text = next_text;
        trigger = next_trigger;
    }
}

async fn run_reported(
    daemon: &Arc<Daemon>,
    chat: &Chat,
    reservation: &mut Reservation,
    task: &str,
    trigger: &str,
) -> Result<Value> {
    let outcome = run_turn(daemon, chat, reservation, task, trigger).await;
    if let Err(error) = &outcome {
        let agent = &reservation.agent;
        let _ = crate::goal::handoff::turn_failed(daemon, chat, agent, &error.to_string()).await;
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
    let mut items = daemon.turns.take_queued(chat.id(), agent_id);
    if items.is_empty() {
        return None;
    }
    let agent = items[0].agent.clone();
    let engine = items[0].engine.clone();
    let mut db = store::connection().await.ok()?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await.ok()?;
    match daemon.turns.admit(&mut tx, chat, &agent, &engine).await {
        Ok(reservation) => {
            // Only the trigger message's files are delivered, so a file-bearing item ends the batch.
            let rest = match items.iter().position(|item| item.has_files) {
                Some(last) => items.split_off(last + 1),
                None => vec![],
            };
            mark_queued(&mut tx, chat, &items, "completed", None).await;
            if tx.commit().await.is_err() {
                return None;
            }
            for item in rest {
                let _ = daemon.turns.enqueue(item);
            }
            hub::notify(daemon);
            let combined = items
                .iter()
                .map(|item| item.text.as_str())
                .collect::<Vec<_>>()
                .join("\n\n");
            let trigger = items
                .last()
                .map(|item| item.message_id.clone())
                .unwrap_or_default();
            Some((reservation, combined, trigger))
        }
        Err(error) if error.0 == StatusCode::CONFLICT => {
            for item in items {
                let _ = daemon.turns.enqueue(item);
            }
            None
        }
        Err(error) => {
            if error.1 == "budget_exhausted" {
                let _ = ops::reconcile(&mut tx, Some(chat.space()), Some(agent_id)).await;
            }
            mark_queued(&mut tx, chat, &items, "failed", Some(&error.2)).await;
            let _ = crate::goal::handoff::on_turn(
                &mut tx,
                chat,
                agent_id,
                "failed",
                Some(&error.2),
                "",
            )
            .await;
            let _ = tx.commit().await;
            hub::notify(daemon);
            None
        }
    }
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
    tokio::fs::create_dir_all(&cwd).await?;
    let spawn_read_only = engine.read_only();
    let engine_auth = daemon.apikeys.engine_auth(&engine.key).map_err(|err| {
        Error::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "keychain_unavailable",
            err.to_string(),
        )
    })?;
    let mut peer = acp::Peer::spawn_with_auth(engine, &cwd, spawn_read_only, engine_auth.as_ref())
        .map_err(|err| Error::engine(err.to_string()))?;
    peer.initialize(&cwd, true)
        .await
        .map_err(|err| Error::engine(err.to_string()))?;
    peer.authenticate(engine_auth.as_ref())
        .await
        .map_err(|err| Error::engine(err.to_string()))?;
    peer.session(engine, &cwd, spawn_read_only, json!([]), &[], None)
        .await
        .map_err(|err| Error::engine(err.to_string()))?;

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

    let input = json!({
        "sessionId": peer.native_id,
        "prompt": [{"type": "text", "text": prompt}]
    });
    let answer = Mutex::new(String::new());
    tokio::time::timeout(
        Duration::from_secs(60),
        peer.call("session/prompt", input, |frame| {
            let answer = &answer;
            async move {
                if frame["method"] == "session/update" {
                    let update = &frame["params"]["update"];
                    if field(update, "sessionUpdate") == "agent_message_chunk" {
                        let chunk = field(&update["content"], "text");
                        if !chunk.is_empty()
                            && let Ok(mut buf) = answer.lock()
                        {
                            buf.push_str(chunk);
                        }
                    }
                    return Ok(acp::IncomingReply::None);
                }
                acp::setup(frame).await
            }
        }),
    )
    .await
    .map_err(|_| Error::engine("Side question timed out"))?
    .map_err(|err| Error::engine(err.to_string()))?;

    let text = answer
        .into_inner()
        .map_err(|_| Error::internal())?
        .trim()
        .to_owned();
    Ok(text)
}

async fn status(daemon: &Daemon, chat: &Chat, agent: &str, on: bool) -> Result<()> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    hub::emit(
        &mut tx,
        &chat.topic(),
        "session.typing",
        &json!({"agent_id":agent,"verb":"Responding","on":on}),
    )
    .await?;
    hub::emit(&mut tx,"node","agent.status",&json!({"agent_id":agent,"status":daemon.turns.status(agent),"doing":if on {"Responding"} else {""}})).await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(())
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

async fn acquire(
    daemon: &Arc<Daemon>,
    chat: &Chat,
    reservation: &Reservation,
    cwd: &Path,
    stats: Option<&Mutex<RunStats>>,
    strict: bool,
) -> anyhow::Result<(IdlePeer, bool)> {
    let canonical_cwd = cwd.canonicalize()?;
    let identity_root = crate::agents::folders(&daemon.config.data).root()?;
    if canonical_cwd.starts_with(&identity_root) || identity_root.starts_with(&canonical_cwd) {
        anyhow::bail!("Agent folders cannot be exposed as an engine workspace");
    }
    let engine = &reservation.engine;
    let engine_key = acp::probe_key(engine);
    let config_rev = daemon.config_rev();
    let read_only = effective_read_only(chat, engine).await?;
    let fs_read_only = read_only || chat.read_only();
    can_start(engine, read_only)?;
    let chat_kind = {
        let mut db = store::connection().await?;
        if crate::home::is_home(&mut db, chat).await {
            "home"
        } else {
            chat.kind.name()
        }
    };
    let current_rev = {
        let mut db = store::connection().await?;
        mcp::select(
            &mut db,
            &daemon.config.data,
            &engine.key,
            &reservation.agent,
            chat_kind,
            mcp::negotiated(&engine.key),
        )
        .await?
        .revision
    };
    let mut model = wanted_model(chat, &reservation.agent, &engine.id()).await?;
    // The model picker must still open when a required model is missing, or no other can be picked.
    if !strict && model.is_object() {
        model["required"] = json!(false);
    }
    let cached = daemon.peers.0.lock().unwrap().remove(&reservation.key);
    if let Some(mut cached) = cached
        && cached.config_rev == config_rev
        && cached.selection_rev == current_rev
        && cached.read_only == read_only
        && cached.engine == engine_key
        && cached.cwd == cwd
        && cached.peer.alive()
    {
        if cached.model != model {
            apply_model(&mut cached.peer, &model).await?;
            cached.model = model;
        }
        return Ok((cached, true));
    }
    let engine_auth = daemon
        .apikeys
        .engine_auth(&engine.key)
        .map_err(|err| anyhow::anyhow!("{err}"))?;
    let mut peer = acp::Peer::spawn_with_auth(engine, cwd, read_only, engine_auth.as_ref())?;
    let caps = match peer.initialize(cwd, fs_read_only).await {
        Ok(caps) => caps,
        Err(err) => {
            if let Some(stats) = stats
                && let Ok(mut guard) = stats.lock()
            {
                guard.stderr_tail = peer.stderr_tail();
            }
            return Err(err);
        }
    };
    peer.authenticate(engine_auth.as_ref()).await?;
    let capability = &caps["agentCapabilities"];
    let allow_http = capability["mcpCapabilities"]["http"] == true;
    mcp::remember_negotiated(
        &engine.key,
        mcp::Negotiated {
            http: allow_http,
            skill_dirs: peer.supports_additional_directories(),
        },
    );
    let selection = {
        let mut db = store::connection().await?;
        mcp::select(
            &mut db,
            &daemon.config.data,
            &engine.key,
            &reservation.agent,
            chat_kind,
            mcp::negotiated(&engine.key),
        )
        .await?
    };
    let (extra_mcp, skill_refs) = (selection.servers, selection.skills);
    let (skill_dirs, delivered_skills) = if peer.supports_additional_directories() {
        (
            crate::skills::skill_dirs(&daemon.config.data, &skill_refs),
            crate::skills::delivered_skill_records(&skill_refs),
        )
    } else {
        (vec![], vec![])
    };
    let lease = if allow_http || !extra_mcp.is_empty() {
        Some(mcp::Lease::issue(
            daemon,
            mcp::Scope {
                chat: chat.clone(),
                agent: reservation.agent.clone(),
            },
            allow_http,
            extra_mcp,
            &engine.key,
        )?)
    } else {
        None
    };
    let servers = lease
        .as_ref()
        .map_or_else(|| json!([]), |lease| lease.servers.clone());
    let saved: Option<(String, Option<i64>)> = if capability["loadSession"] == true {
        let mut db = store::connection().await?;
        sqlx::query_as(
            "SELECT native_id,cumulative_cost FROM engine_sessions WHERE chat_id=? AND agent_id=? AND engine_key=?",
        )
        .bind(chat.id())
        .bind(&reservation.agent)
        .bind(&engine_key)
        .fetch_optional(&mut *db)
        .await?
    } else {
        None
    };
    let native = saved.as_ref().map(|(id, _)| id.as_str());
    if let Err(err) = peer
        .session(engine, cwd, read_only, servers, &skill_dirs, native)
        .await
    {
        if let Some(stats) = stats
            && let Ok(mut guard) = stats.lock()
        {
            guard.stderr_tail = peer.stderr_tail();
        }
        return Err(err);
    }
    apply_model(&mut peer, &model).await?;
    let resumed = native == Some(&peer.native_id);
    let cumulative_cost = saved.filter(|_| resumed).and_then(|(_, cost)| cost);
    let mut db = store::connection().await?;
    sqlx::query("INSERT INTO engine_sessions (chat_id,agent_id,engine_key,native_id,cumulative_cost) VALUES (?,?,?,?,?)
        ON CONFLICT(chat_id,agent_id) DO UPDATE SET engine_key=excluded.engine_key,native_id=excluded.native_id,cumulative_cost=excluded.cumulative_cost")
        .bind(chat.id()).bind(&reservation.agent).bind(&engine_key).bind(&peer.native_id).bind(cumulative_cost)
        .execute(&mut *db).await?;
    crate::external_history::remember(&peer.native_id).await?;
    Ok((
        IdlePeer {
            peer,
            engine: engine_key,
            tag: store::id("idle"),
            cwd: cwd.to_path_buf(),
            _lease: lease,
            images: capability["promptCapabilities"]["image"] == true,
            delivered_skills,
            config_rev,
            selection_rev: selection.revision,
            read_only,
            cumulative_cost,
            preamble_hash: None,
            model,
        },
        resumed,
    ))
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
    let (mut live, _) = acquire(&daemon, chat, reservation, &cwd, None, false)
        .await
        .map_err(|error| Error::engine(error.to_string()))?;
    if let Some(wanted) = wanted {
        infrastructure::engines::models::select(&mut live.peer, wanted).await?;
    }
    if let Some(effort) = effort {
        infrastructure::engines::models::select_effort(&mut live.peer, effort).await?;
    }
    let models = live.peer.models.response();
    keep_peer(&daemon, reservation, live);
    Ok(models)
}

fn keep_peer(daemon: &Arc<Daemon>, reservation: &Reservation, mut peer: IdlePeer) {
    peer.tag = store::id("idle");
    let tag = peer.tag.clone();
    let key = reservation.key.clone();
    let mut cached = daemon.peers.0.lock().unwrap();
    let same_engine = cached
        .iter()
        .filter(|(_, value)| value.engine == peer.engine)
        .count();
    if same_engine >= 2
        && let Some(oldest) = cached
            .iter()
            .filter(|(_, value)| value.engine == peer.engine)
            .min_by_key(|(_, value)| &value.tag)
            .map(|(key, _)| key.clone())
    {
        cached.remove(&oldest);
    }
    cached.insert(key.clone(), peer);
    let daemon = Arc::downgrade(daemon);
    laravel::task::spawn(async move {
        tokio::time::sleep(Duration::from_secs(600)).await;
        if let Some(daemon) = daemon.upgrade()
            && let Ok(mut cached) = daemon.peers.0.lock()
            && cached.get(&key).is_some_and(|peer| peer.tag == tag)
        {
            cached.remove(&key);
        }
    });
}

#[allow(clippy::too_many_arguments)]
async fn compose_prompt(
    daemon: &Daemon,
    chat: &Chat,
    agent: &Value,
    engine: &acp::Engine,
    task: &str,
    trigger: &str,
    resumed: bool,
    last_preamble_hash: Option<&str>,
    memory_tools: bool,
) -> Result<(String, String, Value)> {
    let mut db = store::connection().await?;
    let leads = match chat.kind {
        Kind::Session => agent["can_lead"] == true,
        Kind::Agent => !crate::home::is_home(&mut db, chat).await,
        Kind::Issue => false,
    };
    let mut static_preamble = String::new();
    static_preamble.push_str(&format!(
        "Agent: {} ({})\n{}",
        field(agent, "name"),
        field(agent, "role"),
        crate::agents::prompt(agent)
    ));
    if ask_mode(chat, engine) {
        static_preamble.push_str(
            "Studio shows the user an approval prompt for every change you make with your tools. Use your tools normally and do not ask for confirmation in chat.\n",
        );
    } else if chat.read_only() {
        static_preamble.push_str("This conversation is read-only.\n");
    }
    if let Some(directive) = crate::home::directive(&mut db, chat).await? {
        static_preamble.push_str(&directive);
    }
    // The user already approved a handed-off brief, so its session does the work itself.
    if chat.kind == Kind::Session && agent["can_lead"] == true && chat.data["handoff_id"].is_null()
    {
        static_preamble.push_str(
            "Answer quick read-only requests (listing PRs, a status check, a lookup) directly with your tools. For multi-step work that changes files, work that ends in a PR, or a deep review, call `goal_propose` first and wait for the user to accept the proposal card before executing. A review goal is one issue of kind `review` with no extra `review` check. Propose only what the user asked: never add a write action or state change (marking a PR ready, pushing, merging, commenting) they did not request. Every issue and every `review` check runs a full agent session, so use the fewest issues. Handle small, single-step work directly. Group one objective with multiple steps into a single goal with issues (use `blocked_by` for ordering). For independent work, propose separate goals by calling `goal_propose` again without `goal_id`. To revise an existing proposed goal, call `goal_propose` with its `goal_id`.\n",
        );
    }
    if !chat.space().is_empty() {
        let (space, _) = workspace::get_space(&mut db, chat.space()).await?;
        static_preamble.push_str(&format!("Space: {}\n", field(&space, "name")));
        let sources = store::list(&mut db, "source", Some(chat.space())).await?;
        let session_cwd = if chat.kind == Kind::Session {
            Some(cwd(daemon, chat, field(agent, "id")).await?)
        } else {
            None
        };
        if let Some(dir) = &session_cwd {
            // Engines otherwise `cd` to the main clone path listed below.
            static_preamble.push_str(&format!(
                "Your working directory is the session worktree {}. Your shell already starts there: run commands directly and do not prefix them with cd.\n",
                dir.display()
            ));
        }
        for source in sources {
            let path = if session_cwd.is_some() && chat.data["source_id"] == source["id"] {
                ""
            } else if chat.data["source_id"] == source["id"] || source["kind"] != "repo" {
                field(&source, "path")
            } else {
                ""
            };
            static_preamble.push_str(&format!(
                "- {} {} {}\n",
                field(&source, "name"),
                path,
                field(&source, "url")
            ));
        }
    }
    if leads {
        let roster =
            crate::goal::handoff::roster(&mut db, daemon, chat, field(agent, "id")).await?;
        static_preamble.push_str(&roster);
    }
    let learning = if !crate::memory::memory_on(&mut db, field(agent, "id")).await {
        "disabled"
    } else if !memory_tools {
        "unavailable"
    } else {
        static_preamble.push_str(domain::memory::REFLECTION);
        "none"
    };
    let preamble_hash = crate::security::hash(&static_preamble);

    let mut prompt = String::new();
    if last_preamble_hash != Some(preamble_hash.as_str()) {
        prompt.push_str(&static_preamble);
    }
    if chat.kind == Kind::Session && agent["can_lead"] == true && !chat.space().is_empty() {
        let open: Vec<Value> = store::list(&mut db, "goal", Some(chat.space()))
            .await?
            .into_iter()
            .filter(|goal| goal["status"] == "proposed" && field(goal, "session_id") == chat.id())
            .collect();
        if !open.is_empty() {
            prompt.push_str(
                "Open proposed goals in this session (pass `goal_id` to `goal_propose` to revise in place):\n",
            );
            for goal in open {
                prompt.push_str(&format!(
                    "- {} — {}\n",
                    field(&goal, "id"),
                    field(&goal, "title")
                ));
            }
        }
    }
    if leads {
        prompt.push_str(&crate::goal::handoff::outcomes(&mut db, chat.id()).await?);
    }
    let (notes, retrieval) = crate::memory::of(daemon)
        .recall(
            field(agent, "id"),
            chat.space(),
            task,
            application::memory::TOP_K,
        )
        .await
        .map(|found| (found.notes, found.retrieval))
        .unwrap_or_else(|error| {
            eprintln!("memory recall failed: {error}");
            (vec![], "unavailable")
        });
    let (memory, included) = domain::memory::prompt_block(&notes);
    let included = api::memory::included(&included);
    prompt.push_str(&memory);
    if !resumed {
        let history = chat::messages(&mut db, chat.id(), 0, 13, true).await?;
        for message in history {
            if message["id"] == trigger || message["withdrawn"] == true {
                continue;
            }
            for part in message["parts"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|p| p["type"] == "text")
            {
                let text = field(part, "text").chars().take(2500).collect::<String>();
                prompt.push_str(&format!("{}: {text}\n", field(&message["author"], "kind")));
            }
        }
    }
    prompt.push_str(&format!("\nTask\n{task}"));
    Ok((
        prompt,
        preamble_hash,
        json!({"retrieval":retrieval,"included":included,"learning":learning}),
    ))
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn compose(
    daemon: &Daemon,
    chat: &Chat,
    agent: &Value,
    engine: &acp::Engine,
    task: &str,
    trigger: &str,
    resumed: bool,
    last_preamble_hash: Option<&str>,
) -> Result<(String, String)> {
    let (prompt, hash, _) = compose_prompt(
        daemon,
        chat,
        agent,
        engine,
        task,
        trigger,
        resumed,
        last_preamble_hash,
        true,
    )
    .await?;
    Ok((prompt, hash))
}

/// The reply's closing words: what it wrote after its last tool call, else before it.
fn final_text(parts: &Value) -> String {
    parts
        .as_array()
        .into_iter()
        .flat_map(|parts| parts.rsplit(|part| part["type"] == "tool"))
        .map(|run| {
            run.iter()
                .filter(|part| part["type"] == "text")
                .map(|part| field(part, "text"))
                .collect::<String>()
        })
        .find(|text| !text.trim().is_empty())
        .unwrap_or_default()
}

async fn run_turn(
    daemon: &Arc<Daemon>,
    chat: &Chat,
    reservation: &mut Reservation,
    task: &str,
    trigger: &str,
) -> Result<Value> {
    status(daemon, chat, &reservation.agent, true).await?;
    let started = std::time::Instant::now();
    let id = chat.data["run_id"]
        .as_str()
        .map_or_else(|| store::id("run"), str::to_owned);
    let issue = (chat.kind == Kind::Issue).then(|| chat.id());
    let wake_reason = if issue.is_some() {
        match field(&chat.data, "wake_reason") {
            "" => "assigned",
            other => other,
        }
    } else {
        "chat"
    };
    let mut record = json!({
        "id":id,"space_id":chat.space(),"agent_id":reservation.agent,"engine":reservation.engine.id(),
        "chat_id":chat.id(),"chat_kind":chat.kind.name(),
        "goal_id":chat.data["goal_id"],"issue_id":issue,
        "session_id":if chat.kind == Kind::Session {Some(chat.id())} else {chat.data["session_id"].as_str()},
        "state":"running","wake_reason":wake_reason,"wake":chat.data.get("wake").cloned().unwrap_or(Value::Null),
        "cost":null,"usage":null,"skills":[],"stop_reason":null,"ttft_ms":null,"permission_wait_ms":null,
        "elapsed_ms":null,"stderr_tail":null,"created_at":store::now(),
    });
    let mut msg = {
        let mut db = store::connection().await?;
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        let msg = chat::write_message(
            &mut tx,
            chat,
            json!({"kind":"agent","agent_id":reservation.agent}),
            json!([]),
            "streaming",
        )
        .await?;
        store::add(&mut tx, "run", issue.unwrap_or(chat.id()), &record).await?;
        run_event(&mut tx, chat, &record).await?;
        tx.commit().await?;
        hub::notify(daemon);
        msg
    };
    let stats = Mutex::new(RunStats::default());
    let result = prompt(daemon, chat, reservation, task, trigger, &mut msg, &stats).await;
    let memory_turn = daemon.turns.memory(chat.id(), &reservation.agent);
    daemon.turns.set_memory(chat.id(), &reservation.agent, None);
    let stats = stats.into_inner().map_err(|_| Error::internal())?;
    let _ = permission::cancel_pending(daemon, chat, &reservation.agent).await;
    let (stop, stop_reason, usage, delivered_skills) = match &result {
        Ok(outcome) => {
            let stop = if outcome.stop_reason == "cancelled" {
                "cancelled"
            } else if outcome.stop_reason == "end_turn" {
                "completed"
            } else {
                "failed"
            };
            (
                stop,
                Some(outcome.stop_reason.clone()),
                outcome.usage.clone(),
                outcome.delivered_skills.clone(),
            )
        }
        Err(_) => ("failed", None, None, vec![]),
    };
    msg["state"] = json!(stop);
    msg["completed_at"] = json!(store::now());
    let mut outcome = json!({"state": stop, "usage": usage.clone().unwrap_or(Value::Null), "delivered_skills": delivered_skills});
    let failure = match &result {
        Err(error) => Some(error.to_string()),
        Ok(_) if stop == "failed" => stop_reason.clone(),
        Ok(_) => None,
    };
    if let Some(error) = failure {
        msg["error"] = json!(error);
        outcome["error"] = json!(error);
    }
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let reading = msg
        .get("memory")
        .cloned()
        .unwrap_or_else(|| json!({"retrieval":"unavailable","included":[]}));
    let learning = reading["learning"].as_str().unwrap_or("unavailable");
    match crate::memory::receipt(&mut tx, memory_turn.as_deref(), reading.clone(), learning).await {
        Ok(receipt) => msg["memory"] = receipt,
        Err(error) => {
            eprintln!("memory receipt failed: {error}");
            msg["memory"] = json!({"retrieval":reading["retrieval"],"included":reading["included"],"learning":"failed","writes":[]});
        }
    }
    chat::save_message(&mut tx, &msg).await?;
    let answer = final_text(&msg["parts"]);
    crate::goal::handoff::on_turn(
        &mut tx,
        chat,
        &reservation.agent,
        stop,
        msg["error"].as_str(),
        &answer,
    )
    .await?;
    sqlx::query("DELETE FROM events WHERE type='message.delta' AND at < unixepoch()-3600")
        .execute(&mut *tx)
        .await?;
    hub::emit(&mut tx, &chat.topic(), "message.completed", &msg).await?;
    record["state"] = json!(if stop == "completed" { "ended" } else { stop });
    record["stop_reason"] = json!(stop_reason.as_deref().unwrap_or("error"));
    record["usage"] = runs::usage(&usage.clone().unwrap_or(Value::Null));
    record["skills"] = json!(delivered_skills);
    record["cost"] = json!(stats.turn_cost().map(domain::ops::dollars));
    record["elapsed_ms"] = json!(started.elapsed().as_millis());
    record["ttft_ms"] = json!(stats.ttft_ms);
    record["permission_wait_ms"] = json!(stats.permission_wait_ms);
    if stop == "failed" {
        record["stderr_tail"] = json!(stats.stderr_tail);
    }
    store::save(&mut tx, &record).await?;
    if let (Some(amount), Some(native_id)) = (stats.cumulative_cost, stats.native_id) {
        sqlx::query("UPDATE engine_sessions SET cumulative_cost=? WHERE chat_id=? AND agent_id=? AND engine_key=? AND native_id=?")
            .bind(amount).bind(chat.id()).bind(&reservation.agent).bind(acp::probe_key(&reservation.engine)).bind(native_id)
            .execute(&mut *tx).await?;
    }
    run_event(&mut tx, chat, &record).await?;
    ops::reconcile(&mut tx, Some(chat.space()), Some(&reservation.agent)).await?;
    ops::metrics_changed(&mut tx).await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(outcome)
}

struct TurnOutcome {
    stop_reason: String,
    usage: Option<Value>,
    delivered_skills: Vec<Value>,
}

async fn run_event(db: &mut SqliteConnection, chat: &Chat, run: &Value) -> Result<()> {
    let to = field(run, "state");
    let data = json!({"issue_id":run["issue_id"],"run_id":run["id"],"from":if to == "running" {"queued"} else {"running"},
        "to":to,"space_id":run["space_id"],"goal_id":run["goal_id"]});
    hub::emit(db, "node", "run.state_changed", &data).await?;
    if chat.kind == Kind::Issue {
        hub::emit(db, &chat.topic(), "run.state_changed", &data).await?;
        hub::emit(
            db,
            &format!("goal:{}", field(run, "goal_id")),
            "run.state_changed",
            &data,
        )
        .await?;
        hub::emit(
            db,
            &format!("space:{}", chat.space()),
            "run.state_changed",
            &data,
        )
        .await?;
    }
    Ok(())
}

#[derive(Default)]
struct RunStats {
    native_id: Option<String>,
    start: Option<std::time::Instant>,
    ttft_ms: Option<u128>,
    permission_wait_ms: u128,
    baseline_cost: Option<i64>,
    cumulative_cost: Option<i64>,
    stderr_tail: Option<String>,
}

const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(180);

pub(crate) fn turn_idle_timeout() -> Duration {
    std::env::var("LEGOS_TURN_IDLE_TIMEOUT_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|&ms| ms > 0)
        .map(Duration::from_millis)
        .unwrap_or(DEFAULT_IDLE_TIMEOUT)
}

impl RunStats {
    fn turn_cost(&self) -> Option<i64> {
        self.cumulative_cost.map(|amount| match self.baseline_cost {
            Some(baseline) if amount >= baseline => amount - baseline,
            _ => amount,
        })
    }
}

async fn prompt(
    daemon: &Arc<Daemon>,
    chat: &Chat,
    reservation: &mut Reservation,
    task: &str,
    trigger: &str,
    msg: &mut Value,
    stats: &Mutex<RunStats>,
) -> anyhow::Result<TurnOutcome> {
    let identity = crate::agents::sync(daemon, &reservation.agent, Some(chat)).await?;
    let cwd = cwd(daemon, chat, &reservation.agent).await?;
    let mut cancelled = reservation.stop.clone();
    let (mut live, resumed) = tokio::select! {
        peer = acquire(daemon,chat,reservation,&cwd,Some(stats), true) => peer?,
        _ = cancelled.wait_for(|stop| *stop) => return Ok(TurnOutcome {
            stop_reason: "cancelled".into(),
            usage: None,
            delivered_skills: vec![],
        }),
    };
    let delivered_skills = live.delivered_skills.clone();
    let mut profile = reservation.profile.clone();
    for key in ["soul", "soul_hash", "instructions", "instructions_hash"] {
        profile[key] = identity[key].clone();
    }
    let memory_tools = live
        ._lease
        .as_ref()
        .and_then(|lease| lease.servers.as_array())
        .is_some_and(|servers| servers.iter().any(|server| server["name"] == "legos"));
    let (mut task, preamble_hash, memory) = compose_prompt(
        daemon,
        chat,
        &profile,
        &reservation.engine,
        task,
        trigger,
        resumed,
        live.preamble_hash.as_deref(),
        memory_tools,
    )
    .await?;
    let images = crate::attachments::deliver(
        &daemon.config.data,
        trigger,
        &reservation.agent,
        live.images,
        &mut task,
    )
    .await?;
    let mut prompt = vec![json!({"type":"text","text":task})];
    prompt.extend(images);
    let input = json!({"sessionId":live.peer.native_id,"prompt":prompt});
    msg["memory"] = memory;
    let state = tokio::sync::Mutex::new(msg.clone());
    let budget_headroom = {
        let mut db = store::connection().await?;
        ops::headroom(&mut db, chat.space(), &reservation.agent).await?
    };
    let (budget_stop, mut budget_rx) = watch::channel(false);
    {
        let mut stats = stats.lock().map_err(|_| Error::internal())?;
        stats.start = Some(std::time::Instant::now());
        stats.baseline_cost = live.cumulative_cost;
        stats.native_id = Some(live.peer.native_id.clone());
    }
    let scope = FrameScope {
        daemon,
        chat,
        agent: &reservation.profile,
        engine: &reservation.engine,
        cwd: &cwd,
        read_only: live.read_only,
        message: &state,
        stats,
        budget_headroom,
        budget_stop,
        batch: tokio::sync::Mutex::new(Batch {
            pending: None,
            flushed: std::time::Instant::now(),
        }),
    };
    daemon.turns.set_memory(
        chat.id(),
        &reservation.agent,
        Some(Arc::new(application::memory::Turn::new(
            field(msg, "id"),
            trigger,
        ))),
    );
    let idle_timeout = turn_idle_timeout();
    let result = tokio::select! {
        biased;
        _ = reservation.stop.wait_for(|stop| *stop) => None,
        _ = budget_rx.wait_for(|stop| *stop) => None,
        reply = tokio::time::timeout(
            Duration::from_secs(900),
            live.peer.call_with_idle_timeout("session/prompt", input, Some(idle_timeout), |frame| scope.incoming(frame)),
        ) => Some(reply),
    };
    let budget_exceeded = *budget_rx.borrow();
    if result.is_some() || budget_exceeded {
        let mut current = state.lock().await;
        scope.flush(&mut current).await?;
    }
    *msg = state.into_inner();
    if budget_exceeded {
        let _ = tokio::time::timeout(Duration::from_secs(1), live.peer.cancel()).await;
        if let Ok(mut guard) = stats.lock() {
            guard.stderr_tail = live.peer.stderr_tail();
        }
        return Ok(TurnOutcome {
            stop_reason: "budget".into(),
            usage: None,
            delivered_skills,
        });
    }
    let Some(result) = result else {
        let _ = tokio::time::timeout(Duration::from_secs(1), live.peer.cancel()).await;
        return Ok(TurnOutcome {
            stop_reason: "cancelled".into(),
            usage: None,
            delivered_skills,
        });
    };
    let reply = match result {
        Ok(Ok(reply)) => reply,
        Ok(Err(err)) => {
            if let Ok(mut guard) = stats.lock() {
                guard.stderr_tail = live.peer.stderr_tail();
            }
            return Err(err);
        }
        Err(elapsed) => {
            if let Ok(mut guard) = stats.lock() {
                guard.stderr_tail = live.peer.stderr_tail();
            }
            return Err(elapsed.into());
        }
    };
    let usage = reply.get("usage").filter(|u| !u.is_null()).cloned();
    let amount = stats.lock().map_err(|_| Error::internal())?.cumulative_cost;
    live.cumulative_cost = amount.or(live.cumulative_cost);
    let stop_reason = field(&reply, "stopReason").to_owned();
    if stop_reason != "end_turn"
        && stop_reason != "cancelled"
        && let Ok(mut guard) = stats.lock()
    {
        guard.stderr_tail = live.peer.stderr_tail();
    }
    live.preamble_hash = Some(preamble_hash);
    keep_peer(daemon, reservation, live);
    Ok(TurnOutcome {
        stop_reason,
        usage,
        delivered_skills,
    })
}

struct FrameScope<'a> {
    daemon: &'a Daemon,
    chat: &'a Chat,
    agent: &'a Value,
    engine: &'a acp::Engine,
    cwd: &'a Path,
    read_only: bool,
    message: &'a tokio::sync::Mutex<Value>,
    stats: &'a Mutex<RunStats>,
    budget_headroom: Option<i64>,
    budget_stop: watch::Sender<bool>,
    batch: tokio::sync::Mutex<Batch>,
}

struct Batch {
    pending: Option<Value>,
    flushed: std::time::Instant,
}

const FLUSH_EVERY: Duration = Duration::from_millis(150);

impl FrameScope<'_> {
    async fn flush(&self, msg: &mut Value) -> Result<()> {
        let mut batch = self.batch.lock().await;
        self.write(&mut batch, msg).await
    }

    async fn write(&self, batch: &mut Batch, msg: &Value) -> Result<()> {
        batch.flushed = std::time::Instant::now();
        let Some(delta) = batch.pending.take() else {
            return Ok(());
        };
        let mut db = store::connection().await?;
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        chat::save_message(&mut tx, msg).await?;
        hub::emit(&mut tx, &self.chat.topic(), "message.delta", &delta).await?;
        tx.commit().await?;
        hub::notify(self.daemon);
        Ok(())
    }

    async fn incoming(&self, frame: Value) -> anyhow::Result<acp::IncomingReply> {
        let params = &frame["params"];
        match field(&frame, "method") {
            "session/request_permission" => {
                let mut msg = self.message.lock().await;
                self.flush(&mut msg).await?;
                let mut params = params.clone();
                fill_tool_title(&mut params, &msg);
                drop(msg);
                let start = std::time::Instant::now();
                let answer =
                    permission::request(self.daemon, self.chat, self.agent, self.engine, &params)
                        .await;
                self.stats
                    .lock()
                    .map_err(|_| Error::internal())?
                    .permission_wait_ms += start.elapsed().as_millis();
                Ok(acp::IncomingReply::Result(answer?))
            }
            "fs/read_text_file" | "fs/write_text_file" => match file_request(
                self.cwd,
                field(&frame, "method"),
                params,
                self.read_only || self.chat.read_only(),
            )
            .await
            {
                Ok(value) => Ok(acp::IncomingReply::Result(value)),
                Err(error) => Ok(acp::IncomingReply::Error {
                    code: -32000,
                    message: error.to_string(),
                }),
            },
            "session/update" => {
                let mut msg = self.message.lock().await;
                self.update(&params["update"], &mut msg).await?;
                Ok(acp::IncomingReply::None)
            }
            _ => Ok(acp::IncomingReply::None),
        }
    }

    async fn update(&self, update: &Value, msg: &mut Value) -> Result<()> {
        let parts = msg["parts"].as_array_mut().ok_or_else(Error::internal)?;
        let kind = field(update, "sessionUpdate");
        let delta = match kind {
            "usage_update" => {
                let cost = &update["cost"];
                if cost["currency"] == "USD"
                    && let Some(amount) = api::ops::amount(cost, "amount")
                        .ok()
                        .flatten()
                        .and_then(|amount| amount.micros())
                {
                    let mut stats = self.stats.lock().map_err(|_| Error::internal())?;
                    if stats
                        .cumulative_cost
                        .or(stats.baseline_cost)
                        .is_some_and(|previous| amount < previous)
                    {
                        stats.baseline_cost = None;
                    }
                    stats.cumulative_cost = Some(amount);
                    if let Some(headroom) = self.budget_headroom
                        && stats.turn_cost().is_some_and(|turn| turn > headroom)
                    {
                        self.budget_stop.send_replace(true);
                    }
                }
                return Ok(());
            }

            "agent_message_chunk" | "agent_thought_chunk" => {
                let kind = if kind == "agent_message_chunk" {
                    "text"
                } else {
                    "thought"
                };
                let append = field(&update["content"], "text");
                if append.is_empty() {
                    return Ok(());
                }
                let mut stats = self.stats.lock().map_err(|_| Error::internal())?;
                if stats.ttft_ms.is_none() {
                    stats.ttft_ms = stats.start.map(|start| start.elapsed().as_millis());
                }
                drop(stats);
                let new = parts.last().is_none_or(|part| part["type"] != kind);
                if new {
                    parts.push(json!({"type":kind,"text":""}));
                }
                let index = parts.len() - 1;
                let previous = field(&parts[index], "text");
                parts[index]["text"] = json!(format!("{previous}{append}"));
                let mut delta = json!({"message_id":msg["id"],"part_index":index,"append":append});
                if new {
                    delta["type"] = json!(kind);
                }
                delta
            }
            "tool_call" | "tool_call_update" => {
                let id = field(update, "toolCallId");
                if id.is_empty() {
                    return Ok(());
                }
                let index = parts
                    .iter()
                    .position(|p| p["tool_call_id"] == id)
                    .unwrap_or_else(|| {
                        parts.push(json!({"type":"tool","tool_call_id":id}));
                        parts.len() - 1
                    });
                for key in ["kind", "title", "status"] {
                    if let Some(value) = update.get(key) {
                        parts[index][key] = value.clone();
                    }
                }
                let part = parts[index].clone();
                json!({"message_id":msg["id"],"part_index":index,"part":part})
            }
            _ => return Ok(()),
        };
        let mut batch = self.batch.lock().await;
        let text = delta.get("append").is_some();
        let same = batch.pending.as_ref().is_some_and(|p| {
            text && p.get("append").is_some()
                && p["part_index"] == delta["part_index"]
                && delta.get("type").is_none()
        });
        if same {
            let pending = batch.pending.as_mut().ok_or_else(Error::internal)?;
            let joined = format!("{}{}", field(pending, "append"), field(&delta, "append"));
            pending["append"] = json!(joined);
        } else {
            self.write(&mut batch, msg).await?;
            batch.pending = Some(delta);
        }
        if !text || batch.flushed.elapsed() >= FLUSH_EVERY {
            self.write(&mut batch, msg).await?;
        }
        Ok(())
    }
}

pub(crate) async fn file_request(
    cwd: &Path,
    method: &str,
    params: &Value,
    read_only: bool,
) -> anyhow::Result<Value> {
    let root = tokio::fs::canonicalize(cwd).await?;
    let raw = Path::new(http::required(params, "path", 4096)?);
    let path = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        root.join(raw)
    };
    let writing = method == "fs/write_text_file";
    if writing && read_only {
        anyhow::bail!("write not allowed");
    }
    let path = match tokio::fs::canonicalize(&path).await {
        Ok(path) => path,
        Err(error) if writing && error.kind() == std::io::ErrorKind::NotFound => {
            if tokio::fs::symlink_metadata(&path).await.is_ok() {
                anyhow::bail!("unresolved symlink");
            }
            tokio::fs::canonicalize(
                path.parent()
                    .ok_or_else(|| anyhow::anyhow!("invalid path"))?,
            )
            .await?
            .join(
                path.file_name()
                    .ok_or_else(|| anyhow::anyhow!("invalid file name"))?,
            )
        }
        Err(error) => return Err(error.into()),
    };
    if !path.starts_with(&root)
        || path
            .strip_prefix(&root)?
            .components()
            .any(|component| component.as_os_str() == ".git")
    {
        anyhow::bail!("path outside workspace");
    }
    if writing {
        let content = params["content"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("missing content"))?;
        if content.len() > 1024 * 1024 {
            anyhow::bail!("file is too large");
        }
        if tokio::fs::metadata(&path)
            .await
            .is_ok_and(|value| !value.is_file())
        {
            anyhow::bail!("not a regular file");
        }
        tokio::fs::write(path, content).await?;
        return Ok(json!({}));
    }
    let info = tokio::fs::metadata(&path).await?;
    if !info.is_file() || info.len() > 1024 * 1024 {
        anyhow::bail!("not a supported text file");
    }
    let content = tokio::fs::read_to_string(path).await?;
    let start = params["line"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(1)
        .saturating_sub(1);
    let limit = params["limit"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(usize::MAX);
    if start == 0 && limit == usize::MAX {
        return Ok(json!({"content":content}));
    }
    Ok(json!({"content":content.split_inclusive('\n').skip(start).take(limit).collect::<String>()}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn final_text_is_what_follows_the_last_tool() {
        let text = |text: &str| json!({"type":"text","text":text});
        let (tool, thought) = (
            json!({"type":"tool"}),
            json!({"type":"thought","text":"hm"}),
        );
        let parts = json!([
            text("Looking."),
            tool,
            text("Two bugs: A"),
            thought,
            text(" and B")
        ]);
        assert_eq!(final_text(&parts), "Two bugs: A and B");
        assert_eq!(final_text(&json!([text("Fixed it."), tool])), "Fixed it.");
        assert_eq!(final_text(&json!([tool])), "");
    }

    #[test]
    fn titleless_codex_mcp_approval_takes_the_title_from_the_tool_part() {
        let msg = json!({"parts":[{"type":"text","text":"hi"},
            {"type":"tool","tool_call_id":"exec-1","title":"mcp.legos.draft_propose"}]});
        let mut params = json!({"toolCall":{"toolCallId":"exec-1","kind":"execute"},
            "_meta":{"is_mcp_tool_approval":true}});
        fill_tool_title(&mut params, &msg);
        assert_eq!(params["toolCall"]["title"], "mcp.legos.draft_propose");

        let mut titled = json!({"toolCall":{"toolCallId":"exec-1","title":"git status"}});
        fill_tool_title(&mut titled, &msg);
        assert_eq!(titled["toolCall"]["title"], "git status");

        let mut unknown = json!({"toolCall":{"toolCallId":"exec-9"}});
        fill_tool_title(&mut unknown, &msg);
        assert!(unknown["toolCall"]["title"].is_null());
    }
}
