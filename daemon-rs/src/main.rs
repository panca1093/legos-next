mod acp;
mod hub;
mod vecmem;

use std::collections::{HashMap, HashSet};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};

use laravel::db;
use laravel::http::sse::{Event, EventStream};
use laravel::prelude::*;
use serde_json::{Value, json};
use tokio::sync::{Mutex as AsyncMutex, broadcast};


struct Daemon {
    engine_cmd: String,
    engine_cwd: String,
    live: AsyncMutex<HashMap<String, Arc<AsyncMutex<acp::Peer>>>>,
    busy: Mutex<HashSet<String>>,
    feed: broadcast::Sender<(String, Value)>,
    changed: tokio::sync::watch::Sender<u64>,
}

fn new_id(prefix: &str) -> String {
    format!("{prefix}_{}", uuid::Uuid::new_v4().simple())
}

// shortcut: any anyhow failure becomes a 500; the Go daemon maps to typed problem+json codes.
fn fail<E: std::fmt::Display>(e: E) -> laravel::Error {
    laravel::abort_with(500, e.to_string())
}

async fn insert_message(session: &str, message: &Value) -> laravel::Result<()> {
    let (id, data) = (message["id"].as_str().unwrap_or_default().to_owned(), message.to_string());
    db::query!("INSERT INTO messages(id,session_id,data) VALUES ({id},{session},{data})").insert().await?;
    Ok(())
}

fn new_message(session: &str, author: Value, text: &str) -> Value {
    json!({"id": new_id("msg"), "session_id": session, "author": author, "parts": [{"type": "text", "text": text}]})
}

async fn create_session(Params(space_id): Params<String>) -> laravel::Result<(StatusCode, Json<Value>)> {
    let id = new_id("ses");
    let value = json!({"id": id, "space_id": space_id, "title": "New session", "busy": false});
    let data = value.to_string();
    db::query!("INSERT INTO sessions(id,space_id,data) VALUES ({id},{space_id},{data})").insert().await?;
    Ok((StatusCode::CREATED, Json(value)))
}

async fn list_messages(Params(session): Params<String>) -> laravel::Result<Json<Value>> {
    db::query!("SELECT id FROM sessions WHERE id = {session}").select_one().await?.or_abort(404)?;
    let rows = db::query!("SELECT data FROM messages WHERE session_id = {session} ORDER BY seq").select().await?;
    let mut items = Vec::new();
    for row in rows {
        let data: String = row.try_get("data")?;
        items.push(serde_json::from_str::<Value>(&data).map_err(fail)?);
    }
    Ok(Json(json!({"items": items, "next_cursor": null})))
}

#[laravel::input]
struct NewMessage {
    text: Option<String>,
}

async fn send_message(d: Inject<Daemon>, Params(session): Params<String>, request: Request) -> laravel::Result<(StatusCode, Json<Value>)> {
    let key = request.header("idempotency-key").map(str::trim).filter(|k| !k.is_empty() && k.len() <= 128).or_abort(400)?.to_owned();
    let text = request.parse::<NewMessage>()?.text.filter(|t| !t.trim().is_empty() && t.chars().count() <= 20000).or_abort(400)?;
    db::query!("SELECT id FROM sessions WHERE id = {session}").select_one().await?.or_abort(404)?;

    if let Some(prior) = db::query!("SELECT text, response FROM idempotency WHERE session_id = {session} AND key = {key}").select_one().await? {
        let (prior_text, response): (String, String) = (prior.try_get("text")?, prior.try_get("response")?);
        if prior_text != text {
            return Err(laravel::abort_with(409, "This Idempotency-Key belongs to different text"));
        }
        return Ok((StatusCode::ACCEPTED, Json(serde_json::from_str(&response).map_err(fail)?)));
    }
    if !d.busy.lock().unwrap().insert(session.clone()) {
        return Err(laravel::abort_with(409, "A turn is already running in this session"));
    }

    let message = new_message(&session, json!({"kind": "user"}), &text);
    let response = json!({"message": message, "routed_to": [], "answered_card": null});
    let encoded = response.to_string();
    insert_message(&session, &message).await?;
    db::query!("INSERT INTO idempotency(session_id,key,text,response) VALUES ({session},{key},{text},{encoded})").insert().await?;

    let (daemon, id) = (Arc::<Daemon>::from(d), session.clone());
    laravel::task::spawn(async move {
        if let Err(e) = turn(&daemon, &id, &text).await {
            eprintln!("turn failed for {id}: {e:#}");
            let note = new_message(&id, json!({"kind": "system"}), "Engine turn failed. Check the daemon log.");
            let _ = insert_message(&id, &note).await;
            daemon.feed.send((id.clone(), json!({"type": "message.created", "data": note}))).ok();
            daemon.live.lock().await.remove(&id);
        }
        daemon.busy.lock().unwrap().remove(&id);
        daemon.feed.send((id.clone(), json!({"type": "session.idle"}))).ok();
    });
    Ok((StatusCode::ACCEPTED, Json(response)))
}

