//! Turns whose engine outlived the last server: finding them at the start and going on with them.

use std::any::Any;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use application::chat::run::{self as turn_run, Turn, Writing};
use infrastructure::chat::listen::{self, Scene, Task};
use infrastructure::chat::peers;
use infrastructure::chat::running::{self, Begun};

use super::{Reservation, Take, Telling, engine_usage};
use crate::{
    Daemon, acp,
    chat::{Chat, Kind},
    chat_area,
    http::{Error, Result},
    hub, mcp,
    store::{self, field},
    work_area,
};

/// An engine that an earlier server left in the middle of a turn, with what belongs to it.
pub struct Left {
    peer: acp::Peer,
    _lease: mcp::Lease,
    _skills: peers::Lent,
    begun: Begun,
    /// When the engine was done, once that is heard.
    done: Arc<OnceLock<i64>>,
}

/// What ends when the turn is saved.
pub type Kept = Box<dyn Any + Send>;

pub struct Ready {
    chat: Chat,
    reservation: Reservation,
    left: Left,
}

/// Finds the turns that the last server left. After this, what is not in `running_turns` was interrupted.
pub async fn find(daemon: &Arc<Daemon>) -> Vec<Ready> {
    let mut ready = vec![];
    let mut messages = vec![];
    for (message, far) in daemon.terminals.left_engines().await {
        // An engine that nobody goes on with ends as it is dropped.
        match prepare(daemon, &message, far).await {
            Ok(Some(turn)) => {
                ready.push(turn);
                messages.push(message);
            }
            Ok(None) => (),
            Err(error) => eprintln!("a turn could not go on: {}", error.2),
        }
    }
    let kept: Vec<&str> = messages.iter().map(String::as_str).collect();
    if let Err(error) = running::keep_only(&kept).await {
        eprintln!("turns of the last server: {}", error.detail);
    }
    ready
}

/// Goes on with them, once all that was interrupted is cleared away: that also drops open questions.
pub fn take_up(daemon: &Arc<Daemon>, turns: Vec<Ready>) {
    for Ready {
        chat,
        reservation,
        left,
    } in turns
    {
        let data = &left.begun.data;
        let started = data["started_at"].as_i64().unwrap_or(i64::MAX);
        let before = chrono::Utc::now()
            .timestamp_millis()
            .saturating_sub(started);
        let done = left.done.clone();
        let begun = turn_run::Begun {
            message: left.begun.message.clone(),
            run_id: field(data, "run_id").into(),
            created_at: left.begun.run_created_at.clone(),
            elapsed: std::time::Duration::from_millis(before.max(0) as u64),
            skills: serde_json::from_value(data["delivered_skills"].clone()).unwrap_or_default(),
            left,
        };
        let job = (chat.kind == Kind::Issue && chat.data["wake"]["look"] != true).then(|| {
            (
                field(&chat.data, "goal_id").to_owned(),
                chat.id().to_owned(),
            )
        });
        let turn = Turn {
            chat,
            place: reservation,
        };
        let daemon = daemon.clone();
        laravel::task::spawn(async move {
            let cases = chat_area::cases(daemon.clone());
            let Some((goal, issue)) = job else {
                cases.go_on(turn, begun).await;
                return;
            };
            let stop = daemon.clone();
            let id = issue.clone();
            let turn = async move {
                // The server may have died between the owner's cancel and the stop of the turn.
                if work_area::cases(stop.clone()).unwanted(&id).await {
                    stop.turns.stop(&id);
                }
                cases.go_on(turn, begun).await;
                let now = chrono::Utc::now().timestamp_millis();
                let since = done.get().copied().unwrap_or(now).saturating_sub(started);
                since.max(0) as f64 / 60_000.0
            };
            crate::goal::taken_up(daemon, goal, issue, turn).await;
        });
    }
}

