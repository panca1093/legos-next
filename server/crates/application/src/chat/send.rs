//! A message of the user: to a command, a question that waits, a goal or an agent. One that meets a
//! running turn can wait for it.

use std::future::Future;

use domain::chat::turn::can_start;
use domain::chat::{
    Attachment, ChatKind, Delivery, Quote, batch, quoted, strict_read_only, title_of,
};
use domain::ops::Card;
use domain::{Error, Kind, Result};

use crate::ports::{Database, Transaction};

impl Post<'_> {
    pub fn author(&self) -> serde_json::Value {
        match self {
            Self::User { device, .. } => serde_json::json!({"kind":"user","device_id":device}),
            Self::System(_) => serde_json::json!({"kind":"system"}),
        }
    }

    /// A message that waits for a running turn is queued until then.
    pub fn state(&self) -> &'static str {
        match self {
            Self::User { queued: true, .. } => "queued",
            _ => "completed",
        }
    }
}

#[cfg(test)]
mod post_tests {
    use super::*;

    #[test]
    fn only_a_message_that_waits_is_queued_and_each_says_who_wrote_it() {
        let user = |queued| Post::User {
            device: "d",
            text: "t",
            quotes: &[],
            files: &[],
            queued,
        };
        assert_eq!(
            (user(true).state(), user(false).state()),
            ("queued", "completed")
        );
        assert_eq!(Post::System("s").state(), "completed");
        assert_eq!(user(true).author()["device_id"], "d");
        assert_eq!(Post::System("s").author()["kind"], "system");
    }
}

#[cfg(test)]
mod tests;

/// What the rules need to know of a chat.
#[derive(Debug, Clone)]
pub struct About {
    pub id: String,
    pub kind: ChatKind,
    pub read_only: bool,
    /// A session that still takes its title from its first text.
    pub unnamed: bool,
}

#[derive(Debug, Clone)]
pub struct AgentFacts {
    pub id: String,
    pub name: String,
    pub engine_id: String,
    pub soul: String,
    pub skills: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct EngineFacts {
    pub id: String,
    pub name: String,
    pub read_only: bool,
    /// Its program is on this machine.
    pub startable: bool,
}

pub enum GoalReply {
    Started(String),
    /// Told in the chat, because it is not clear which goal was meant.
    Ambiguous(String),
}

/// A message that waits, as the rules see it.
pub struct Waiting<'a> {
    pub agent_id: &'a str,
    pub message_id: &'a str,
    pub text: &'a str,
    pub has_files: bool,
}

pub enum Post<'a> {
    User {
        device: &'a str,
        text: &'a str,
        quotes: &'a [Quote],
        files: &'a [Attachment],
        queued: bool,
    },
    System(&'a str),
}

/// What a turn needs before it may start.
pub trait Gate<Tx: Send>: Send + Sync {
    type Chat: Clone + Send + Sync;
    type Agent: Clone + Send + Sync;
    type Engine: Clone + Send + Sync;
    /// The place of a running turn, free again when dropped.
    type Slot: Send;
    /// What old code answers with, kept as it is for the client.
    type Error: From<Error> + Send;

    fn about(&self, chat: &Self::Chat) -> About;
    fn facts(&self, engine: &Self::Engine) -> EngineFacts;
    fn budget(
        &self,
        tx: &mut Tx,
        chat: &Self::Chat,
        agent: &Self::Agent,
        engine: &Self::Engine,
    ) -> impl Future<Output = std::result::Result<Option<Card>, Self::Error>> + Send;
    /// Whether the access level of the chat only lets agents read.
    fn plan_only(
        &self,
        tx: &mut Tx,
        chat: &Self::Chat,
    ) -> impl Future<Output = std::result::Result<bool, Self::Error>> + Send;
    fn reserve(
        &self,
        chat: &Self::Chat,
        agent: &Self::Agent,
        engine: &Self::Engine,
    ) -> Result<Self::Slot>;
}

/// Everything else that sending a message asks of the chats, goals and engines around it.
pub trait Desk<Tx: Send>: Gate<Tx> {
    type Question: Send;
    type Item: Send + Sync;

    fn agent(&self, agent: &Self::Agent) -> AgentFacts;

