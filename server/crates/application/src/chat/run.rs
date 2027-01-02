//! One turn from start to end, then the queue.

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use domain::Result;
use domain::chat::prompt::welcome;
use domain::chat::turn::{Ended, EngineUsage, TurnState};
use domain::chat::{ChatInfo, ChatKind, Event, Usage};
use domain::ops::{Whose, dollars};
use serde::Serialize;
use serde_json::{Value, json};

use super::Chats;
use super::branch::{self, Branch};
use super::ports::{Adapters, ChatStore, Node, Records};
use super::prompt::Composed;
use super::send::{self, Desk, Gate, Refusal};
use crate::memory;
use crate::ports::{Changes, Database, Events, Moment, Transaction};

// Not `run/tests.rs`: `server/.gitignore` ignores every folder of that name.
#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;

/// The chat of an issue. It is not stored: the goal describes it again for each turn.
#[derive(Debug, Clone, Default)]
pub struct IssueChat {
    /// Also the id of the chat.
    pub issue_id: String,
    pub space_id: String,
    pub goal_id: String,
    /// Where the goal started.
    pub session_id: Option<String>,
    pub source_id: Option<String>,
    /// Only `edit` may change files.
    pub kind: String,
    /// The repository, the goal's worktree or a scratch folder.
    pub cwd: PathBuf,
    /// Made by the goal, which stores it on the issue as the turn starts.
    pub run_id: String,
    pub wake_reason: String,
    /// Put into the run as it is and never read here.
    pub wake: Value,
}

/// A session or the chat of an agent, as it was when the message was sent.
#[derive(Debug, Clone)]
pub struct StoredChat {
    pub info: ChatInfo,
    pub lead_agent_id: String,
    pub worktree_id: Option<String>,
    pub handoff_id: Option<String>,
    /// A choice as it is stored, which names the engine and agent it is for.
    pub model: Value,
    pub effort: Value,
    /// No released code stores it on a session or agent chat.
    pub run_id: Option<String>,
}

/// What a turn needs to know of its chat.
#[derive(Debug, Clone)]
pub enum TurnChat {
    Stored(StoredChat),
    Issue(IssueChat),
}

impl TurnChat {
    pub fn info(&self) -> ChatInfo {
        match self {
            Self::Stored(chat) => chat.info.clone(),
            Self::Issue(chat) => ChatInfo {
                kind: ChatKind::Issue,
                id: chat.issue_id.clone(),
                agent_id: String::new(),
                space_id: chat.space_id.clone(),
                source_id: chat.source_id.clone(),
                goal_id: chat.goal_id.clone(),
                access: None,
                read_only: chat.kind != "edit",
            },
        }
    }
}

/// The record of one turn, stored and answered as it is.
#[derive(Debug, Clone, Serialize)]
pub struct Run {
    pub id: String,
    pub space_id: String,
    pub agent_id: String,
    pub engine: String,
    pub chat_id: String,
    pub chat_kind: &'static str,
    pub goal_id: Option<String>,
    pub issue_id: Option<String>,
    pub session_id: Option<String>,
    pub state: &'static str,
    pub wake_reason: String,
    pub wake: Value,
    pub cost: Option<f64>,
    pub usage: Option<Usage>,
    pub context_used: Option<i64>,
    pub context_size: Option<i64>,
    pub skills: Vec<Value>,
    pub stop_reason: Option<String>,
    pub ttft_ms: Option<u64>,
    pub permission_wait_ms: Option<u64>,
    pub elapsed_ms: Option<u64>,
    pub stderr_tail: Option<String>,
    pub created_at: String,
}

/// Who answers, as its files say now.
pub struct Identity {
    pub name: String,
    pub role: String,
    pub can_lead: bool,
    /// Its soul and instructions.
    pub text: String,
}

/// A running engine, as far as the rules care.
#[derive(Debug, Clone, Default)]
pub struct Opened {
    /// It remembers the chat.
    pub resumed: bool,
    pub preamble_hash: Option<String>,
    pub studio_tools: bool,
    pub delivered_skills: Vec<Value>,
}

