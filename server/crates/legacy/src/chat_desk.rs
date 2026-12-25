//! What sending a message asks of the chats, goals and engines that have not moved.

use std::path::Path;
use std::time::Duration;

use application::chat::send::{
    About, AgentFacts, Desk, EngineFacts, Gate, GoalReply, Post, Refusal, Waiting,
};
use domain::chat::{Attachment, ChatKind};
use domain::ops::Card;
use infrastructure::db::OwnSession;
use laravel::db::sqlx::{self, SqliteConnection};
use serde_json::{Value, json};

use crate::{
    acp, attachments,
    chat::{self, Chat, Kind},
    chat_area, goal,
    http::{Error, Result},
    hub::{self, ActivityLog, Running},
    ops, permission, security,
    store::{self, field},
    turn::{self, QueuedTurn, Reservation, Turns},
};

/// The transaction of the chat use cases.
type Tx = OwnSession<ActivityLog>;

fn refused(refusal: Refusal<Error>) -> Error {
    match refusal {
        Refusal::Budget(card) => Error::budget(&card),
        Refusal::Busy(error) | Refusal::Other(error) => error,
    }
}

impl Turns {
    /// The place of a turn, if the limits, the access level and the engine allow it.
    pub async fn admit(
        &self,
        db: &mut SqliteConnection,
        chat: &Chat,
        agent: &Value,
        engine: &acp::Engine,
    ) -> Result<Reservation> {
        application::chat::send::admit(self, db, chat, agent, engine)
            .await
            .map_err(refused)
    }
}

impl Gate<SqliteConnection> for Turns {
    type Chat = Chat;
    type Agent = Value;
    type Engine = acp::Engine;
    type Slot = Reservation;
    type Error = Error;

    fn about(&self, chat: &Chat) -> About {
        About {
            id: chat.id().into(),
            kind: chat_area::info(chat).kind,
            read_only: chat.read_only(),
            unnamed: chat.kind == Kind::Session && chat.data["derived_title"] == true,
        }
    }

    fn facts(&self, engine: &acp::Engine) -> EngineFacts {
        EngineFacts {
            id: engine.id(),
            name: engine.name.clone(),
            read_only: engine.read_only(),
            startable: crate::exec::executable(Path::new(&engine.command)).is_some(),
        }
    }

    async fn budget(
        &self,
        db: &mut SqliteConnection,
        chat: &Chat,
        agent: &Value,
        engine: &acp::Engine,
    ) -> Result<Option<Card>> {
        Ok(ops::blocked(db, chat.space(), field(agent, "id"), &engine.id()).await?)
    }

    async fn plan_only(&self, db: &mut SqliteConnection, chat: &Chat) -> Result<bool> {
        Ok(crate::access::level(db, chat).await? == "plan")
    }

    fn reserve(
        &self,
        chat: &Chat,
        agent: &Value,
        engine: &acp::Engine,
    ) -> domain::Result<Reservation> {
        self.place(chat, agent, engine)
    }
}

impl Gate<Tx> for Running {
    type Chat = Chat;
    type Agent = Value;
    type Engine = acp::Engine;
    type Slot = Reservation;
    type Error = Error;

    fn about(&self, chat: &Chat) -> About {
        self.0.turns.about(chat)
    }
    fn facts(&self, engine: &acp::Engine) -> EngineFacts {
        self.0.turns.facts(engine)
    }
    async fn budget(
        &self,
        tx: &mut Tx,
        chat: &Chat,
        agent: &Value,
        engine: &acp::Engine,
    ) -> Result<Option<Card>> {
        self.0.turns.budget(tx.conn(), chat, agent, engine).await
    }
    async fn plan_only(&self, tx: &mut Tx, chat: &Chat) -> Result<bool> {
        self.0.turns.plan_only(tx.conn(), chat).await
    }
    fn reserve(
        &self,
        chat: &Chat,
        agent: &Value,
        engine: &acp::Engine,
    ) -> domain::Result<Reservation> {
        self.0.turns.place(chat, agent, engine)
    }
}

impl Desk<Tx> for Running {
    type Question = Value;
    type Item = QueuedTurn;