    /// The request and its answer that this key was used for, if it still counts.
    fn replay(
        &self,
        tx: &mut Tx,
        device: &str,
        key: &str,
    ) -> impl Future<Output = std::result::Result<Option<(String, String, String)>, Self::Error>> + Send;
    fn keep(
        &self,
        tx: &mut Tx,
        device: &str,
        key: &str,
        path: &str,
        fingerprint: &str,
        answer: &str,
    ) -> impl Future<Output = std::result::Result<(), Self::Error>> + Send;
    fn fingerprint(&self, request: &str) -> String;
    fn open(
        &self,
        tx: &mut Tx,
        kind: ChatKind,
        external: &str,
    ) -> impl Future<Output = std::result::Result<Self::Chat, Self::Error>> + Send;
    fn targets(
        &self,
        tx: &mut Tx,
        chat: &Self::Chat,
        text: &str,
    ) -> impl Future<Output = std::result::Result<Vec<Self::Agent>, Self::Error>> + Send;
    fn find_agent(
        &self,
        tx: &mut Tx,
        id: &str,
    ) -> impl Future<Output = std::result::Result<Self::Agent, Self::Error>> + Send;
    /// A typed yes or no. Returns the question it answered.
    fn answer_permission(
        &self,
        tx: &mut Tx,
        device: &str,
        chat: &Self::Chat,
        text: &str,
    ) -> impl Future<Output = std::result::Result<Option<String>, Self::Error>> + Send;
    /// The only question an agent asked here, with that agent.
    fn question(
        &self,
        tx: &mut Tx,
        chat: &Self::Chat,
    ) -> impl Future<Output = std::result::Result<Option<(String, Self::Question)>, Self::Error>> + Send;
    fn answer_question(
        &self,
        tx: &mut Tx,
        question: Self::Question,
        text: &str,
    ) -> impl Future<Output = std::result::Result<String, Self::Error>> + Send;
    fn goal(
        &self,
        tx: &mut Tx,
        chat: &Self::Chat,
        text: &str,
    ) -> impl Future<Output = std::result::Result<Option<GoalReply>, Self::Error>> + Send;
    fn reconcile(
        &self,
        tx: &mut Tx,
        chat: &Self::Chat,
        agent: &str,
    ) -> impl Future<Output = std::result::Result<(), Self::Error>> + Send;
    /// Returns the id of the message and the message.
    fn post(
        &self,
        tx: &mut Tx,
        chat: &Self::Chat,
        post: Post<'_>,
    ) -> impl Future<Output = std::result::Result<(String, String), Self::Error>> + Send;
    fn save_files(
        &self,
        tx: &mut Tx,
        message: &str,
        files: Vec<Attachment>,
    ) -> impl Future<Output = std::result::Result<(), Self::Error>> + Send;
    /// The user typed instead of picking an entry of the home chat.
    fn typed(
        &self,
        tx: &mut Tx,
        chat: &Self::Chat,
    ) -> impl Future<Output = std::result::Result<(), Self::Error>> + Send;
    fn name_session(
        &self,
        tx: &mut Tx,
        chat: &Self::Chat,
        title: &str,
    ) -> impl Future<Output = std::result::Result<(), Self::Error>> + Send;
    fn change_engine(
        &self,
        tx: &mut Tx,
        agent: &Self::Agent,
        engine_id: &str,
    ) -> impl Future<Output = std::result::Result<(), Self::Error>> + Send;
    /// Marks messages that waited, as sent or failed.
    fn finish(
        &self,
        tx: &mut Tx,
        chat: &Self::Chat,
        items: &[Self::Item],
        state: &str,
        error: Option<&str>,
    ) -> impl Future<Output = ()> + Send;
    fn turn_failed(
        &self,
        tx: &mut Tx,
        chat: &Self::Chat,
        agent: &str,
        error: &str,
    ) -> impl Future<Output = ()> + Send;
    /// Takes a message that waited out of the chat.
    fn withdraw(
        &self,
        tx: &mut Tx,
        chat: &Self::Chat,
        message: &str,
    ) -> impl Future<Output = std::result::Result<Option<String>, Self::Error>> + Send;

    fn engine(&self, id: &str) -> std::result::Result<Self::Engine, Self::Error>;
    fn status(&self, agent: &str) -> &'static str;
    fn slot_agent(&self, slot: &Self::Slot) -> String;
    fn busy_for(&self, chat: &Self::Chat, agent: &str) -> bool;
    fn take_queued(&self, chat: &str, agent: &str) -> Vec<Self::Item>;
    fn cancel_queued(&self, chat: &str, message: &str) -> bool;
    fn item(
        &self,
        chat: &Self::Chat,
        agent: &Self::Agent,
        engine: &Self::Engine,
        message: &str,
        text: &str,
        has_files: bool,
    ) -> Self::Item;
    fn waiting<'a>(&self, item: &'a Self::Item) -> Waiting<'a>;
    fn item_turn<'a>(&self, item: &'a Self::Item) -> (&'a Self::Agent, &'a Self::Engine);
    fn enqueue(&self, item: Self::Item) -> Result<()>;
    fn stop(&self, chat: &str);
    /// A short wait for a stopped turn to let go.
    fn pause(&self) -> impl Future<Output = ()> + Send;
    fn launch(&self, chat: &Self::Chat, slot: Self::Slot, text: String, trigger: String);
    fn drain(&self, chat: &Self::Chat, agent: String);
    fn start_goal(&self, goal: &str);
    fn tell(&self);
    fn budget_error(&self, card: &Card) -> Self::Error;
    fn budget_detail(&self, card: &Card) -> String;
    /// The words of an error, for a message that could not be sent.
    fn detail(&self, error: &Self::Error) -> String;
}