/// What a turn measured on the way.
#[derive(Debug, Clone, Default)]
pub struct Measured {
    pub ttft_ms: Option<u64>,
    pub permission_wait_ms: u64,
    /// In millionths of a dollar.
    pub cost: Option<i64>,
    /// The engine's running total, with the key of its session.
    pub total: Option<(String, String, i64)>,
    pub context_used: Option<i64>,
    pub context_size: Option<i64>,
    pub stderr_tail: Option<String>,
    /// How long ago the engine was done, for a turn that is heard only now.
    pub done_for: Duration,
}

pub struct Reply {
    pub stop_reason: String,
    pub usage: Option<EngineUsage>,
}

/// What is sent to the engine.
pub struct Ask<'a> {
    pub text: String,
    pub preamble_hash: String,
    /// What the limits leave, in millionths of a dollar.
    pub headroom: Option<i64>,
    pub trigger: &'a str,
    /// Where the engine was opened.
    pub folder: &'a std::path::Path,
}

/// The message of a reply while it is written, and what it measured.
pub struct Writing<'a> {
    pub run_id: &'a str,
    pub message: &'a mut Value,
    pub measured: &'a mut Measured,
}

/// Summary of a completed, failed, or cancelled turn handed to `Stage::turn_over`.
pub struct TurnEnd<'a> {
    pub agent: &'a str,
    pub run: &'a str,
    pub end: &'a Ended,
    pub words: &'a str,
}

/// What a turn asks of its engine, and of the areas that have not moved.
pub trait Stage<Tx: Send>: Desk<Tx> {
    type Open: Send;
    /// An engine that an earlier server left in the middle of a turn.
    type Left: Send;

    fn turn_chat(&self, chat: &Self::Chat) -> TurnChat;
    fn engine_of(&self, slot: &Self::Slot) -> Self::Engine;

    /// Takes in the agent's files and says who answers.
    fn identity(
        &self,
        slot: &Self::Slot,
        chat: &Self::Chat,
    ) -> impl Future<Output = std::result::Result<Identity, Self::Error>> + Send;
    /// Where the engine runs.
    fn folder(
        &self,
        chat: &Self::Chat,
        agent: &str,
    ) -> impl Future<Output = std::result::Result<PathBuf, Self::Error>> + Send;
    /// `None`: stopped while the engine was starting.
    fn start(
        &self,
        chat: &Self::Chat,
        slot: &mut Self::Slot,
        folder: &std::path::Path,
        measured: &mut Measured,
    ) -> impl Future<Output = std::result::Result<Option<Self::Open>, Self::Error>> + Send;
    fn opened(&self, open: &Self::Open) -> Opened;
    /// Sends it and writes what the engine says into the message. An engine that answered is kept.
    fn speak(
        &self,
        open: Self::Open,
        chat: &Self::Chat,
        slot: &mut Self::Slot,
        ask: Ask<'_>,
        writing: Writing<'_>,
    ) -> impl Future<Output = std::result::Result<Reply, Self::Error>> + Send;

    /// Goes on with what an earlier server began.
    fn go_on(
        &self,
        left: Self::Left,
        chat: &Self::Chat,
        slot: &mut Self::Slot,
        headroom: Option<i64>,
        writing: Writing<'_>,
    ) -> impl Future<Output = std::result::Result<Reply, Self::Error>> + Send;
    /// The end of the turn is saved, so no later server has to go on with it.
    fn settled(&self, chat: &str, agent: &str);

    /// What the engine offers in this chat, after picking a model or an effort if one is named.
    fn offer(
        &self,
        chat: &Self::Chat,
        slot: &mut Self::Slot,
        model: Option<&str>,
        effort: Option<&str>,
    ) -> impl Future<Output = std::result::Result<Value, Self::Error>> + Send;
    /// Who an agent is, for a question outside every chat.
    fn identity_apart(
        &self,
        agent: &Self::Agent,
    ) -> impl Future<Output = std::result::Result<Identity, Self::Error>> + Send;
    /// Asks an engine one thing, apart from every chat.
    fn ask_apart(
        &self,
        engine: &Self::Engine,
        prompt: String,
    ) -> impl Future<Output = std::result::Result<String, Self::Error>> + Send;
    /// The chat with its space set to this one, for the turn about to start.
    fn in_space(&self, chat: &mut Self::Chat, space: &str);

