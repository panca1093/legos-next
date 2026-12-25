use std::any::Any;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::prelude::Inject;
use serde_json::{Value, json};

use domain::chat::turn::TurnState;
use infrastructure::chat::listen::{self, Listener, Reply, RunStats, Scene};
use infrastructure::chat::peers::{self, Delivery, Live, Seat, Tools};
use infrastructure::chat::turns;

#[cfg(test)]
pub(crate) use infrastructure::chat::files::file_request;

use crate::{
    Daemon, acp,
    chat::{self, Chat, Kind},
    chat_area,
    http::{Error, Result, workspace},
    hub, mcp, ops, permission, runs,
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
    stats: Option<&Mutex<RunStats>>,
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
    let mut stderr = None;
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
    let live = daemon.peers.acquire(seat, &around, &mut stderr).await;
    if stderr.is_some()
        && let Some(stats) = stats
        && let Ok(mut guard) = stats.lock()
    {
        guard.stderr_tail = stderr;
    }
    live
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
    daemon.peers.keep(reservation.slot.key(), live);
    Ok(models)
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

/// The type and the text of each part of a reply.
fn final_text(parts: &Value) -> String {
    let parts: Vec<_> = parts
        .as_array()
        .into_iter()
        .flatten()
        .map(|part| (field(part, "type"), field(part, "text")))
        .collect();
    domain::chat::turn::final_text(&parts)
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
        Ok(outcome) => (
            TurnState::of(&outcome.stop_reason),
            Some(outcome.stop_reason.clone()),
            outcome.usage.clone(),
            outcome.delivered_skills.clone(),
        ),
        Err(_) => (TurnState::Failed, None, None, vec![]),
    };
    let failed = stop == TurnState::Failed;
    let stop_name = stop.name();
    msg["state"] = json!(stop_name);
    msg["completed_at"] = json!(store::now());
    let mut outcome = json!({"state": stop_name, "usage": usage.clone().unwrap_or(Value::Null), "delivered_skills": delivered_skills});
    let failure = match &result {
        Err(error) => Some(error.to_string()),
        Ok(_) if failed => stop_reason.clone(),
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
        stop_name,
        msg["error"].as_str(),
        &answer,
    )
    .await?;
    sqlx::query("DELETE FROM events WHERE type='message.delta' AND at < unixepoch()-3600")
        .execute(&mut *tx)
        .await?;
    hub::emit(&mut tx, &chat.topic(), "message.completed", &msg).await?;
    record["state"] = json!(stop.run_name());
    record["stop_reason"] = json!(stop_reason.as_deref().unwrap_or("error"));
    record["usage"] = runs::usage(&usage.clone().unwrap_or(Value::Null));
    record["skills"] = json!(delivered_skills);
    record["cost"] = json!(stats.turn_cost().map(domain::ops::dollars));
    record["elapsed_ms"] = json!(started.elapsed().as_millis());
    record["ttft_ms"] = json!(stats.ttft_ms);
    record["permission_wait_ms"] = json!(stats.permission_wait_ms);
    if failed {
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
    let mut cancelled = reservation.slot.stop.clone();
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
    let memory_tools = live.studio_tools;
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
    let budget_headroom = {
        let mut db = store::connection().await?;
        ops::headroom(&mut db, chat.space(), &reservation.agent).await?
    };
    {
        let mut stats = stats.lock().map_err(|_| Error::internal())?;
        stats.start = Some(std::time::Instant::now());
        stats.baseline_cost = live.cumulative_cost;
        stats.native_id = Some(live.peer.native_id.clone());
    }
    daemon.turns.set_memory(
        chat.id(),
        &reservation.agent,
        Some(Arc::new(application::memory::Turn::new(
            field(msg, "id"),
            trigger,
        ))),
    );
    let listener = Telling {
        daemon,
        chat,
        agent: &reservation.profile,
        engine: &reservation.engine,
    };
    let scene = Scene {
        listener: &listener,
        cwd: &cwd,
        read_only: live.read_only || chat.read_only(),
        budget_headroom,
    };
    let reply = listen::speak(
        &mut live.peer,
        input,
        msg,
        stats,
        &mut reservation.slot.stop,
        scene,
    )
    .await?;
    let reply = match reply {
        Reply::Answered(reply) => reply,
        stopped => {
            let stop_reason = match stopped {
                Reply::OverBudget => "budget",
                _ => "cancelled",
            };
            return Ok(TurnOutcome {
                stop_reason: stop_reason.into(),
                usage: None,
                delivered_skills,
            });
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
    daemon.peers.keep(reservation.slot.key(), live);
    Ok(TurnOutcome {
        stop_reason,
        usage,
        delivered_skills,
    })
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