/// Why a turn may not start.
pub enum Refusal<E> {
    Budget(Box<Card>),
    /// A turn runs in this chat already: the message can wait.
    Busy(E),
    Other(E),
}

impl From<Error> for Refusal<Error> {
    fn from(error: Error) -> Self {
        Self::Other(error)
    }
}

/// Takes the place of a turn, if the limits, the access level and the engine allow it.
pub async fn admit<Tx: Send, G: Gate<Tx>>(
    gate: &G,
    tx: &mut Tx,
    chat: &G::Chat,
    agent: &G::Agent,
    engine: &G::Engine,
) -> std::result::Result<G::Slot, Refusal<G::Error>> {
    let refused = |error: Error| Refusal::Other(error.into());
    if let Some(card) = gate
        .budget(tx, chat, agent, engine)
        .await
        .map_err(Refusal::Other)?
    {
        return Err(Refusal::Budget(Box::new(card)));
    }
    let (about, engine_facts) = (gate.about(chat), gate.facts(engine));
    let plan = gate.plan_only(tx, chat).await.map_err(Refusal::Other)?;
    let read_only = strict_read_only(about.kind, about.read_only, engine_facts.read_only, plan);
    can_start(read_only, engine_facts.read_only, engine_facts.startable).map_err(refused)?;
    gate.reserve(chat, agent, engine)
        .map_err(|error| match error.kind {
            Kind::InvalidTransition => Refusal::Busy(error.into()),
            _ => refused(error),
        })
}

/// A message as the client sent it, already checked.
pub struct Incoming {
    pub kind: ChatKind,
    pub external: String,
    pub device: String,
    pub key: String,
    /// The fields that make two requests the same one, as JSON.
    pub request: String,
    pub text: String,
    pub delivery: Delivery,
    pub quotes: Vec<Quote>,
    pub files: Vec<Attachment>,
}

/// What became of a message.
pub struct Sent {
    pub message: String,
    pub routed_to: Vec<String>,
    pub answered_card: Option<String>,
    pub queued: bool,
}

const STOP_TRIES: u32 = 80;

fn replayed(
    stored: Option<(String, String, String)>,
    path: &str,
    fingerprint: &str,
) -> Result<Option<String>> {
    let Some((target, original, answer)) = stored else {
        return Ok(None);
    };
    if path != target || fingerprint != original {
        return Err(Error::new(
            Kind::IdempotencyConflict,
            "This key was used for a different message",
        ));
    }
    Ok(Some(answer))
}

/// What a `/` command says. `/engine <id>` also changes the engine of the agent.
async fn command<Tx: Send, D: Desk<Tx>>(
    desk: &D,
    tx: &mut Tx,
    kind: ChatKind,
    agent: Option<&D::Agent>,
    text: &str,
) -> std::result::Result<String, D::Error> {
    let (verb, args) = text.split_once(' ').unwrap_or((text, ""));
    let agent = agent.ok_or_else(|| D::Error::from(Error::not_found()))?;
    let facts = desk.agent(agent);
    let direct = kind == ChatKind::Agent;
    let reply = match (direct, verb) {
        (true, "/soul") => facts.soul,
        (true, "/skills") if facts.skills.is_empty() => "No skills assigned".into(),
        (true, "/skills") => facts.skills.join(", "),
        (_, "/memory") => "No saved notes".into(),
        (true, "/engine") if args.trim().is_empty() => {
            desk.facts(&desk.engine(&facts.engine_id)?).name
        }
        (true, "/engine") => {
            if desk.status(&facts.id) != "idle" {
                return Err(Error::new(Kind::InvalidTransition, "Agent is busy").into());
            }
            let engine = desk.facts(&desk.engine(args.trim())?);
            desk.change_engine(tx, agent, &engine.id).await?;
            format!("Engine set to {}", engine.name)
        }
        (false, "/agent") => facts.name,
        (false, "/goal") => "No active goal".into(),
        (false, "/cost") => "No cost reported".into(),
        (true, _) => "Available commands: /soul, /skills, /memory, /engine [engine_id]".into(),
        (false, _) => "Available commands: /agent, /goal, /memory, /cost".into(),
    };
    Ok(reply)
}

