//! What happens in chats and sessions.

use domain::chat::{
    ANSWER_SECONDS, Access, ChatInfo, ChatKind, Choice, Decision, Event, ExternalFilter,
    ExternalSession, Member, Permission, Rule, RunFilter, Search, StoredRule, Tool, addressed,
    choice, decide, typed_answer,
};
use domain::ops::Level;
use domain::{Error, Kind, Result};
use serde_json::json;

use crate::ops::default_level;
use crate::ports::{Changes, Database, Events, Moment, Transaction};

pub mod apart;
mod branch;
pub mod model;
pub mod ports;
pub mod probe;
pub mod prompt;
pub mod run;
pub mod send;
pub mod sessions;
pub mod tree;

use ports::{Adapters, ChatStore, Neighbours, Node, Records, Transcripts};
use send::AgentFacts;

pub struct Chats<A: Adapters> {
    pub db: A::Db,
    pub node: A::Node,
    pub transcripts: A::Transcripts,
    pub git: A::Git,
}

/// What an engine asks before it does something.
pub struct Question {
    pub tool: Tool,
    pub choices: Vec<Choice>,
    pub tool_call: String,
    pub options: String,
    /// What a yes for good would be stored as.
    pub rule: Option<Rule>,
}

pub enum Author<'a> {
    System,
    Agent(&'a str),
    /// Without a device: the author of a handoff whose agent is gone.
    User {
        device: Option<&'a str>,
    },
}

#[derive(Clone, Copy)]
pub enum Part<'a> {
    Text(&'a str),
    Card { card: &'a str, reference: &'a str },
}