    /// The memory of the running turn, which from now on is closed.
    fn close_memory(&self, chat: &str, agent: &str) -> Option<Arc<memory::Turn>>;
    fn receipt(
        &self,
        tx: &mut Tx,
        turn: Option<&memory::Turn>,
        reading: Value,
        learning: &str,
    ) -> impl Future<Output = std::result::Result<Value, Self::Error>> + Send;
    /// What goals and handoffs do when a turn is over, inside the transaction of its end.
    fn turn_over(
        &self,
        tx: &mut Tx,
        chat: &Self::Chat,
        ended: &TurnEnd<'_>,
        message: &mut Value,
    ) -> impl Future<Output = std::result::Result<(), Self::Error>> + Send;
    /// The same by itself, when the end could not be saved.
    fn broke(&self, chat: &Self::Chat, agent: &str, error: &str)
    -> impl Future<Output = ()> + Send;
    fn metrics_changed(
        &self,
        tx: &mut Tx,
    ) -> impl Future<Output = std::result::Result<(), Self::Error>> + Send;

    fn is_home(&self, tx: &mut Tx, chat: &Self::Chat) -> impl Future<Output = bool> + Send;
    fn directive(
        &self,
        tx: &mut Tx,
        chat: &Self::Chat,
    ) -> impl Future<Output = std::result::Result<Option<String>, Self::Error>> + Send;
    /// Starts the engine once, stores what it offers and says so. With an agent, its skills too.
    fn try_engine(
        &self,
        engine: &Self::Engine,
        agent: Option<&str>,
    ) -> impl Future<Output = std::result::Result<Value, Self::Error>> + Send;
    /// Of a space, archived or not.
    fn space_name(
        &self,
        tx: &mut Tx,
        space: &str,
    ) -> impl Future<Output = std::result::Result<String, Self::Error>> + Send;
    /// The names of what is attached to a space, archived or not.
    fn source_names(
        &self,
        tx: &mut Tx,
        space: &str,
    ) -> impl Future<Output = std::result::Result<Vec<String>, Self::Error>> + Send;
    fn space(
        &self,
        tx: &mut Tx,
        space: &str,
    ) -> impl Future<Output = std::result::Result<domain::chat::prompt::Space, Self::Error>> + Send;
    /// Who else can be asked, for an agent that leads.
    fn roster(
        &self,
        tx: &mut Tx,
        chat: &Self::Chat,
        agent: &str,
    ) -> impl Future<Output = std::result::Result<String, Self::Error>> + Send;
    /// Goals proposed in this chat that wait for a yes, each an id and a title.
    fn open_proposals(
        &self,
        tx: &mut Tx,
        chat: &Self::Chat,
    ) -> impl Future<Output = std::result::Result<Vec<(String, String)>, Self::Error>> + Send;
    /// How handed-off work of this chat went.
    fn outcomes(
        &self,
        tx: &mut Tx,
        chat: &str,
    ) -> impl Future<Output = std::result::Result<String, Self::Error>> + Send;
    fn memory_on(&self, tx: &mut Tx, agent: &str) -> impl Future<Output = bool> + Send;
    /// The notes that fit the task: their words, what was included and how retrieval went.
    fn recall(
        &self,
        agent: &str,
        space: &str,
        task: &str,
    ) -> impl Future<Output = (String, Value, &'static str)> + Send;
}

pub(super) type Tx<A> = <<A as Adapters>::Db as Database>::Tx;
pub(super) type Failed<A> = <<A as Adapters>::Node as send::Gate<Tx<A>>>::Error;
pub(super) type Slot<A> = <<A as Adapters>::Node as send::Gate<Tx<A>>>::Slot;
type ChatOf<A> = <<A as Adapters>::Node as send::Gate<Tx<A>>>::Chat;

/// An admitted turn: nothing runs without its place.
pub struct Turn<A: Adapters> {
    pub chat: ChatOf<A>,
    pub place: Slot<A>,
}

/// A turn that an earlier server began, as it was saved.
pub struct Begun<A: Adapters>
where
    A::Node: Stage<Tx<A>>,
{
    pub left: <A::Node as Stage<Tx<A>>>::Left,
    pub message: Value,
    pub run_id: String,
    pub created_at: String,
    /// How long it ran before.
    pub elapsed: Duration,
    pub skills: Vec<Value>,
}

enum Work<'a, A: Adapters>
where
    A::Node: Stage<Tx<A>>,
{
    New { task: &'a str, trigger: &'a str },
    Begun(Begun<A>),
}

/// How a turn went, before it is saved.
struct Outcome {
    stop_reason: String,
    usage: Option<EngineUsage>,
    skills: Vec<Value>,
}

/// What stays the same through one turn.
struct Under<'a, C> {
    origin: &'a C,
    info: ChatInfo,
    chat: TurnChat,
    agent: String,
    /// Of a new turn of a session with a folder.
    branch: Option<Branch>,
}