/// Returns the answer as it is stored for the key, which `render` writes.
pub async fn send<D, B>(
    db: &B,
    desk: &D,
    incoming: Incoming,
    render: fn(&Sent) -> String,
) -> std::result::Result<String, D::Error>
where
    B: Database,
    D: Desk<B::Tx>,
{
    let Incoming {
        kind,
        external,
        device,
        key,
        request,
        text,
        delivery,
        quotes,
        files,
    } = incoming;
    let text = text.as_str();
    let words: Vec<String> = quotes.iter().map(|quote| quote.text.clone()).collect();
    let prompt_text = quoted(text, &words);
    let fingerprint = desk.fingerprint(&request);
    let path = format!("{}:{external}", kind.name());
    let mut tx = db.begin().await?;
    let stored = desk.replay(&mut tx, &device, &key).await?;
    if let Some(answer) = replayed(stored, &path, &fingerprint)? {
        return Ok(answer);
    }
    let chat = desk.open(&mut tx, kind, &external).await?;
    let about = desk.about(&chat);
    let mut targets = desk.targets(&mut tx, &chat, text).await?;
    let ids: Vec<String> = targets.iter().map(|agent| desk.agent(agent).id).collect();
    let busy = || ids.iter().any(|agent| desk.busy_for(&chat, agent));
    let mut carried = vec![];
    let mut held = vec![];
    if delivery == Delivery::Interrupt && busy() {
        drop(tx);
        // Taken before the stop, or the queue that the stop wakes would take the place.
        carried = ids
            .iter()
            .flat_map(|agent| desk.take_queued(&about.id, agent))
            .collect();
        if let Some(first) = carried.iter().position(|item| desk.waiting(item).has_files) {
            held = carried.split_off(first);
        }
        desk.stop(&about.id);
        for _ in 0..STOP_TRIES {
            if !busy() {
                break;
            }
            desk.pause().await;
        }
        tx = db.begin().await?;
        let stored = desk.replay(&mut tx, &device, &key).await?;
        if let Some(answer) = replayed(stored, &path, &fingerprint)? {
            return Ok(answer);
        }
        desk.finish(&mut tx, &chat, &carried, "completed", None)
            .await;
    }
    // A command, then a permission, a question and a goal: the first one that takes the text.
    let free = files.is_empty();
    let reply = if free && text.starts_with('/') {
        Some(command(desk, &mut tx, about.kind, targets.first(), text).await?)
    } else {
        None
    };
    let permission = if free && reply.is_none() {
        desk.answer_permission(&mut tx, &device, &chat, text)
            .await?
    } else {
        None
    };
    let question = if free && permission.is_none() && reply.is_none() {
        desk.question(&mut tx, &chat).await?
    } else {
        None
    };
    let goal = if free && permission.is_none() && reply.is_none() && question.is_none() {
        desk.goal(&mut tx, &chat, text).await?
    } else {
        None
    };
    let (started, unclear) = match goal {
        Some(GoalReply::Started(id)) => (Some(id), None),
        Some(GoalReply::Ambiguous(reply)) => (None, Some(reply)),
        None => (None, None),
    };
    let answered = permission.or_else(|| started.clone());
    let handled = answered.is_some() || reply.is_some() || unclear.is_some();
    if let Some((asker, _)) = &question {
        targets = vec![desk.find_agent(&mut tx, asker).await?];
    }
    let mut slots = vec![];
    let mut waiting = vec![];
    if !handled {
        for agent in &targets {
            let facts = desk.agent(agent);
            let engine = desk.engine(&facts.engine_id)?;
            match admit(desk, &mut tx, &chat, agent, &engine).await {
                Ok(slot) => slots.push(slot),
                Err(Refusal::Budget(card)) => {
                    desk.reconcile(&mut tx, &chat, &facts.id).await?;
                    tx.commit().await?;
                    desk.tell();
                    return Err(desk.budget_error(&card));
                }
                Err(Refusal::Busy(_)) if delivery == Delivery::Queue => {
                    waiting.push((agent.clone(), engine));
                }
                Err(Refusal::Busy(error) | Refusal::Other(error)) => return Err(error),
            }
        }
    }
    let resumed = match question {
        Some((_, question)) => Some(desk.answer_question(&mut tx, question, text).await?),
        None => None,
    };
    let queued = !waiting.is_empty();
    let post = Post::User {
        device: &device,
        text,
        quotes: &quotes,
        files: &files,
        queued,
    };
    let (trigger, message) = desk.post(&mut tx, &chat, post).await?;
    desk.typed(&mut tx, &chat).await?;
    let has_files = !files.is_empty();
    desk.save_files(&mut tx, &trigger, files).await?;
    if let Some(reply) = reply.or(unclear) {
        desk.post(&mut tx, &chat, Post::System(&reply)).await?;
    }
    if about.kind == ChatKind::Session && about.unnamed && !text.is_empty() {
        desk.name_session(&mut tx, &chat, &title_of(text)).await?;
    }
    let mut routed_to: Vec<String> = slots.iter().map(|slot| desk.slot_agent(slot)).collect();
    routed_to.extend(waiting.iter().map(|(agent, _)| desk.agent(agent).id));
    let answer = render(&Sent {
        message,
        routed_to,
        answered_card: answered.or(resumed),
        queued,
    });
    desk.keep(&mut tx, &device, &key, &path, &fingerprint, &answer)
        .await?;
    tx.commit().await?;
    desk.tell();
    if let Some(goal) = started {
        desk.start_goal(&goal);
    }
    for item in held {
        desk.enqueue(item)?;
    }
    for slot in slots {
        let agent = desk.slot_agent(&slot);
        let earlier: String = carried
            .iter()
            .map(|item| desk.waiting(item))
            .filter(|item| item.agent_id == agent)
            .map(|item| format!("{}\n\n", item.text))
            .collect();
        desk.launch(
            &chat,
            slot,
            format!("{earlier}{prompt_text}"),
            trigger.clone(),
        );
    }
    for (agent, engine) in waiting {
        let id = desk.agent(&agent).id;
        desk.enqueue(desk.item(&chat, &agent, &engine, &trigger, &prompt_text, has_files))?;
        if !desk.busy_for(&chat, &id) {
            desk.drain(&chat, id);
        }
    }
    Ok(answer)
}

