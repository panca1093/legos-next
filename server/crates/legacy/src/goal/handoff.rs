use application::work::handoff as rules;
use application::work::ports::Harness;
use domain::chat::{ChatInfo, ChatKind};

use super::*;
use crate::http::session;
use crate::{chat_area, work_area};

pub(super) fn routes(route: &mut Router) {
    route.post("/handoffs/{id}/accept", accept);
}

/// The engines of this computer, as the rules of handoffs know them.
pub(crate) fn engines(daemon: &Daemon) -> Vec<Harness> {
    daemon
        .engines
        .iter()
        .map(|engine| Harness {
            id: engine.id().to_string(),
            key: engine.key.to_string(),
            name: engine.name.to_string(),
            installed: crate::engines::is_installed(engine),
            read_only: engine.read_only(),
        })
        .collect()
}

pub async fn offer_from_mcp(daemon: &Arc<Daemon>, scope: &Scope, args: &Value) -> Result<Value> {
    let chat = chat_area::info(&scope.chat);
    Ok(work_area::cases(daemon.clone())
        .offer(&chat, &scope.agent, args)
        .await?)
}

/// Ends a handoff's turn in its session.
pub(crate) async fn on_turn(
    db: &mut SqliteConnection,
    chat: &Chat,
    agent_id: &str,
    stop: &str,
    error: Option<&str>,
    reply: &str,
) -> Result<()> {
    let (Kind::Session, Some(id)) = (chat.kind, chat.data["handoff_id"].as_str()) else {
        return Ok(());
    };
    let info = chat_area::info(chat);
    let mut tx = work_area::within(db);
    Ok(rules::on_turn(&mut tx, &info, id, agent_id, stop, error, reply).await?)
}

/// For a turn that broke before it could record its own end.
pub(crate) async fn turn_failed(
    daemon: &Daemon,
    chat: &Chat,
    agent_id: &str,
    error: &str,
) -> Result<()> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    on_turn(&mut tx, chat, agent_id, "failed", Some(error), "").await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(())
}

pub(crate) async fn roster(
    db: &mut SqliteConnection,
    daemon: &Daemon,
    chat: &Chat,
    agent_id: &str,
) -> Result<String> {
    let info = chat_area::info(chat);
    let from_handoff = !chat.data["handoff_id"].is_null();
    let mut tx = work_area::within(db);
    Ok(rules::roster(&mut tx, &engines(daemon), &info, from_handoff, agent_id).await?)
}

pub(crate) async fn outcomes(db: &mut SqliteConnection, chat_id: &str) -> Result<String> {
    Ok(rules::outcomes(&mut work_area::within(db), chat_id).await?)
}

async fn pending(db: &mut SqliteConnection, id: &str) -> Result<Value> {
    Ok(rules::pending(&mut work_area::within(db), id, "accepted").await?)
}

async fn origin(db: &mut SqliteConnection, handoff: &Value) -> Result<(ChatInfo, &'static str)> {
    Ok(rules::origin(&mut work_area::within(db), handoff).await?)
}

/// The origin session's own repository; an agent chat has one only when the space has exactly one.
async fn origin_repo(
    db: &mut SqliteConnection,
    chat: &ChatInfo,
    space_id: &str,
) -> Result<Option<Value>> {
    if chat.kind == ChatKind::Session {
        return match chat.source_id.as_deref() {
            Some(id) => Ok(Some(session::repository(db, space_id, id).await?)),
            None => Ok(None),
        };
    }
    let mut repos = store::list(db, "source", Some(space_id)).await?;
    repos.retain(|source| source["kind"] == "repo");
    Ok(repos.pop().filter(|_| repos.is_empty()))
}

async fn accept(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    _req: Request,
) -> Result<Response> {
    // Spawned so a dropped client connection cannot leave a worktree behind.
    let handoff = laravel::task::spawn(async move { accept_offer(&daemon, &id).await })
        .await
        .map_err(|_| Error::internal())??;
    Ok(json_response(StatusCode::ACCEPTED, handoff))
}

