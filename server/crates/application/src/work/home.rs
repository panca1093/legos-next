//! The home chat: the first teammate greets, learns the user's name and how they want to start.

use domain::chat::{ChatInfo, ChatKind};
use domain::{Error, Kind, Result};
use serde_json::{Value, json};

use super::ports::{Adapters, Records, Table};
use super::{Work, text};
use crate::chat::ports::ChatStore;
use crate::chat::{Author, Part, say};
use crate::ports::{Changes, Database, Transaction};

const HOME_ID: &str = "home_node";

const INTRO: &str = "I'm your first teammate. I turn what you want into goals, run them myself and stop when I need you. Nothing starts until you accept a proposal.";
const NAME_QUESTION: &str = "What should I call you?";
const PLAN_REPLY: &str = "What do you want to orchestrate? I'll break it into goals.";
const TASK_REPLY: &str = "Tell me, or just brainstorm with me first.";
const BRAINSTORM_REPLY: &str =
    "Let's think it through. I won't propose anything until you ask me to.";

const COLLABORATOR: &str = "This is the user's home chat. Be an experienced collaborator: ask focused questions and challenge risky assumptions. You cannot start work, delegate or hand off; your only action tool is draft_propose, and nothing runs until the user accepts the card. Suggest a specialist agent (draft_propose kind=agent with why, purpose, engine and model) only for a distinct capability or an independent review.\n";