pub fn part_values(parts: &[Part<'_>]) -> Vec<serde_json::Value> {
    parts
        .iter()
        .map(|part| match part {
            Part::Text(text) => json!({"type":"text","text":text}),
            Part::Card { card, reference } => {
                json!({"type":"card","card":card,"ref":reference})
            }
        })
        .collect()
}

/// Appends parts to `target`, skipping any card whose `(card, ref)` is already present.
pub fn append_unique_parts(target: &mut Vec<serde_json::Value>, incoming: &[serde_json::Value]) {
    for part in incoming {
        if part["type"] == "card" {
            let kind = part["card"].as_str();
            let reference = part["ref"].as_str();
            let seen = target.iter().any(|existing| {
                existing["type"] == "card"
                    && existing["card"].as_str() == kind
                    && existing["ref"].as_str() == reference
            });
            if seen {
                continue;
            }
        }
        target.push(part.clone());
    }
}

/// Writes a finished message and tells it. Returns its id.
pub async fn say(
    tx: &mut impl ChatStore,
    chat: &ChatInfo,
    from: Author<'_>,
    parts: &[Part<'_>],
) -> Result<String> {
    let author = match from {
        Author::System => json!({"kind":"system"}),
        Author::Agent(id) => json!({"kind":"agent","agent_id":id}),
        Author::User { device: None } => json!({"kind":"user"}),
        Author::User { device: Some(id) } => json!({"kind":"user","device_id":id}),
    };
    let parts = serde_json::Value::Array(part_values(parts));
    let message = tx.post(chat, author, parts, "completed").await?;
    Ok(message["id"].as_str().unwrap_or_default().into())
}

/// Attaches parts to the agent's active streaming message when one exists; otherwise posts a
/// standalone message signed by that agent (falling back to system only when no agent id exists).
pub async fn attach_or_say(
    tx: &mut impl ChatStore,
    chat: &ChatInfo,
    agent: &str,
    active_message_id: Option<&str>,
    parts: &[Part<'_>],
) -> Result<String> {
    if let Some(id) = active_message_id
        && !id.is_empty()
        && tx.attach_parts(&chat.id, id, &part_values(parts)).await?
    {
        return Ok(id.to_owned());
    }
    let author = if agent.is_empty() {
        Author::System
    } else {
        Author::Agent(agent)
    };
    say(tx, chat, author, parts).await
}

/// The agents that answer this text, the first one first. An empty text means the lead.
/// `lead`: the one the session names; a goal's chat takes the lead of its space.
pub async fn answering(
    tx: &mut (impl Neighbours + ?Sized),
    chat: &ChatInfo,
    lead: &str,
    text: &str,
) -> Result<Vec<AgentFacts>> {
    if chat.kind == ChatKind::Agent {
        return Ok(vec![tx.agent(&chat.agent_id).await?]);
    }
    let (of_space, members) = tx.space_members(&chat.space_id).await?;
    let lead = match chat.kind {
        ChatKind::Session => lead,
        _ => &of_space,
    };
    let roster = match chat.kind {
        ChatKind::Session => tx.agents().await?,
        _ => vec![],
    };
    let named: Vec<Member> = roster
        .iter()
        .map(|agent| Member {
            id: agent.id.clone(),
            name: agent.name.clone(),
        })
        .collect();
    let mut answering = vec![];
    for id in addressed(chat.kind, text, &named, &members, lead)? {
        answering.push(match roster.iter().find(|agent| agent.id == id) {
            Some(agent) => agent.clone(),
            None => tx.agent(&id).await?,
        });
    }
    Ok(answering)
}

/// What applies in this chat now.
pub async fn level(tx: &mut impl ChatStore, chat: &ChatInfo) -> Result<Level> {
    Ok(access_of(tx, chat).await?.level())
}

async fn access_of(tx: &mut impl ChatStore, chat: &ChatInfo) -> Result<Access> {
    // The job of a goal takes the level of the chat that started the goal.
    let goal = match chat.kind {
        ChatKind::Issue => tx.goal_chat(&chat.goal_id).await,
        _ => None,
    };
    let own = match goal {
        Some(target) => match target {
            Some((kind, external)) => tx
                .find(kind, &external)
                .await
                .ok()
                .flatten()
                .and_then(|chat| chat.access),
            None => None,
        },
        None => match tx.stored_access(chat.kind, &chat.id).await {
            Ok(Some(stored)) => stored,
            _ => chat.access,
        },
    };
    Ok(Access {
        own,
        default: default_level(tx).await?,
    })
}

fn settle(permission: &mut Permission, option: Option<&str>, outcome: &str, by: Option<&str>) {
    permission.pending = false;
    permission.selected_option_id = option.map(Into::into);
    permission.answered_by = by.map(Into::into);
    permission.outcome = Some(outcome.into());
}

/// Saves an answer and tells both places that showed the question.
async fn resolve(tx: &mut impl ChatStore, permission: &Permission) -> Result<()> {
    tx.save_permission(permission).await?;
    for topic in ["needs".into(), format!("session:{}", permission.session_id)] {
        tx.publish(&Event::PermissionResolved {
            topic,
            id: permission.id.clone(),
            outcome: permission.outcome.clone().unwrap_or_default(),
            option_id: permission.selected_option_id.clone(),
            by: permission.answered_by.clone(),
        })
        .await?;
    }
    Ok(())
}

/// A typed yes or no answers the only question it can answer. Returns that question.
pub async fn answer_text(
    tx: &mut impl ChatStore,
    device: &str,
    chat: &str,
    text: &str,
) -> Result<Option<String>> {
    let Some(prefix) = typed_answer(text) else {
        return Ok(None);
    };
    let mut open = tx
        .permissions(Some(chat))
        .await?
        .into_iter()
        .filter(|item| item.pending && choice(&item.choices, prefix).is_some());
    let (Some(mut permission), None) = (open.next(), open.next()) else {
        return Ok(None);
    };
    let option = choice(&permission.choices, prefix).map(str::to_owned);
    settle(&mut permission, option.as_deref(), "selected", Some(device));
    resolve(tx, &permission).await?;
    Ok(Some(permission.id))
}

pub struct Page<T> {
    pub items: Vec<T>,
    pub next: Option<usize>,
}

impl<A: Adapters> Chats<A> {
    pub async fn access(&self, kind: ChatKind, external: &str) -> Result<(Access, i64)> {
        // Not committed: reading does not make the chat of an agent.
        let mut tx = self.db.begin().await?;
        let chat = tx.ensure(kind, external).await?;
        let access = access_of(&mut tx, &chat).await?;
        Ok((access, tx.head().await?))
    }

    /// `None` puts the chat back on the default of the workspace.
    pub async fn set_access(
        &self,
        kind: ChatKind,
        external: &str,
        wanted: Option<Level>,
    ) -> Result<(Access, i64)> {
        let mut tx = self.db.begin().await?;
        let chat = tx.ensure(kind, external).await?;
        if wanted == Some(Level::Plan) {
            let engine = tx.lead_engine(&chat).await?;
            if !self.node.engine_reads_only(&engine)? {
                return Err(Error::new(
                    Kind::EngineUnsupported,
                    "The engine cannot enforce read-only mode",
                ));
            }
        }
        tx.set_access(chat.kind, &chat.id, wanted).await?;
        let access = access_of(&mut tx, &chat).await?;
        tx.publish(&Event::AccessChanged {
            topic: chat.topic(),
            access,
        })
        .await?;
        tx.commit().await?;
        self.node.notify();
        Ok((access, self.db.read().await?.head().await?))
    }

    /// The option the engine is told: by the rules, or by the user. `None` cancels.
    pub async fn ask(
        &self,
        chat: &ChatInfo,
        agent: &str,
        engine_read_only: bool,
        question: Question,
    ) -> Result<Option<String>> {
        let choices = &question.choices;
        let allow = choice(choices, "allow_once").or_else(|| choice(choices, "allow_"));
        let reject = choice(choices, "reject_");
        let level = {
            let mut tx = self.db.read().await?;
            level(&mut tx, chat).await.unwrap_or(Level::Plan)
        };
        let can_remember = match decide(
            chat,
            engine_read_only,
            &question.tool,
            level,
            allow.is_some(),
        ) {
            Decision::Allow => return Ok(allow.map(Into::into)),
            Decision::Reject => return Ok(reject.map(Into::into)),
            Decision::Ask { can_remember } => can_remember,
        };
        let rule = question.rule.filter(|_| can_remember);
        let (allow, reject) = (allow.map(str::to_owned), reject.map(str::to_owned));
        let mut tx = self.db.begin().await?;
        if let Some(rule) = &rule
            && tx.rule_exists(&rule.fingerprint).await?
        {
            return Ok(allow);
        }
        let permission = Permission {
            id: tx.new_permission_id(),
            session_id: chat.id.clone(),
            agent_id: agent.into(),
            tool_call: question.tool_call,
            options: question.options,
            choices: question.choices,
            can_remember: rule.is_some(),
            pending: true,
            outcome: None,
            answered_by: None,
            selected_option_id: None,
            requested_at: tx.now(),
            expires_at: tx.later(ANSWER_SECONDS),
            rule,
        };
        tx.save_permission(&permission).await?;
        for topic in ["needs".into(), format!("session:{}", chat.id)] {
            tx.publish(&Event::PermissionRequested {
                topic,
                permission: Box::new(permission.clone()),
            })
            .await?;
        }
        let card = Part::Card {
            card: "permission",
            reference: &permission.id,
        };
        say(&mut tx, chat, Author::System, &[card]).await?;
        tx.commit().await?;
        self.node.turn_waiting(&chat.id, agent, true);
        self.node.notify();
        let mut watch = self.node.watch(ANSWER_SECONDS);
        let selected = loop {
            let now = self.db.read().await?.permission(&permission.id).await?;
            if !now.pending {
                break now.selected_option_id;
            }
            if !self.node.changed(&mut watch).await {
                let mut tx = self.db.begin().await?;
                let mut now = tx.permission(&permission.id).await?;
                if now.pending {
                    settle(&mut now, reject.as_deref(), "timed_out", None);
                    resolve(&mut tx, &now).await?;
                }
                tx.commit().await?;
                self.node.notify();
                break now.selected_option_id;
            }
        };
        self.node.turn_waiting(&chat.id, agent, false);
        Ok(selected)
    }

    pub async fn permissions(&self, state: &str) -> Result<(Vec<Permission>, i64)> {
        if !matches!(state, "pending" | "resolved" | "all") {
            return Err(Error::new(Kind::Validation, "Unknown permission state"));
        }
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        let mut rows = tx.permissions(None).await?;
        rows.retain(|row| state == "all" || row.pending == (state == "pending"));
        Ok((rows, head))
    }

    pub async fn answer(
        &self,
        id: &str,
        device: &str,
        option: &str,
        remember: bool,
    ) -> Result<Permission> {
        let mut tx = self.db.begin().await?;
        let mut permission = tx.permission(id).await?;
        if !permission.pending {
            return Err(Error::new(
                Kind::AlreadyAnswered,
                "Permission was already answered",
            ));
        }
        let picked = permission
            .choices
            .iter()
            .find(|choice| choice.id == option)
            .ok_or_else(|| Error::new(Kind::Validation, "Unknown permission option"))?;
        if remember {
            let rule = permission
                .rule
                .as_ref()
                .filter(|_| picked.kind.starts_with("allow_"))
                .ok_or_else(|| {
                    Error::new(Kind::Validation, "This permission cannot be remembered")
                })?;
            if !tx.rule_exists(&rule.fingerprint).await? {
                tx.add_rule(rule).await?;
            }
        }
        settle(&mut permission, Some(option), "selected", Some(device));
        resolve(&mut tx, &permission).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(permission)
    }

    /// The questions of a turn that ended are nobody's to answer.
    pub async fn cancel_pending(&self, chat: &str, agent: &str) -> Result<()> {
        let mut tx = self.db.begin().await?;
        for mut permission in tx.permissions(Some(chat)).await? {
            if permission.pending && permission.agent_id == agent {
                settle(&mut permission, None, "cancelled", None);
                resolve(&mut tx, &permission).await?;
            }
        }
        tx.commit().await?;
        self.node.notify();
        Ok(())
    }

    pub async fn runs(&self, filter: &RunFilter) -> Result<(Vec<String>, i64)> {
        let mut tx = self.db.read().await?;
        let rows = tx.runs(filter).await?;
        Ok((rows, tx.head().await?))
    }

    pub async fn stored_run(&self, id: &str) -> Result<(String, i64)> {
        let mut tx = self.db.read().await?;
        let row = tx.run(id).await?;
        Ok((row, tx.head().await?))
    }

    /// The chat of an agent, made when it is missing.
    pub async fn chat(&self, kind: ChatKind, external: &str) -> Result<(String, i64)> {
        let mut tx = self.db.begin().await?;
        let head = tx.head().await?;
        tx.ensure(kind, external).await?;
        let record = tx.chat_record(kind, external).await?;
        tx.commit().await?;
        Ok((record, head))
    }

    pub async fn history(
        &self,
        kind: ChatKind,
        external: &str,
        after: i64,
        limit: i64,
        latest: bool,
    ) -> Result<(Vec<String>, i64)> {
        let mut tx = self.db.begin().await?;
        let head = tx.head().await?;
        // A chat of an agent that is there is read without the checks that making one needs.
        let found = match kind {
            ChatKind::Agent => tx.find(kind, external).await?,
            _ => None,
        };
        let chat = match found {
            Some(chat) => chat,
            None => tx.ensure(kind, external).await?,
        };
        let rows = tx.messages(&chat.id, after, limit, latest).await?;
        tx.commit().await?;
        Ok((rows, head))
    }

    pub async fn search(&self, filter: &Search) -> Result<(Vec<String>, i64)> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        Ok((tx.search(filter).await?, head))
    }

    pub async fn stop_session(&self, id: &str) -> Result<()> {
        self.db.read().await?.session(id).await?;
        self.node.stop_turns(id);
        Ok(())
    }

    pub async fn stop_agent_chat(&self, agent: &str) -> Result<()> {
        let chat = self.db.read().await?.find(ChatKind::Agent, agent).await?;
        self.node.stop_turns(&chat.ok_or_else(Error::not_found)?.id);
        Ok(())
    }

    pub async fn rules(&self) -> Result<(Vec<StoredRule>, i64)> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        Ok((tx.rules().await?, head))
    }

    pub async fn revoke_rule(&self, id: &str) -> Result<()> {
        let mut tx = self.db.begin().await?;
        if !tx.remove_rule(id).await? {
            return Err(Error::not_found());
        }
        tx.commit().await
    }

    pub async fn external_sessions(
        &self,
        filter: &ExternalFilter,
        offset: usize,
        limit: usize,
    ) -> Result<(Page<ExternalSession>, bool)> {
        let all = self.transcripts.list(filter).await?;
        let next = (offset + limit < all.len()).then(|| offset + limit);
        let items = all.into_iter().skip(offset).take(limit).collect();
        Ok((Page { items, next }, self.transcripts.indexing()))
    }
}

/// A session still under the title taken from its first words.
pub fn unnamed(kind: ChatKind, data: &serde_json::Value) -> bool {
    kind == ChatKind::Session && data["derived_title"] == true
}

/// News about an agent is written in its own chat when no chat is named.
pub const AGENT_NEWS: ChatKind = ChatKind::Agent;

/// Marks a queued message as taken back.
pub fn take_back(message: &mut serde_json::Value) {
    message["state"] = serde_json::json!("cancelled");
    message["withdrawn"] = serde_json::json!(true);
}

/// The worktree a turn of this chat runs in: only a session has one.
pub fn session_tree(kind: ChatKind, chat: &serde_json::Value) -> Option<&str> {
    chat["worktree_id"]
        .as_str()
        .filter(|_| kind == ChatKind::Session)
}

pub fn tree_unavailable() -> Error {
    Error::new(
        Kind::InvalidTransition,
        "The session worktree is unavailable",
    )
}

/// A session runs only in a worktree that is still active and on disk.
pub fn usable_tree(tree: &serde_json::Value, on_disk: bool) -> domain::Result<()> {
    if tree["state"] != "active" || !on_disk {
        return Err(tree_unavailable());
    }
    Ok(())
}

#[cfg(test)]
mod tree_tests {
    use super::*;

    #[test]
    fn a_session_runs_only_in_an_active_tree() {
        let chat = serde_json::json!({"worktree_id":"w"});
        assert_eq!(session_tree(ChatKind::Session, &chat), Some("w"));
        assert_eq!(session_tree(ChatKind::Agent, &chat), None);
        let tree = serde_json::json!({"state":"active","branch":"b"});
        assert!(usable_tree(&tree, true).is_ok() && usable_tree(&tree, false).is_err());
        assert!(usable_tree(&serde_json::json!({"state":"removed"}), true).is_err());
        let mut message = serde_json::json!({"state":"queued"});
        take_back(&mut message);
        assert_eq!(
            message,
            serde_json::json!({"state":"cancelled","withdrawn":true})
        );
    }

    #[test]
    fn append_unique_parts_deduplicates_cards_and_keeps_order() {
        let mut parts = vec![
            json!({"type":"text","text":"Intro"}),
            json!({"type":"card","card":"goal_proposal","ref":"gol_1"}),
        ];
        append_unique_parts(
            &mut parts,
            &[
                json!({"type":"card","card":"goal_proposal","ref":"gol_1"}),
                json!({"type":"card","card":"goal_proposal","ref":"gol_2"}),
                json!({"type":"card","card":"goal_result","ref":"gol_1"}),
                json!({"type":"text","text":"Intro"}),
            ],
        );
        assert_eq!(
            parts,
            vec![
                json!({"type":"text","text":"Intro"}),
                json!({"type":"card","card":"goal_proposal","ref":"gol_1"}),
                json!({"type":"card","card":"goal_proposal","ref":"gol_2"}),
                json!({"type":"card","card":"goal_result","ref":"gol_1"}),
                json!({"type":"text","text":"Intro"}),
            ]
        );
    }
}