async fn turn(d: &Daemon, session: &str, text: &str) -> anyhow::Result<()> {
    let existing = d.live.lock().await.get(session).cloned();
    let peer = match existing {
        Some(p) if p.lock().await.alive() => p,
        _ => {
            let mut p = acp::Peer::spawn(&acp::Engine { command: d.engine_cmd.clone(), args: vec![] }, &d.engine_cwd)?;
            p.initialize().await?;
            p.new_session(&d.engine_cwd).await?;
            let p = Arc::new(AsyncMutex::new(p));
            d.live.lock().await.insert(session.to_owned(), p.clone());
            p
        }
    };
    let mut peer = peer.lock().await;
    let mut reply = String::new();
    let params = json!({"sessionId": peer.native_id, "prompt": [{"type": "text", "text": text}]});
    let result = peer
        .call("session/prompt", params, |m| {
            if m.method.as_deref() == Some("session/update") {
                let update = &m.params.as_ref().map(|p| p["update"].clone()).unwrap_or_default();
                if update["sessionUpdate"] == "agent_message_chunk" {
                    reply.push_str(update["content"]["text"].as_str().unwrap_or_default());
                }
                d.feed.send((session.to_owned(), json!({"type": "session.update", "data": m.params}))).ok();
            }
        })
        .await;
    if let Err(e) = &result {
        eprintln!("engine stderr tail: {}", peer.stderr_tail());
        anyhow::bail!("{e}");
    }
    let message = new_message(session, json!({"kind": "agent"}), &reply);
    insert_message(session, &message).await.map_err(|e| anyhow::anyhow!("{e:?}"))?;
    d.feed.send((session.to_owned(), json!({"type": "message.created", "data": message}))).ok();
    Ok(())
}

async fn stream(d: Inject<Daemon>, Params(session): Params<String>) -> EventStream {
    let mut feed = d.feed.subscribe();
    EventStream::channel(async move |sender| {
        loop {
            match feed.recv().await {
                Ok((id, event)) if id == session => {
                    let kind = event["type"].as_str().unwrap_or("update").to_owned();
                    sender.send(Event::new(&kind, Json(event))).await?;
                }
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(_) => break,
            }
        }
        Ok(())
    })
}

fn api(route: &mut Router) {
    route.post("/spaces/{space_id}/sessions", create_session);
    route.get("/sessions/{session_id}/messages", list_messages);
    route.post("/sessions/{session_id}/messages", send_message);
    route.get("/sessions/{session_id}/stream", stream);
    route.get("/stream", hub::upgrade);
    route.post("/events", hub::post_event);
    route.post("/memory", vecmem::index);
    route.post("/memory/search", vecmem::search);
    route.get("/memory/diag", vecmem::diag);
}

fn main() -> ExitCode {
    vecmem::register();
    Application::configure()
        .with_services(|app| {
            let (feed, _) = broadcast::channel(1024);
            app.instance(Daemon {
                engine_cmd: std::env::var("ENGINE_COMMAND").unwrap_or_else(|_| "target/fakeengine".into()),
                engine_cwd: std::env::var("ENGINE_CWD").unwrap_or_else(|_| ".".into()),
                live: Default::default(),
                busy: Default::default(),
                feed,
                changed: tokio::sync::watch::channel(0).0,
            });
        })
        .booted(async |_| {
            db::query!("CREATE TABLE IF NOT EXISTS sessions(id TEXT PRIMARY KEY, space_id TEXT NOT NULL, data TEXT NOT NULL); CREATE TABLE IF NOT EXISTS messages(seq INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT UNIQUE NOT NULL, session_id TEXT NOT NULL REFERENCES sessions(id), data TEXT NOT NULL); CREATE INDEX IF NOT EXISTS messages_session_seq ON messages(session_id,seq); CREATE TABLE IF NOT EXISTS events(seq INTEGER PRIMARY KEY AUTOINCREMENT, topic TEXT NOT NULL, type TEXT NOT NULL, data TEXT NOT NULL); CREATE VIRTUAL TABLE IF NOT EXISTS memory_vec USING vec0(note_id INTEGER PRIMARY KEY, scope_key TEXT, embedding float[384]); CREATE TABLE IF NOT EXISTS idempotency(session_id TEXT NOT NULL, key TEXT NOT NULL, text TEXT NOT NULL, response TEXT NOT NULL, PRIMARY KEY(session_id,key));").unprepared().await?;
            Ok::<(), laravel::Error>(())
        })
        .with_routing(|routing, _| {
            routing.api(api).api_prefix("/api/v1");
        })
        .run()
}