/// The next turn from the messages that wait: its place, its text and the message it answers.
pub async fn next<D, B>(
    db: &B,
    desk: &D,
    chat: &D::Chat,
    agent_id: &str,
) -> Option<(D::Slot, String, String)>
where
    B: Database,
    D: Desk<B::Tx>,
{
    let mut items = desk.take_queued(&desk.about(chat).id, agent_id);
    let first = items.first()?;
    let (agent, engine) = desk.item_turn(first);
    let (agent, engine) = (agent.clone(), engine.clone());
    let mut tx = db.begin().await.ok()?;
    let refusal = match admit(desk, &mut tx, chat, &agent, &engine).await {
        Ok(slot) => {
            let taken = batch(items.iter().map(|item| desk.waiting(item).has_files));
            let rest = items.split_off(taken);
            desk.finish(&mut tx, chat, &items, "completed", None).await;
            tx.commit().await.ok()?;
            for item in rest {
                let _ = desk.enqueue(item);
            }
            desk.tell();
            let texts: Vec<&str> = items.iter().map(|item| desk.waiting(item).text).collect();
            let trigger = items
                .last()
                .map(|item| desk.waiting(item).message_id.to_owned())
                .unwrap_or_default();
            return Some((slot, texts.join("\n\n"), trigger));
        }
        Err(refusal) => refusal,
    };
    let detail = match refusal {
        Refusal::Busy(_) => {
            for item in items {
                let _ = desk.enqueue(item);
            }
            return None;
        }
        Refusal::Budget(card) => {
            let _ = desk.reconcile(&mut tx, chat, agent_id).await;
            desk.budget_detail(&card)
        }
        Refusal::Other(error) => desk.detail(&error),
    };
    desk.finish(&mut tx, chat, &items, "failed", Some(&detail))
        .await;
    desk.turn_failed(&mut tx, chat, agent_id, &detail).await;
    let _ = tx.commit().await;
    desk.tell();
    None
}

/// Takes back a message that still waits.
pub async fn cancel<D, B>(
    db: &B,
    desk: &D,
    kind: ChatKind,
    external: &str,
    message: &str,
) -> std::result::Result<String, D::Error>
where
    B: Database,
    D: Desk<B::Tx>,
{
    let mut tx = db.begin().await?;
    let chat = desk.open(&mut tx, kind, external).await?;
    if !desk.cancel_queued(&desk.about(&chat).id, message) {
        return Err(Error::not_found().into());
    }
    let withdrawn = desk
        .withdraw(&mut tx, &chat, message)
        .await?
        .ok_or_else(|| D::Error::from(Error::not_found()))?;
    tx.commit().await?;
    desk.tell();
    Ok(withdrawn)
}
