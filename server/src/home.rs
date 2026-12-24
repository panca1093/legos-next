use axum::http::StatusCode;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::{
    Daemon,
    chat::{self, Chat, Kind},
    http::{self, Error, Result, device::auth, json_response},
    hub,
    store::{self, field},
};

const HOME_ID: &str = "home_node";

const INTRO: &str = "I'm your first teammate. I turn what you want into goals, run them myself and stop when I need you. Nothing starts until you accept a proposal.";
const NAME_QUESTION: &str = "What should I call you?";
const PLAN_REPLY: &str = "What do you want to orchestrate? I'll break it into goals.";
const TASK_REPLY: &str = "Tell me, or just brainstorm with me first.";
const BRAINSTORM_REPLY: &str =
    "Let's think it through. I won't propose anything until you ask me to.";

const COLLABORATOR: &str = "This is the user's home chat. Be an experienced collaborator: ask focused questions and challenge risky assumptions. You cannot start work, delegate or hand off; your only action tool is draft_propose, and nothing runs until the user accepts the card. Suggest a specialist agent (draft_propose kind=agent with why, purpose, engine and model) only for a distinct capability or an independent review.\n";

pub fn routes(route: &mut Router) {
    route.get("/home", get_home);
    route.put("/home/name", set_name);
    route.post("/home/entry", entry);
}

async fn resolve_agent(tx: &mut SqliteConnection) -> Result<String> {
    let mut agents = store::list(tx, "agent", None).await?;
    agents.sort_by_key(|agent| {
        (
            agent["character"].is_null(),
            agent["implicit_engine"].is_null(),
            field(agent, "created_at").to_owned(),
            field(agent, "id").to_owned(),
        )
    });
    agents
        .first()
        .map(|agent| field(agent, "id").to_owned())
        .ok_or_else(|| {
            Error::new(
                StatusCode::CONFLICT,
                "no_agent",
                "Set up your first teammate before opening home",
            )
        })
}

pub(crate) async fn load(tx: &mut SqliteConnection) -> Result<Option<Value>> {
    match store::get(tx, "home", HOME_ID).await {
        Ok((home, _)) => Ok(Some(home)),
        Err(error) if error.1 == "not_found" => Ok(None),
        Err(error) => Err(error),
    }
}

async fn say(
    tx: &mut SqliteConnection,
    chat: &Chat,
    agent: &str,
    text: &str,
    card: &str,
) -> Result<()> {
    chat::write_message(
        tx,
        chat,
        json!({"kind":"agent","agent_id":agent}),
        json!([{"type":"text","text":text},{"type":"card","card":card,"ref":HOME_ID}]),
        "completed",
    )
    .await?;
    Ok(())
}

async fn has_goals(tx: &mut SqliteConnection) -> Result<bool> {
    Ok(store::list(tx, "goal", None)
        .await?
        .iter()
        .any(|goal| goal["status"] != "discarded"))
}

async fn open(tx: &mut SqliteConnection) -> Result<(Value, Chat)> {
    let mut home = match load(tx).await? {
        Some(home) => home,
        None => {
            let home = json!({"id":HOME_ID,"agent_id":"","preferred_name":null,"mode":"none",
                "intro_seeded":false,"welcomed":false});
            store::add(tx, "home", "node", &home).await?;
            home
        }
    };
    if store::get(tx, "agent", field(&home, "agent_id"))
        .await
        .is_err()
    {
        home["agent_id"] = json!(resolve_agent(tx).await?);
        store::save(tx, &home).await?;
    }
    let agent = field(&home, "agent_id").to_owned();
    let chat = chat::ensure(tx, Kind::Agent, &agent).await?;
    if home["intro_seeded"] != true {
        let started: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM messages WHERE chat_id = ?)")
                .bind(chat.id())
                .fetch_one(&mut *tx)
                .await?;
        if !started {
            say(tx, &chat, &agent, INTRO, "home_intro").await?;
        }
        if !started || home["preferred_name"].is_null() {
            say(tx, &chat, &agent, NAME_QUESTION, "home_name").await?;
        }
        home["intro_seeded"] = json!(true);
        store::save(tx, &home).await?;
    }
    Ok((home, chat))
}