async fn accept_offer(daemon: &Inject<Daemon>, id: &str) -> Result<Value> {
    // Refuse what can be refused before doing any git work.
    let source = {
        let mut db = store::connection().await?;
        let handoff = pending(&mut db, id).await?;
        let (chat, level) = origin(&mut db, &handoff).await?;
        let space_id = field(&handoff, "space_id");
        rules::check_target(
            &mut work_area::within(&mut db),
            &engines(daemon),
            space_id,
            field(&handoff, "from_agent_id"),
            level,
            &handoff["target"],
        )
        .await?;
        origin_repo(&mut db, &chat, space_id).await?
    };
    let session_id = store::id("ses");
    let prepared = match &source {
        Some(source) => Some(
            session::prepare_worktree(daemon, source, &json!({}), &session_id, "branch").await?,
        ),
        None => None,
    };
    let committed = {
        let _paths = daemon.terminal_paths.lock().await;
        commit_accept(daemon, id, &session_id, source.as_ref(), prepared.as_ref()).await
    };
    match committed {
        Ok(accepted) => {
            hub::notify(daemon);
            turn::launch(
                daemon,
                accepted.chat,
                accepted.reservation,
                accepted.brief,
                accepted.trigger,
            );
            Ok(rules::view(accepted.handoff))
        }
        Err(error) => {
            session::discard_worktree(source.as_ref(), prepared.as_ref()).await;
            Err(error)
        }
    }
}

struct Accepted {
    handoff: Value,
    chat: Chat,
    reservation: turn::Reservation,
    brief: String,
    trigger: String,
}

async fn commit_accept(
    daemon: &Daemon,
    id: &str,
    session_id: &str,
    source: Option<&Value>,
    prepared: Option<&session::PreparedWorktree>,
) -> Result<Accepted> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let mut handoff = pending(&mut tx, id).await?;
    let (_, level) = origin(&mut tx, &handoff).await?;
    let space_id = field(&handoff, "space_id").to_owned();
    let from = field(&handoff, "from_agent_id").to_owned();
    let target = handoff["target"].clone();
    let checked = rules::check_target(
        &mut work_area::within(&mut tx),
        &engines(daemon),
        &space_id,
        &from,
        level,
        &target,
    )
    .await?;
    let mut card = rules::display(&checked, &target);
    let engine = daemon.engine(&checked.engine.id)?;
    let agent = match checked.agent {
        Some(agent) => agent,
        None if target["new_agent"].is_object() => {
            let mut spec = target["new_agent"].clone();
            spec["why"] = json!(field(&handoff, "reason"));
            crate::draft::make_agent(&mut tx, daemon, &spec).await?
        }
        None => workspace::ensure_engine_agent(&mut tx, daemon, engine).await?,
    };
    card["id"] = agent["id"].clone();
    let title: String = field(&handoff, "title").chars().take(120).collect();
    let input = json!({"mode": if source.is_some() { "branch" } else { "none" },
        "title": title, "lead_agent_id": agent["id"]});
    let mut extra = json!({"handoff_id": id, "access": level});
    if let Some(model) = handoff["model_id"].as_str() {
        extra["model"] =
            json!({"id":model,"engine_id":engine.id(),"agent_id":agent["id"],"required":true});
    }
    let data = session::insert_session(
        &mut tx, &space_id, session_id, &input, source, prepared, &extra,
    )
    .await?;
    let chat = Chat {
        kind: Kind::Session,
        data,
    };
    let author = if store::get(&mut tx, "agent", &from).await.is_ok() {
        json!({"kind":"agent","agent_id":from})
    } else {
        json!({"kind":"user"})
    };
    let brief = field(&handoff, "brief").to_owned();
    let message = chat::write_message(
        &mut tx,
        &chat,
        author,
        json!([{"type":"text","text":brief}]),
        "completed",
    )
    .await?;
    let reservation = daemon.turns.admit(&mut tx, &chat, &agent, engine).await?;
    handoff["agent"] = card;
    handoff["state"] = json!("accepted");
    handoff["status"] = json!("working");
    handoff["session_id"] = json!(session_id);
    handoff["resolved_at"] = json!(store::now());
    store::save(&mut tx, &handoff).await?;
    rules::tell(&mut work_area::within(&mut tx), &handoff, "handoff.updated").await?;
    tx.commit().await?;
    Ok(Accepted {
        handoff,
        chat,
        reservation,
        brief,
        trigger: field(&message, "id").to_owned(),
    })
}