async fn prepare(daemon: &Arc<Daemon>, message: &str, far: acp::Far) -> Result<Option<Ready>> {
    let mut peer = acp::Peer::far(far);
    let Some(begun) = running::find(message).await? else {
        return Ok(None);
    };
    peer.go_on(begun.heard, begun.active_tools());
    let data = &begun.data;
    peer.native_id = field(data, "native_id").into();
    let kind = match field(data, "chat_kind") {
        "session" => Kind::Session,
        "issue" => Kind::Issue,
        _ => Kind::Agent,
    };
    let chat = Chat {
        kind,
        data: data["chat"].clone(),
    };
    let agent = &data["agent"];
    let engine = daemon.engine(field(data, "engine_id"))?;
    let reservation = daemon.turns.reserve(&chat, agent, engine)?;
    daemon.turns.survives(chat.id(), &reservation.agent);
    // Here and not later: a tool call may wait at the port already.
    let memory = application::memory::Turn::new(message, field(data, "trigger"));
    let memory = Some(Arc::new(memory));
    daemon
        .turns
        .set_memory(chat.id(), &reservation.agent, memory);
    let scope = mcp::Scope {
        chat: chat.clone(),
        agent: reservation.agent.clone(),
    };
    let lease = mcp::Lease::restore(daemon, scope, &data["lease"], &engine.key)?;
    let skills = data["skills"].as_str().map(PathBuf::from);
    let skills = peers::Lent::new(skills, &peer);
    Ok(Some(Ready {
        chat,
        reservation,
        left: Left {
            peer,
            _lease: lease,
            _skills: skills,
            begun,
            done: Default::default(),
        },
    }))
}

/// Hears the engine out, as `speak` does for a turn of its own.
pub async fn go_on(
    daemon: &Arc<Daemon>,
    left: Left,
    chat: &Chat,
    reservation: &mut Reservation,
    headroom: Option<i64>,
    writing: Writing<'_>,
) -> Result<turn_run::Reply> {
    let Left {
        mut peer,
        _lease,
        _skills,
        begun,
        done,
    } = left;
    // A client that was cut off gets what the last server saved but did not tell.
    {
        let mut db = store::connection().await?;
        hub::emit(&mut db, &chat.topic(), "message.created", writing.message).await?;
    }
    hub::notify(daemon);
    let listener = Telling {
        daemon,
        chat,
        agent: &reservation.profile,
        engine: &reservation.engine,
    };
    let folder = PathBuf::from(field(&begun.data, "folder"));
    let scene = Scene {
        listener: &listener,
        cwd: &folder,
        read_only: begun.data["read_only"] == true || chat.read_only(),
        budget_headroom: headroom,
    };
    let task = Task::Begun {
        request: field(&begun.data, "request").into(),
    };
    let stats = Mutex::new(begun.stats);
    let stop = &mut reservation.slot.stop;
    let spoken = listen::speak(&mut peer, task, writing.message, &stats, stop, scene).await;
    let mut stats = stats.into_inner().map_err(|_| Error::internal())?;
    let stopped = |reason: &str| turn_run::Reply {
        stop_reason: reason.into(),
        usage: None,
    };
    let reply = match spoken {
        Ok(listen::Reply::Answered(reply)) => {
            let stop_reason = field(&reply, "stopReason").to_owned();
            if domain::chat::turn::keeps_stderr(&stop_reason) {
                stats.stderr_tail = peer.stderr_tail();
            }
            let usage = engine_usage(&reply["usage"]);
            Ok(turn_run::Reply { stop_reason, usage })
        }
        Ok(listen::Reply::OverBudget) => Ok(stopped("budget")),
        Ok(listen::Reply::Cancelled) => Ok(stopped("cancelled")),
        Err(error) => Err(Error::engine(error.to_string())),
    };
    writing.measured.take(stats, &reservation.engine);
    // A server that was away hears the end long after it: that time is nobody's work.
    if let Some(at) = peer.done_at() {
        let _ = done.set(at);
        let since = chrono::Utc::now().timestamp_millis().saturating_sub(at);
        writing.measured.done_for = std::time::Duration::from_millis(since.max(0) as u64);
    }
    // It ends when its answer is saved. The next turn starts one that loads the chat.
    daemon.left.lock().unwrap().insert(
        reservation.slot.key().clone(),
        Box::new((peer, _lease, _skills)),
    );
    reply
}