fn new_run(under: &TurnChat, info: &ChatInfo, agent: &str, engine: String, now: String) -> Run {
    let issue = match under {
        TurnChat::Issue(issue) => Some(issue),
        TurnChat::Stored(_) => None,
    };
    let own = |id: &str| (!id.is_empty()).then(|| id.to_owned());
    Run {
        id: String::new(),
        space_id: info.space_id.clone(),
        agent_id: agent.into(),
        engine,
        chat_id: info.id.clone(),
        chat_kind: info.kind.name(),
        goal_id: own(&info.goal_id),
        issue_id: issue.map(|_| info.id.clone()),
        session_id: match info.kind {
            ChatKind::Session => Some(info.id.clone()),
            _ => issue.and_then(|issue| issue.session_id.clone()),
        },
        state: "running",
        wake_reason: match issue {
            None => "chat".into(),
            Some(issue) if issue.wake_reason.is_empty() => "assigned".into(),
            Some(issue) => issue.wake_reason.clone(),
        },
        wake: issue.map_or(Value::Null, |issue| issue.wake.clone()),
        cost: None,
        usage: None,
        context_used: None,
        context_size: None,
        skills: vec![],
        stop_reason: None,
        ttft_ms: None,
        permission_wait_ms: None,
        elapsed_ms: None,
        stderr_tail: None,
        created_at: now,
    }
}

async fn run_changed(tx: &mut impl ChatStore, info: &ChatInfo, run: &Run) -> Result<()> {
    let mut topics = vec!["node".into()];
    if info.kind == ChatKind::Issue {
        topics.push(info.topic());
        topics.push(format!(
            "goal:{}",
            run.goal_id.as_deref().unwrap_or_default()
        ));
        topics.push(format!("space:{}", info.space_id));
    }
    for topic in topics {
        tx.publish(&Event::RunChanged {
            topic,
            issue_id: run.issue_id.clone(),
            run_id: run.id.clone(),
            to: run.state.into(),
            space_id: run.space_id.clone(),
            goal_id: run.goal_id.clone(),
        })
        .await?;
    }
    Ok(())
}