/// The record of the home chat, once it was opened.
pub async fn load(tx: &mut impl Records) -> Result<Option<Value>> {
    match tx.get(Table::Home, HOME_ID).await {
        Ok((home, _)) => Ok(Some(home)),
        Err(error) if error.kind == Kind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// The agent with a character, then one the user did not make for an engine, then the oldest.
async fn first_agent(tx: &mut impl Records) -> Result<String> {
    let mut agents = tx.list(Table::Agent, None).await?;
    agents.sort_by_key(|agent| {
        (
            agent["character"].is_null(),
            agent["implicit_engine"].is_null(),
            text(agent, "created_at").to_owned(),
            text(agent, "id").to_owned(),
        )
    });
    agents
        .first()
        .map(|agent| text(agent, "id").to_owned())
        .ok_or_else(|| {
            Error::new(
                Kind::NoAgent,
                "Set up your first teammate before opening home",
            )
        })
}

async fn greet(
    tx: &mut impl ChatStore,
    chat: &ChatInfo,
    agent: &str,
    words: &str,
    card: &str,
) -> Result<()> {
    let card = Part::Card {
        card,
        reference: HOME_ID,
    };
    say(tx, chat, Author::Agent(agent), &[Part::Text(words), card]).await?;
    Ok(())
}

async fn has_goals(tx: &mut impl Records) -> Result<bool> {
    let goals = tx.list(Table::Goal, None).await?;
    Ok(goals.iter().any(|goal| goal["status"] != "discarded"))
}

/// The home record and its chat, made and greeted when they are missing.
async fn open(tx: &mut (impl Records + ChatStore)) -> Result<(Value, ChatInfo)> {
    let mut home = match load(tx).await? {
        Some(home) => home,
        None => {
            let home = json!({"id":HOME_ID,"agent_id":"","preferred_name":null,"mode":"none",
                "intro_seeded":false,"welcomed":false});
            Records::add(tx, Table::Home, "node", &home).await?;
            home
        }
    };
    if tx.get(Table::Agent, text(&home, "agent_id")).await.is_err() {
        home["agent_id"] = json!(first_agent(tx).await?);
        tx.save(&home).await?;
    }
    let agent = text(&home, "agent_id").to_owned();
    let chat = tx.ensure(ChatKind::Agent, &agent).await?;
    if home["intro_seeded"] != true {
        let started = tx.has_messages(&chat.id).await?;
        if !started {
            greet(tx, &chat, &agent, INTRO, "home_intro").await?;
        }
        if !started || home["preferred_name"].is_null() {
            greet(tx, &chat, &agent, NAME_QUESTION, "home_name").await?;
        }
        home["intro_seeded"] = json!(true);
        tx.save(&home).await?;
    }
    Ok((home, chat))
}

async fn shown(tx: &mut impl Records, home: &Value, chat: &ChatInfo) -> Result<Value> {
    let state = if home["preferred_name"].is_null() {
        "intro"
    } else if has_goals(tx).await? {
        "work"
    } else {
        "entries"
    };
    // shortcut: no sign-in display name is stored on the node, so there is nothing to prefill from.
    Ok(json!({"agent_id":home["agent_id"],"chat_id":chat.id,
        "preferred_name":home["preferred_name"],"suggested_name":null,"state":state,
        "mode":home["mode"]}))
}

fn is_of(home: &Value, chat: &ChatInfo) -> bool {
    chat.kind == ChatKind::Agent && text(home, "agent_id") == chat.agent_id
}

pub async fn is_home(tx: &mut impl Records, chat: &ChatInfo) -> bool {
    chat.kind == ChatKind::Agent && matches!(load(tx).await, Ok(Some(home)) if is_of(&home, chat))
}

/// Typing instead of choosing an entry closes the entries card and starts a task.
pub async fn typed(tx: &mut impl Records, chat: &ChatInfo) -> Result<()> {
    if chat.kind == ChatKind::Agent
        && let Some(mut home) = load(tx).await?
        && is_of(&home, chat)
        && home["mode"] == "none"
    {
        home["mode"] = json!("task");
        tx.save(&home).await?;
    }
    Ok(())
}

/// What the agent of the home chat is told before the user's words.
pub async fn directive(tx: &mut impl Records, chat: &ChatInfo) -> Result<Option<String>> {
    if chat.kind != ChatKind::Agent {
        return Ok(None);
    }
    let Some(home) = load(tx).await?.filter(|home| is_of(home, chat)) else {
        return Ok(None);
    };
    let mut words = COLLABORATOR.to_owned();
    if let Some(name) = home["preferred_name"].as_str() {
        words.push_str(&format!("The user's name is {name}.\n"));
    }
    words.push_str(match text(&home, "mode") {
        "plan" => "Mode plan: ask focused questions, then call draft_propose with kind=plan and 2-4 ordered goals.\n",
        "brainstorm" => "Mode brainstorm: talk it through and propose nothing until the user asks \"Propose a goal from this\".\n",
        _ => "Mode task: when the task is clear, call draft_propose once with kind=goal.\n",
    });
    Ok(Some(words))
}

impl<A: Adapters> Work<A> {
    pub async fn home(&self) -> Result<Value> {
        let mut tx = self.db.begin().await?;
        let (home, chat) = open(&mut tx).await?;
        let body = shown(&mut tx, &home, &chat).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(body)
    }

    pub async fn set_name(&self, name: &str) -> Result<Value> {
        let mut tx = self.db.begin().await?;
        let (mut home, chat) = open(&mut tx).await?;
        home["preferred_name"] = json!(name);
        if home["welcomed"] != true {
            home["welcomed"] = json!(true);
            let agent = text(&home, "agent_id").to_owned();
            let (words, card) = if has_goals(&mut tx).await? {
                (
                    format!("Welcome back, {name}. Here is your work."),
                    "home_work",
                )
            } else {
                (
                    format!("Nice to meet you, {name}. How do you want to start?"),
                    "home_entries",
                )
            };
            greet(&mut tx, &chat, &agent, &words, card).await?;
        }
        tx.save(&home).await?;
        let body = shown(&mut tx, &home, &chat).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(body)
    }

    /// The user picks how to start: `plan`, `task` or `brainstorm`.
    pub async fn entry(&self, device: &str, entry: &str) -> Result<Value> {
        let (mode, label, reply) = match entry {
            "plan" => ("plan", "Plan with me", PLAN_REPLY),
            "task" => ("task", "Got a task in mind?", TASK_REPLY),
            "brainstorm" => ("brainstorm", "Let's brainstorm", BRAINSTORM_REPLY),
            _ => {
                return Err(Error::new(
                    Kind::Validation,
                    "entry must be plan, task or brainstorm",
                ));
            }
        };
        let mut tx = self.db.begin().await?;
        let (mut home, chat) = open(&mut tx).await?;
        let user = Author::User {
            device: Some(device),
        };
        say(&mut tx, &chat, user, &[Part::Text(label)]).await?;
        let agent = Author::Agent(text(&home, "agent_id"));
        say(&mut tx, &chat, agent, &[Part::Text(reply)]).await?;
        home["mode"] = json!(mode);
        tx.save(&home).await?;
        let body = shown(&mut tx, &home, &chat).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(body)
    }
}