    fn agent(&self, agent: &Value) -> AgentFacts {
        AgentFacts {
            id: field(agent, "id").into(),
            name: field(agent, "name").into(),
            engine_id: field(agent, "engine_id").into(),
            soul: field(agent, "soul").into(),
            skills: agent["skills"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(Into::into)
                .collect(),
        }
    }

    async fn replay(
        &self,
        tx: &mut Tx,
        device: &str,
        key: &str,
    ) -> Result<Option<(String, String, String)>> {
        Ok(sqlx::query_as(
            "SELECT path,request,response FROM idempotency WHERE device_id = ? AND key = ? AND expires_at > unixepoch()",
        )
        .bind(device)
        .bind(key)
        .fetch_optional(tx.conn())
        .await?)
    }

    async fn keep(
        &self,
        tx: &mut Tx,
        device: &str,
        key: &str,
        path: &str,
        fingerprint: &str,
        answer: &str,
    ) -> Result<()> {
        sqlx::query("DELETE FROM idempotency WHERE expires_at <= unixepoch()")
            .execute(tx.conn())
            .await?;
        sqlx::query("INSERT INTO idempotency VALUES (?,?,?,?,?,unixepoch()+86400)")
            .bind(device)
            .bind(key)
            .bind(path)
            .bind(fingerprint)
            .bind(answer)
            .execute(tx.conn())
            .await?;
        Ok(())
    }

    fn fingerprint(&self, request: &str) -> String {
        security::hash(request)
    }

    async fn open(&self, tx: &mut Tx, kind: ChatKind, external: &str) -> Result<Chat> {
        chat::ensure(tx.conn(), chat_area::kind_of(kind), external).await
    }

    async fn targets(&self, tx: &mut Tx, chat: &Chat, text: &str) -> Result<Vec<Value>> {
        chat::pick_targets(tx.conn(), chat, text).await
    }

    async fn find_agent(&self, tx: &mut Tx, id: &str) -> Result<Value> {
        Ok(store::get(tx.conn(), "agent", id).await?.0)
    }

    async fn answer_permission(
        &self,
        tx: &mut Tx,
        device: &str,
        chat: &Chat,
        text: &str,
    ) -> Result<Option<String>> {
        permission::answer_text(tx.conn(), device, chat, text).await
    }

    async fn question(&self, tx: &mut Tx, chat: &Chat) -> Result<Option<(String, Value)>> {
        let question = crate::mcp::pending_question(tx.conn(), chat).await?;
        Ok(question.map(|question| (field(&question, "agent_id").into(), question)))
    }

    async fn answer_question(&self, tx: &mut Tx, question: Value, text: &str) -> Result<String> {
        crate::mcp::answer_question(tx.conn(), question, text).await
    }

    async fn goal(&self, tx: &mut Tx, chat: &Chat, text: &str) -> Result<Option<GoalReply>> {
        Ok(goal::answer_text(tx.conn(), chat, text)
            .await?
            .map(|answer| match answer {
                goal::AnswerText::Started(id) => GoalReply::Started(id),
                goal::AnswerText::Ambiguous(reply) => GoalReply::Ambiguous(reply),
            }))
    }

    async fn reconcile(&self, tx: &mut Tx, chat: &Chat, agent: &str) -> Result<()> {
        Ok(ops::reconcile(tx.conn(), Some(chat.space()), Some(agent)).await?)
    }

    async fn post(&self, tx: &mut Tx, chat: &Chat, post: Post<'_>) -> Result<(String, String)> {
        let (author, parts, state) = match post {
            Post::User {
                device,
                text,
                files,
                queued,
            } => (
                json!({"kind":"user","device_id":device}),
                attachments::parts(text, files),
                if queued { "queued" } else { "completed" },
            ),
            Post::System(text) => (
                json!({"kind":"system"}),
                json!([{"type":"text","text":text}]),
                "completed",
            ),
        };
        let message = chat::write_message(tx.conn(), chat, author, parts, state).await?;
        Ok((field(&message, "id").into(), message.to_string()))
    }

    async fn save_files(&self, tx: &mut Tx, message: &str, files: Vec<Attachment>) -> Result<()> {
        Ok(attachments::save(tx.conn(), message, files).await?)
    }

    async fn typed(&self, tx: &mut Tx, chat: &Chat) -> Result<()> {
        crate::home::typed(tx.conn(), chat).await
    }

    async fn name_session(&self, tx: &mut Tx, chat: &Chat, title: &str) -> Result<()> {
        let mut data = chat.data.clone();
        data["title"] = json!(title);
        data["derived_title"] = json!(false);
        data["updated_at"] = json!(store::now());
        store::save(tx.conn(), &data).await?;
        hub::emit(
            tx.conn(),
            &format!("space:{}", chat.space()),
            "session.updated",
            &data,
        )
        .await?;
        Ok(())
    }

    async fn change_engine(&self, tx: &mut Tx, agent: &Value, engine_id: &str) -> Result<()> {
        let mut updated = agent.clone();
        updated["engine_id"] = json!(engine_id);
        store::save(tx.conn(), &updated).await?;
        hub::emit(tx.conn(), "node", "agent.updated", &updated).await?;
        Ok(())
    }

    async fn finish(
        &self,
        tx: &mut Tx,
        chat: &Chat,
        items: &[QueuedTurn],
        state: &str,
        error: Option<&str>,
    ) {
        turn::mark_queued(tx.conn(), chat, items, state, error).await;
    }

    async fn turn_failed(&self, tx: &mut Tx, chat: &Chat, agent: &str, error: &str) {
        let _ = goal::handoff::on_turn(tx.conn(), chat, agent, "failed", Some(error), "").await;
    }

    async fn withdraw(&self, tx: &mut Tx, chat: &Chat, message: &str) -> Result<Option<String>> {
        let Some((seq, raw)): Option<(i64, String)> =
            sqlx::query_as("SELECT seq, data FROM messages WHERE id = ? AND chat_id = ?")
                .bind(message)
                .bind(chat.id())
                .fetch_optional(tx.conn())
                .await?
        else {
            return Ok(None);
        };
        let mut msg = store::parse(&raw)?;
        msg["seq"] = json!(seq);
        msg["state"] = json!("cancelled");
        msg["withdrawn"] = json!(true);
        chat::save_message(tx.conn(), &msg).await?;
        hub::emit(tx.conn(), &chat.topic(), "message.completed", &msg).await?;
        Ok(Some(msg.to_string()))
    }

    fn engine(&self, id: &str) -> Result<acp::Engine> {
        self.0.engine(id).cloned()
    }
    fn status(&self, agent: &str) -> &'static str {
        self.0.turns.status(agent)
    }
    fn slot_agent(&self, slot: &Reservation) -> String {
        slot.agent.clone()
    }
    fn busy_for(&self, chat: &Chat, agent: &str) -> bool {
        self.0.turns.is_busy_for(chat, agent)
    }
    fn take_queued(&self, chat: &str, agent: &str) -> Vec<QueuedTurn> {
        self.0.turns.take_queued(chat, agent)
    }
    fn cancel_queued(&self, chat: &str, message: &str) -> bool {
        self.0.turns.cancel_queued(chat, message)
    }
    fn item(
        &self,
        chat: &Chat,
        agent: &Value,
        engine: &acp::Engine,
        message: &str,
        text: &str,
        has_files: bool,
    ) -> QueuedTurn {
        QueuedTurn {
            chat: chat.clone(),
            agent: agent.clone(),
            engine: engine.clone(),
            message_id: message.into(),
            text: text.into(),
            has_files,
        }
    }
    fn waiting<'a>(&self, item: &'a QueuedTurn) -> Waiting<'a> {
        Waiting {
            agent_id: field(&item.agent, "id"),
            message_id: &item.message_id,
            text: &item.text,
            has_files: item.has_files,
        }
    }
    fn item_turn<'a>(&self, item: &'a QueuedTurn) -> (&'a Value, &'a acp::Engine) {
        (&item.agent, &item.engine)
    }
    fn enqueue(&self, item: QueuedTurn) -> domain::Result<()> {
        self.0.turns.enqueue(item)
    }
    fn stop(&self, chat: &str) {
        self.0.turns.stop(chat);
    }
    async fn pause(&self) {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    fn launch(&self, chat: &Chat, slot: Reservation, text: String, trigger: String) {
        turn::start(self.0.clone(), chat.clone(), slot, text, trigger);
    }
    fn drain(&self, chat: &Chat, agent: String) {
        turn::spawn_drain(self.0.clone(), chat.clone(), agent);
    }
    fn start_goal(&self, goal: &str) {
        goal::spawn(self.0.clone(), goal.into());
    }
    fn tell(&self) {
        hub::notify(&self.0);
    }
    fn budget_error(&self, card: &Card) -> Error {
        Error::budget(card)
    }
    fn budget_detail(&self, card: &Card) -> String {
        api::ops::exhausted(card).0
    }
    fn detail(&self, error: &Error) -> String {
        error.2.clone()
    }
}