impl<A: Adapters> Chats<A>
where
    A::Node: Stage<Tx<A>>,
{
    /// Runs it and waits until the end is saved and told and the agent is free. It never fails:
    /// what went wrong is in `Ended`. `trigger` is the message it answers.
    pub async fn run(&self, turn: Turn<A>, task: &str, trigger: &str) -> Ended {
        self.work(turn, Work::New { task, trigger }).await
    }

    /// The same for a turn that an earlier server began.
    pub async fn go_on(&self, turn: Turn<A>, begun: Begun<A>) -> Ended {
        self.work(turn, Work::Begun(begun)).await
    }

    async fn work(&self, turn: Turn<A>, work: Work<'_, A>) -> Ended {
        let Turn { chat, mut place } = turn;
        let agent = self.node.slot_agent(&place);
        let outcome = self.turn(&chat, &mut place, work).await;
        let ended = match outcome {
            Ok(ended) => ended,
            Err(error) => {
                let detail = self.node.detail(&error);
                self.node.broke(&chat, &agent, &detail).await;
                Ended {
                    state: TurnState::Failed,
                    error: Some(detail),
                    usage: None,
                }
            }
        };
        drop(place);
        let _ = self.typing(&chat, &agent, false).await;
        if let Some((place, text, trigger)) = send::next(&self.db, &self.node, &chat, &agent).await
        {
            self.node.launch(&chat, place, text, trigger);
        }
        ended
    }

    /// The first hello of an agent, in its own chat. `false`: they have spoken before.
    pub async fn welcome(
        &self,
        agent: &str,
        space: Option<(&str, &str)>,
    ) -> std::result::Result<bool, Failed<A>> {
        let mut tx = self.db.begin().await?;
        let found = self.node.find_agent(&mut tx, agent).await?;
        let engine = self.node.engine(&self.node.agent(&found).engine_id)?;
        let mut chat = self.node.open(&mut tx, ChatKind::Agent, agent).await?;
        if let Some((space, _)) = space {
            self.node.in_space(&mut chat, space);
        }
        let id = self.node.turn_chat(&chat).info().id;
        if !tx.messages(&id, 0, 1, false).await?.is_empty() || self.node.turn_busy(&id) {
            return Ok(false);
        }
        let place = match send::admit(&self.node, &mut tx, &chat, &found, &engine).await {
            Ok(place) => place,
            // No money, no hello: the test of the engine still passed.
            Err(Refusal::Budget(_)) => {
                self.node.reconcile(&mut tx, &chat, agent).await?;
                tx.commit().await?;
                self.node.notify();
                return Ok(false);
            }
            Err(Refusal::Busy(error) | Refusal::Other(error)) => return Err(error),
        };
        let sources = match space {
            Some((space, _)) => self.node.source_names(&mut tx, space).await?,
            None => vec![],
        };
        let task = welcome(space.map(|(_, name)| (name, sources.as_slice())));
        tx.commit().await?;
        self.node.launch(&chat, place, task, String::new());
        Ok(true)
    }

    async fn typing(&self, chat: &ChatOf<A>, agent: &str, on: bool) -> Result<()> {
        let topic = self.node.turn_chat(chat).info().topic();
        let mut tx = self.db.begin().await?;
        tx.publish(&Event::Typing {
            topic,
            agent: agent.into(),
            on,
        })
        .await?;
        tx.publish(&Event::AgentStatus {
            agent: agent.into(),
            status: self.node.status(agent),
            on,
        })
        .await?;
        tx.commit().await?;
        self.node.notify();
        Ok(())
    }

    async fn turn(
        &self,
        origin: &ChatOf<A>,
        place: &mut Slot<A>,
        work: Work<'_, A>,
    ) -> std::result::Result<Ended, Failed<A>> {
        let agent = self.node.slot_agent(place);
        self.typing(origin, &agent, true).await?;
        let started = Instant::now();
        let before = match &work {
            Work::New { .. } => Duration::ZERO,
            Work::Begun(begun) => begun.elapsed,
        };
        let chat = self.node.turn_chat(origin);
        let worktree = match (&work, &chat) {
            (Work::New { .. }, TurnChat::Stored(stored))
                if stored.info.kind == ChatKind::Session =>
            {
                stored.worktree_id.as_deref()
            }
            _ => None,
        };
        let branch = match worktree {
            Some(worktree) => self.live_branch(worktree).await,
            None => None,
        };
        let under = Under {
            origin,
            info: chat.info(),
            chat,
            agent,
            branch,
        };
        let engine = self.node.facts(&self.node.engine_of(place));
        let (mut run, mut message) = if let Work::Begun(begun) = &work {
            let now = begun.created_at.clone();
            let mut run = new_run(
                &under.chat,
                &under.info,
                &under.agent,
                engine.id.clone(),
                now,
            );
            run.id = begun.run_id.clone();
            (run, begun.message.clone())
        } else {
            let mut tx = self.db.begin().await?;
            let mut run = new_run(
                &under.chat,
                &under.info,
                &under.agent,
                engine.id.clone(),
                tx.now(),
            );
            run.id = match &under.chat {
                TurnChat::Issue(issue) if !issue.run_id.is_empty() => issue.run_id.clone(),
                TurnChat::Issue(_) => tx.new_run_id(),
                TurnChat::Stored(chat) => chat.run_id.clone().unwrap_or_else(|| tx.new_run_id()),
            };
            // Before the answer's row, so that the chat reads in order.
            if let Some(branch) = &under.branch {
                branch::tell_chat(&mut tx, &under.info, branch).await?;
            }
            let author = json!({"kind":"agent","agent_id":under.agent});
            let message = tx.post(&under.info, author, json!([]), "streaming").await?;
            let parent = run.issue_id.as_deref().unwrap_or(&under.info.id);
            tx.add_run(parent, &run).await?;
            run_changed(&mut tx, &under.info, &run).await?;
            tx.commit().await?;
            self.node.notify();
            (run, message)
        };

        let mut measured = Measured::default();
        let writing = Writing {
            run_id: &run.id,
            message: &mut message,
            measured: &mut measured,
        };
        let result = match work {
            Work::New { task, trigger } => {
                self.exchange(&under, place, task, trigger, writing).await
            }
            Work::Begun(begun) => self.take_up(&under, place, begun, writing).await,
        };
        let memory_turn = self.node.close_memory(&under.info.id, &under.agent);
        let _ = self.cancel_pending(&under.info.id, &under.agent).await;

        let (state, outcome, failure) = match result {
            Ok(outcome) => {
                let state = TurnState::of(&outcome.stop_reason);
                let failure = (state == TurnState::Failed).then(|| outcome.stop_reason.clone());
                (state, Some(outcome), failure)
            }
            Err(error) => (TurnState::Failed, None, Some(self.node.detail(&error))),
        };

        let mut tx = self.db.begin().await?;
        message["state"] = json!(state.name());
        message["completed_at"] = json!(tx.now());
        if let Some(error) = &failure {
            message["error"] = json!(error);
        }
        let reading = message
            .get("memory")
            .cloned()
            .unwrap_or_else(|| json!({"retrieval":"unavailable","included":[]}));
        let learning = reading["learning"].as_str().unwrap_or("unavailable");
        message["memory"] = match self
            .node
            .receipt(&mut tx, memory_turn.as_deref(), reading.clone(), learning)
            .await
        {
            Ok(receipt) => receipt,
            Err(error) => {
                eprintln!("memory receipt failed: {}", self.node.detail(&error));
                json!({"retrieval":reading["retrieval"],"included":reading["included"],"learning":"failed","writes":[]})
            }
        };
        let parts: Vec<(&str, &str)> = message["parts"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|part| {
                let of = |key: &str| part[key].as_str().unwrap_or("");
                (of("type"), of("text"))
            })
            .collect();
        let words = domain::chat::turn::final_text(&parts);
        let msg_id = message["id"].as_str().unwrap_or_default().to_owned();
        let attached = tx.attached_cards(&under.info.id, &msg_id).await?;
        if !attached.is_empty() {
            let mut question_texts = std::collections::BTreeMap::new();
            for card in &attached {
                if card["card"] == "question"
                    && let Some(reference) = card["ref"].as_str()
                    && let Some(question) = tx.question_text(reference).await?
                {
                    question_texts.insert(reference.to_owned(), question);
                }
            }
            let mut merged = message["parts"].as_array().cloned().unwrap_or_default();
            finalize_attached_cards(&mut merged, attached, &question_texts);
            message["parts"] = Value::Array(merged);
        }
        let ended = Ended {
            state,
            error: failure,
            usage: outcome.as_ref().and_then(|outcome| outcome.usage),
        };
        let turn_end = TurnEnd {
            agent: &under.agent,
            run: &run.id,
            end: &ended,
            words: &words,
        };
        self.node
            .turn_over(&mut tx, under.origin, &turn_end, &mut message)
            .await?;
        tx.save_message(&message).await?;
        tx.drop_old_pieces().await?;
        tx.publish(&Event::MessageCompleted {
            topic: under.info.topic(),
            data: message.to_string(),
        })
        .await?;

        let (stop_reason, usage, skills) = match outcome {
            Some(outcome) => (Some(outcome.stop_reason), outcome.usage, outcome.skills),
            None => (None, None, vec![]),
        };
        run.state = state.run_name();
        run.stop_reason = Some(stop_reason.unwrap_or_else(|| "error".into()));
        run.usage = usage.map(|u| Usage::new(u.input, u.output, u.total, u.cached));
        run.context_used = measured.context_used;
        run.context_size = measured.context_size;
        run.skills = skills;
        run.cost = measured.cost.map(dollars);
        let ran = (before + started.elapsed()).saturating_sub(measured.done_for);
        run.elapsed_ms = Some(ran.as_millis() as u64);
        run.ttft_ms = measured.ttft_ms;
        run.permission_wait_ms = Some(measured.permission_wait_ms);
        if state == TurnState::Failed {
            run.stderr_tail = measured.stderr_tail;
        }
        tx.save_run(&run).await?;
        if let Some((engine_key, native_id, total)) = &measured.total {
            tx.keep_total(&under.info.id, &under.agent, engine_key, native_id, *total)
                .await?;
        }
        run_changed(&mut tx, &under.info, &run).await?;
        self.node
            .reconcile(&mut tx, under.origin, &under.agent)
            .await?;
        self.node.metrics_changed(&mut tx).await?;
        tx.commit().await?;
        self.node.settled(&under.info.id, &under.agent);
        self.node.notify();
        Ok(ended)
    }

    async fn headroom(&self, under: &Under<'_, ChatOf<A>>) -> Result<Option<i64>> {
        let mut tx = self.db.read().await?;
        let whose = Whose {
            space: Some(&under.info.space_id),
            agent: Some(&under.agent),
        };
        crate::ops::headroom(&mut tx, whose).await
    }

    /// The part of a turn that was left when its server stopped.
    async fn take_up(
        &self,
        under: &Under<'_, ChatOf<A>>,
        place: &mut Slot<A>,
        begun: Begun<A>,
        writing: Writing<'_>,
    ) -> std::result::Result<Outcome, Failed<A>> {
        let headroom = self.headroom(under).await?;
        let reply = self
            .node
            .go_on(begun.left, under.origin, place, headroom, writing)
            .await?;
        Ok(Outcome {
            stop_reason: reply.stop_reason,
            usage: reply.usage,
            skills: begun.skills,
        })
    }

    /// The part of a turn in which the engine is told the task and answers.
    async fn exchange(
        &self,
        under: &Under<'_, ChatOf<A>>,
        place: &mut Slot<A>,
        task: &str,
        trigger: &str,
        writing: Writing<'_>,
    ) -> std::result::Result<Outcome, Failed<A>> {
        let origin = under.origin;
        let identity = self.node.identity(place, origin).await?;
        let folder = self.node.folder(origin, &under.agent).await?;
        let Some(open) = self
            .node
            .start(origin, place, &folder, writing.measured)
            .await?
        else {
            return Ok(Outcome {
                stop_reason: "cancelled".into(),
                usage: None,
                skills: vec![],
            });
        };
        let opened = self.node.opened(&open);
        let note = match &under.branch {
            Some(branch) => {
                self.branch_note(&under.info.id, &under.agent, branch)
                    .await?
            }
            None => None,
        };
        let engine = self.node.facts(&self.node.engine_of(place));
        let Composed {
            text,
            preamble_hash,
            memory,
        } = self
            .compose(super::prompt::Wanted {
                origin,
                chat: &under.chat,
                agent: &under.agent,
                identity: &identity,
                engine_read_only: engine.read_only,
                task,
                note: note.as_deref(),
                trigger,
                opened: &opened,
            })
            .await?;
        writing.message["memory"] = memory;
        let headroom = self.headroom(under).await?;
        let ask = Ask {
            text,
            preamble_hash,
            headroom,
            trigger,
            folder: &folder,
        };
        // Kept only now: a turn whose engine never opened tells it again.
        if let (Some(branch), Some(_)) = (&under.branch, &note) {
            self.keep_told(&under.info.id, &under.agent, &branch.now)
                .await?;
        }
        let reply = self.node.speak(open, origin, place, ask, writing).await?;
        Ok(Outcome {
            stop_reason: reply.stop_reason,
            usage: reply.usage,
            skills: opened.delivered_skills,
        })
    }
}