async fn view(tx: &mut SqliteConnection, home: &Value, chat: &Chat) -> Result<Value> {
    let state = if home["preferred_name"].is_null() {
        "intro"
    } else if has_goals(tx).await? {
        "work"
    } else {
        "entries"
    };
    // shortcut: no sign-in display name is stored on the node, so there is nothing to prefill from.
    Ok(
        json!({"agent_id":home["agent_id"],"chat_id":chat.id(),"preferred_name":home["preferred_name"],
        "suggested_name":null,"state":state,"mode":home["mode"]}),
    )
}

async fn get_home(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (home, chat) = open(&mut tx).await?;
    let body = view(&mut tx, &home, &chat).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(json_response(StatusCode::OK, body))
}

async fn set_name(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let input = http::body(&req)?;
    let name = http::required(&input, "name", 40)?.to_owned();
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut home, chat) = open(&mut tx).await?;
    home["preferred_name"] = json!(name);
    if home["welcomed"] != true {
        home["welcomed"] = json!(true);
        let agent = field(&home, "agent_id").to_owned();
        if has_goals(&mut tx).await? {
            let text = format!("Welcome back, {name}. Here is your work.");
            say(&mut tx, &chat, &agent, &text, "home_work").await?;
        } else {
            let text = format!("Nice to meet you, {name}. How do you want to start?");
            say(&mut tx, &chat, &agent, &text, "home_entries").await?;
        }
    }
    store::save(&mut tx, &home).await?;
    let body = view(&mut tx, &home, &chat).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(json_response(StatusCode::OK, body))
}

async fn entry(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    let (device, _) = auth(req.headers()).await?;
    let input = http::body(&req)?;
    let (mode, label, reply) = match field(&input, "entry") {
        "plan" => ("plan", "Plan with me", PLAN_REPLY),
        "task" => ("task", "Got a task in mind?", TASK_REPLY),
        "brainstorm" => ("brainstorm", "Let's brainstorm", BRAINSTORM_REPLY),
        _ => return Err(Error::invalid("entry must be plan, task or brainstorm")),
    };
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut home, chat) = open(&mut tx).await?;
    chat::write_message(
        &mut tx,
        &chat,
        json!({"kind":"user","device_id":device}),
        json!([{"type":"text","text":label}]),
        "completed",
    )
    .await?;
    chat::write_message(
        &mut tx,
        &chat,
        json!({"kind":"agent","agent_id":home["agent_id"]}),
        json!([{"type":"text","text":reply}]),
        "completed",
    )
    .await?;
    home["mode"] = json!(mode);
    store::save(&mut tx, &home).await?;
    let body = view(&mut tx, &home, &chat).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(json_response(StatusCode::OK, body))
}

pub(crate) async fn is_home(db: &mut SqliteConnection, chat: &Chat) -> bool {
    chat.kind == Kind::Agent
        && matches!(load(db).await, Ok(Some(home)) if field(&home, "agent_id") == field(&chat.data, "agent_id"))
}

/// Typing instead of choosing an entry closes the entries card and starts a task.
pub(crate) async fn typed(tx: &mut SqliteConnection, chat: &Chat) -> Result<()> {
    if chat.kind == Kind::Agent
        && let Some(mut home) = load(tx).await?
        && field(&home, "agent_id") == field(&chat.data, "agent_id")
        && home["mode"] == "none"
    {
        home["mode"] = json!("task");
        store::save(tx, &home).await?;
    }
    Ok(())
}

pub(crate) async fn directive(db: &mut SqliteConnection, chat: &Chat) -> Result<Option<String>> {
    if chat.kind != Kind::Agent {
        return Ok(None);
    }
    let Some(home) = load(db).await? else {
        return Ok(None);
    };
    if field(&home, "agent_id") != field(&chat.data, "agent_id") {
        return Ok(None);
    }
    let mut text = COLLABORATOR.to_owned();
    if let Some(name) = home["preferred_name"].as_str() {
        text.push_str(&format!("The user's name is {name}.\n"));
    }
    text.push_str(match field(&home, "mode") {
        "plan" => "Mode plan: ask focused questions, then call draft_propose with kind=plan and 2-4 ordered goals.\n",
        "brainstorm" => "Mode brainstorm: talk it through and propose nothing until the user asks \"Propose a goal from this\".\n",
        _ => "Mode task: when the task is clear, call draft_propose once with kind=goal.\n",
    });
    Ok(Some(text))
}
