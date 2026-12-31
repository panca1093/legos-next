//! What an engine is told for a turn: reading what goes into the words of `domain`.

use domain::chat::prompt::{Standing, earlier, open_proposals, preamble, task};
use domain::chat::{ChatKind, ask_mode, quote_block, quoted};
use domain::memory::REFLECTION;
use serde_json::{Value, json};

use super::Chats;
use super::ports::{Adapters, Records};
use super::run::{Failed, Identity, Opened, Stage, TurnChat, Tx};
use super::send::{Desk, Gate};
use crate::ports::Database;

/// Whom the words are for.
pub struct Wanted<'a, C> {
    pub origin: &'a C,
    pub chat: &'a TurnChat,
    pub agent: &'a str,
    pub identity: &'a Identity,
    pub engine_read_only: bool,
    pub task: &'a str,
    /// News that goes with the task, not with the standing words.
    pub note: Option<&'a str>,
    /// The message the turn answers, which is not told again as history.
    pub trigger: &'a str,
    pub opened: &'a Opened,
}

pub struct Composed {
    pub text: String,
    /// Of the part that an engine that still has it is not told again.
    pub preamble_hash: String,
    /// What of memory went into it, for the message.
    pub memory: Value,
}

/// How many messages are told again to an engine that does not remember the chat.
const HISTORY: i64 = 13;

impl<A: Adapters> Chats<A>
where
    A::Node: Stage<Tx<A>>,
{
    pub async fn compose(
        &self,
        wanted: Wanted<'_, <A::Node as Gate<Tx<A>>>::Chat>,
    ) -> std::result::Result<Composed, Failed<A>> {
        let Wanted {
            origin,
            chat,
            agent,
            identity,
            engine_read_only,
            task: asked,
            note,
            trigger,
            opened,
        } = wanted;
        let info = chat.info();
        let stored = match chat {
            TurnChat::Stored(stored) => Some(stored),
            TurnChat::Issue(_) => None,
        };
        let session = info.kind == ChatKind::Session;
        let in_space = !info.space_id.is_empty();
        let mut tx = self.db.read().await?;
        let leads = match info.kind {
            ChatKind::Session => identity.can_lead,
            ChatKind::Agent => !self.node.is_home(&mut tx, origin).await,
            ChatKind::Issue => false,
        };
        let directive = self.node.directive(&mut tx, origin).await?;
        let space = match in_space {
            true => Some(self.node.space(&mut tx, &info.space_id).await?),
            false => None,
        };
        let cwd = match in_space && session {
            true => Some(self.node.folder(origin, agent).await?),
            false => None,
        };
        let cwd = cwd.map(|dir| dir.display().to_string());
        let roster = match leads {
            true => self.node.roster(&mut tx, origin, agent).await?,
            false => String::new(),
        };
        let learning = if !self.node.memory_on(&mut tx, agent).await {
            "disabled"
        } else if !opened.studio_tools {
            "unavailable"
        } else {
            "none"
        };
        let standing = preamble(&Standing {
            name: &identity.name,
            role: &identity.role,
            identity: &identity.text,
            ask_mode: ask_mode(info.kind, info.read_only, engine_read_only),
            read_only: info.read_only,
            directive: directive.as_deref(),
            // The user already approved a handed-off brief, so its session does the work itself.
            proposes: session
                && identity.can_lead
                && stored.is_some_and(|chat| chat.handoff_id.is_none()),
            space: space.as_ref(),
            cwd: cwd.as_deref(),
            own_source: info.source_id.as_deref(),
            roster: &roster,
            reflection: if learning == "none" { REFLECTION } else { "" },
        });
        let preamble_hash = self.node.fingerprint(&standing);

        let mut text = String::new();
        if opened.preamble_hash.as_deref() != Some(preamble_hash.as_str()) {
            text.push_str(&standing);
        }
        if session && identity.can_lead && in_space {
            text.push_str(&open_proposals(
                &self.node.open_proposals(&mut tx, origin).await?,
            ));
        }
        if leads {
            text.push_str(&self.node.outcomes(&mut tx, &info.id).await?);
        }
        let (notes, included, retrieval) = self.node.recall(agent, &info.space_id, asked).await;
        text.push_str(&notes);
        if !opened.resumed {
            // Read afresh: a message sent while memory was searched belongs to the history.
            drop(tx);
            let mut tx = self.db.read().await?;
            for row in tx.messages(&info.id, 0, HISTORY, true).await? {
                let message: Value = serde_json::from_str(&row).unwrap_or(Value::Null);
                if message["id"] == trigger || message["withdrawn"] == true {
                    continue;
                }
                let author = message["author"]["kind"].as_str().unwrap_or("");
                // Quotes stand before the words. One that the task says again is not told twice.
                let mut quotes = vec![];
                for part in message["parts"].as_array().into_iter().flatten() {
                    let said = part["text"].as_str().unwrap_or("");
                    if part["type"] == "text" {
                        text.push_str(&earlier(author, &quoted(said, &quotes)));
                        quotes.clear();
                    } else if part["type"] == "quote" && !asked.contains(&quote_block(said)) {
                        quotes.push(said.to_owned());
                    }
                }
                if !quotes.is_empty() {
                    text.push_str(&earlier(author, &quoted("", &quotes)));
                }
            }
        }
        if let Some(note) = note {
            text.push_str(note);
            text.push_str("\n\n");
        }
        text.push_str(&task(asked));
        Ok(Composed {
            text,
            preamble_hash,
            memory: json!({"retrieval":retrieval,"included":included,"learning":learning}),
        })
    }
}