/// Moves any mid-turn attached cards to the end of `parts` after all prose (including after
/// restart take-up where `Work::Begun` already held pre-crash cards before post-crash text),
/// appending `ask_user` fallback text once only when no `type == "text"` part already mentions it.
fn finalize_attached_cards(
    parts: &mut Vec<Value>,
    attached: Vec<Value>,
    question_texts: &std::collections::BTreeMap<String, String>,
) {
    // Strip pre-existing card parts so crash take-up never leaves cards before trailing prose.
    parts.retain(|part| part["type"] != "card");
    for card in attached {
        if card["card"] == "question"
            && let Some(reference) = card["ref"].as_str()
            && let Some(question) = question_texts.get(reference)
        {
            let trimmed = question.trim();
            let already_stated = !trimmed.is_empty()
                && parts.iter().any(|part| {
                    part["type"] == "text"
                        && part["text"]
                            .as_str()
                            .is_some_and(|text| text.contains(trimmed))
                });
            if !trimmed.is_empty() && !already_stated {
                parts.push(json!({"type":"text","text":question}));
            }
        }
        super::append_unique_parts(parts, &[card]);
    }
}

#[cfg(test)]
mod card_merge_tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn crash_take_up_moves_pre_attached_cards_after_trailing_prose_and_places_question_text_before_card()
     {
        let mut parts = vec![
            json!({"type":"text","text":"Before crash."}),
            json!({"type":"card","card":"goal_proposal","ref":"gol_1"}),
            json!({"type":"card","card":"question","ref":"qst_1"}),
            json!({"type":"text","text":"After crash."}),
        ];
        let attached = vec![
            json!({"type":"card","card":"goal_proposal","ref":"gol_1"}),
            json!({"type":"card","card":"question","ref":"qst_1"}),
        ];
        let questions = BTreeMap::from([("qst_1".into(), "Which region?".into())]);
        finalize_attached_cards(&mut parts, attached, &questions);
        assert_eq!(
            parts,
            vec![
                json!({"type":"text","text":"Before crash."}),
                json!({"type":"text","text":"After crash."}),
                json!({"type":"card","card":"goal_proposal","ref":"gol_1"}),
                json!({"type":"text","text":"Which region?"}),
                json!({"type":"card","card":"question","ref":"qst_1"}),
            ]
        );
    }

    #[test]
    fn question_dedup_checks_text_before_and_after_tool_parts() {
        let questions = BTreeMap::from([("qst_1".into(), "Which region?".into())]);
        let mut stated_before_tool = vec![
            json!({"type":"text","text":"Before we start: Which region?"}),
            json!({"type":"tool","tool_call_id":"t1","title":"ask_user"}),
            json!({"type":"text","text":"Let me know when ready."}),
        ];
        finalize_attached_cards(
            &mut stated_before_tool,
            vec![json!({"type":"card","card":"question","ref":"qst_1"})],
            &questions,
        );
        assert_eq!(
            stated_before_tool
                .iter()
                .filter(|p| p["type"] == "text"
                    && p["text"]
                        .as_str()
                        .is_some_and(|t| t.contains("Which region?")))
                .count(),
            1
        );
        assert_eq!(stated_before_tool.last().unwrap()["card"], "question");

        let mut omitted = vec![
            json!({"type":"text","text":"One quick detail."}),
            json!({"type":"tool","tool_call_id":"t1","title":"ask_user"}),
            json!({"type":"text","text":"Standing by."}),
        ];
        finalize_attached_cards(
            &mut omitted,
            vec![json!({"type":"card","card":"question","ref":"qst_1"})],
            &questions,
        );
        assert_eq!(omitted[3], json!({"type":"text","text":"Which region?"}));
        assert_eq!(
            omitted[4],
            json!({"type":"card","card":"question","ref":"qst_1"})
        );
    }
}
