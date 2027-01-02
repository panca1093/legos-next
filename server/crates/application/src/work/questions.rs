//! Questions an agent asks the user, and the list of everything that waits for an answer.

use domain::chat::ChatInfo;
use domain::{Error, Kind, Result};
use serde_json::{Value, json};

use super::goals::Read;
use super::ports::{Adapters, Event, Node, Records, Table};
use super::{Work, packets, publish, text};
use crate::chat::ports::Records as ChatRecords;
use crate::chat::{Author, Part, part_values, say};
use crate::ports::{Changes, Database, Events, Moment, Transaction};
use crate::required;

/// The question that the next message of this chat answers: the one that waits, if only one does.
pub async fn pending(tx: &mut impl Records, chat: &str) -> Result<Option<Value>> {
    let mut pending = tx
        .list(Table::Question, Some(chat))
        .await?
        .into_iter()
        .filter(|question| question["state"] == "pending");
    Ok(pending.next().filter(|_| pending.next().is_none()))
}

pub async fn answer(
    tx: &mut (impl Records + Events<Event>),
    mut question: Value,
    answer: &str,
) -> Result<String> {
    question["answer"] = json!(answer);
    question["state"] = json!("answered");
    tx.save(&question).await?;
    publish(tx, vec!["needs".into()], "question.resolved", &question).await?;
    Ok(text(&question, "id").to_owned())
}

impl<A: Adapters> Work<A> {
    pub async fn ask_user(&self, chat: &ChatInfo, agent: &str, args: &Value) -> Result<Value> {
        let question = required(args, "question", 4000)?;
        let mut tx = self.db.begin().await?;
        if Records::list(&mut tx, Table::Question, Some(&chat.id))
            .await?
            .iter()
            .any(|question| question["state"] == "pending")
        {
            return Err(Error::new(
                Kind::InvalidTransition,
                "A question already awaits an answer in this conversation",
            ));
        }
        let id = tx.new_id("qst");
        let record = json!({"id":id,"session_id":chat.id,"agent_id":agent,"question":question,
            "state":"pending","created_at":tx.now(),
            "options":args["options"].as_array().cloned().unwrap_or_default()});
        Records::add(&mut tx, Table::Question, &chat.id, &record).await?;
        publish(&mut tx, vec!["needs".into()], "question.requested", &record).await?;
        let card = Part::Card {
            card: "question",
            reference: &id,
        };
        let active = self.node.source(chat, agent).map(|s| s.turn_id);
        let attached = match active.as_deref() {
            Some(msg_id) if !msg_id.is_empty() => {
                ChatRecords::attach_parts(&mut tx, &chat.id, msg_id, &part_values(&[card])).await?
            }
            _ => false,
        };
        if !attached {
            let author = if agent.is_empty() {
                Author::System
            } else {
                Author::Agent(agent)
            };
            say(&mut tx, chat, author, &[Part::Text(question), card]).await?;
        }
        tx.commit().await?;
        self.node.notify();
        Ok(json!({"question_id":id}))
    }

    /// Waiting questions; without a session also budgets that stopped work and packets for the user.
    pub async fn questions(&self, session: Option<&str>) -> Read<Vec<Value>> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        let mut rows = Records::list(&mut tx, Table::Question, session).await?;
        rows.retain(|question| question["state"] == "pending");
        if session.is_none() {
            let now = tx.now();
            rows.extend(
                Records::list(&mut tx, Table::Budget, None)
                    .await?
                    .into_iter()
                    .filter(|card| {
                        card["state"] == "pending" && text(card, "resets_at") > now.as_str()
                    }),
            );
            rows.extend(packets::asked(&mut tx).await?);
        }
        Ok((rows, head))
    }
}
