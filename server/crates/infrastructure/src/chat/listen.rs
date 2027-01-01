//! What an engine says while a turn runs: it is written into the parts of the message and told.

use std::future::Future;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use domain::chat::turn::turn_cost;
use domain::ops::Dollars;
use domain::{Error, Result};
use serde_json::{Value, json};
use tokio::sync::watch;

use super::field;
use super::files::file_request;
use crate::engines::acp;

/// What a running turn asks of the node around it.
pub trait Listener: Sync {
    /// Saves the message as it is now and tells the piece that is new.
    fn delta(
        &self,
        msg: &Value,
        delta: &Value,
        at: &Progress,
    ) -> impl Future<Output = Result<()>> + Send;
    /// The answer to a `session/request_permission`.
    fn permission(&self, params: &Value) -> impl Future<Output = anyhow::Result<Value>> + Send;
}

/// What a turn measures on the way.
#[derive(Default)]
pub struct RunStats {
    pub native_id: Option<String>,
    pub start: Option<std::time::Instant>,
    pub ttft_ms: Option<u128>,
    pub permission_wait_ms: u128,
    pub baseline_cost: Option<i64>,
    pub cumulative_cost: Option<i64>,
    pub context_used: Option<i64>,
    pub context_size: Option<i64>,
    pub stderr_tail: Option<String>,
}

/// How far the message has come: the last line of the engine in it, and what was measured by then.
pub struct Progress {
    pub heard: u64,
    /// JSON, as it is stored.
    pub stats: String,
}

impl RunStats {
    fn text(&self) -> String {
        json!({"native_id":self.native_id,"ttft_ms":self.ttft_ms.map(|ms| ms as u64),
            "permission_wait_ms":self.permission_wait_ms as u64,
            "baseline_cost":self.baseline_cost,"cumulative_cost":self.cumulative_cost,
            "context_used":self.context_used,"context_size":self.context_size})
        .to_string()
    }

    pub fn at(&self, heard: u64) -> Progress {
        Progress {
            heard,
            stats: self.text(),
        }
    }

    /// As an earlier server stored it.
    pub fn read(stored: &Value) -> Self {
        Self {
            native_id: stored["native_id"].as_str().map(str::to_owned),
            start: None,
            ttft_ms: stored["ttft_ms"].as_u64().map(u128::from),
            permission_wait_ms: stored["permission_wait_ms"].as_u64().unwrap_or(0).into(),
            baseline_cost: stored["baseline_cost"].as_i64(),
            cumulative_cost: stored["cumulative_cost"].as_i64(),
            context_used: stored["context_used"].as_i64(),
            context_size: stored["context_size"].as_i64(),
            stderr_tail: None,
        }
    }

    pub fn turn_cost(&self) -> Option<i64> {
        turn_cost(self.cumulative_cost, self.baseline_cost)
    }
}

/// How long an engine may stay silent. Tests set it lower.
fn idle_timeout() -> Duration {
    std::env::var("LEGOS_TURN_IDLE_TIMEOUT_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|&ms| ms > 0)
        .map(Duration::from_millis)
        .unwrap_or(Duration::from_secs(180))
}

/// What one prompt is sent with.
pub struct Scene<'a, L> {
    pub listener: &'a L,
    pub cwd: &'a Path,
    pub read_only: bool,
    /// What the limits leave, in millionths of a dollar.
    pub budget_headroom: Option<i64>,
}

/// What the engine works on.
pub enum Task {
    /// `turn` names it for the next server, when the engine outlives this one.
    New { input: Value, turn: Option<String> },
    /// Asked by an earlier server, with this request.
    Begun { request: String },
}

pub enum Reply {
    /// The engine answered, with its whole reply.
    Answered(Value),
    Cancelled,
    OverBudget,
}

/// Sends the prompt and takes in what the engine does until it answers, is stopped or costs too much.
/// `msg` keeps what was written also when this fails.
pub async fn speak<L: Listener>(
    peer: &mut acp::Peer,
    task: Task,
    msg: &mut Value,
    stats: &Mutex<RunStats>,
    stop: &mut watch::Receiver<bool>,
    scene: Scene<'_, L>,
) -> anyhow::Result<Reply> {
    let state = tokio::sync::Mutex::new(msg.clone());
    let (budget_stop, mut budget_rx) = watch::channel(false);
    let scope = FrameScope {
        scene,
        message: &state,
        stats,
        heard: peer.heard(),
        written: AtomicU64::new(0),
        hold: peer.hold(),
        budget_stop,
        batch: tokio::sync::Mutex::new(Batch {
            pending: None,
            flushed: std::time::Instant::now(),
        }),
    };
    let idle_timeout = idle_timeout();
    let (over, prompt_over) = watch::channel(false);
    scope
        .written
        .store(scope.heard.load(Ordering::Relaxed), Ordering::Relaxed);
    let request = match task {
        Task::New { input, turn } => peer.ask("session/prompt", input, turn.as_deref()).await?,
        Task::Begun { request } => request,
    };
    let prompt = async {
        let result = tokio::select! {
        biased;
        _ = stop.wait_for(|stop| *stop) => None,
        _ = budget_rx.wait_for(|stop| *stop) => None,
        reply = tokio::time::timeout(
            Duration::from_secs(900),
            peer.listen(&request, "session/prompt", Some(idle_timeout), |frame| scope.incoming(frame)),
        ) => Some(reply),
        };
        over.send_replace(true);
        result
    };
    // Joined, not raced: a piece that is being told when the prompt ends is told to the end.
    let (result, ()) = tokio::join!(prompt, scope.flush_in_pauses(prompt_over));
    let budget_exceeded = *budget_rx.borrow();
    if result.is_some() || budget_exceeded {
        let mut current = state.lock().await;
        scope.flush(&mut current).await?;
    }
    drop(scope);
    *msg = state.into_inner();
    let keep_stderr = |peer: &acp::Peer| {
        if let Ok(mut guard) = stats.lock() {
            guard.stderr_tail = peer.stderr_tail();
        }
    };
    if budget_exceeded {
        let _ = tokio::time::timeout(Duration::from_secs(1), peer.cancel()).await;
        keep_stderr(peer);
        return Ok(Reply::OverBudget);
    }
    let Some(result) = result else {
        let _ = tokio::time::timeout(Duration::from_secs(1), peer.cancel()).await;
        return Ok(Reply::Cancelled);
    };
    match result {
        Ok(Ok(reply)) => Ok(Reply::Answered(reply)),
        Ok(Err(err)) => {
            keep_stderr(peer);
            Err(err)
        }
        Err(elapsed) => {
            keep_stderr(peer);
            Err(elapsed.into())
        }
    }
}

struct FrameScope<'a, L> {
    scene: Scene<'a, L>,
    message: &'a tokio::sync::Mutex<Value>,
    stats: &'a Mutex<RunStats>,
    /// The line that the engine's listener is at.
    heard: Arc<AtomicU64>,
    /// The last line that the message holds. Changed only while the message is locked.
    written: AtomicU64,
    hold: Option<Arc<dyn acp::Hold>>,
    budget_stop: watch::Sender<bool>,
    batch: tokio::sync::Mutex<Batch>,
}

struct Batch {
    pending: Option<Value>,
    flushed: std::time::Instant,
}

const FLUSH_EVERY: Duration = Duration::from_millis(150);

impl<L: Listener> FrameScope<'_, L> {
    async fn flush(&self, msg: &mut Value) -> Result<()> {
        let mut batch = self.batch.lock().await;
        self.write(&mut batch, msg).await
    }

    /// Tells what still waits when the engine falls silent. What fails here waits for the next
    /// flush, which reports it.
    async fn flush_in_pauses(&self, mut prompt_over: watch::Receiver<bool>) {
        while tokio::time::timeout(FLUSH_EVERY, prompt_over.wait_for(|over| *over))
            .await
            .is_err()
        {
            let _ = self.flush(&mut *self.message.lock().await).await;
        }
    }

    async fn write(&self, batch: &mut Batch, msg: &Value) -> Result<()> {
        batch.flushed = std::time::Instant::now();
        let Some(delta) = batch.pending.take() else {
            return Ok(());
        };
        let heard = self.written.load(Ordering::Relaxed);
        let at = self.stats.lock().map_err(|_| Error::internal())?.at(heard);
        let told = self.scene.listener.delta(msg, &delta, &at).await;
        if told.is_ok()
            && let Some(hold) = &self.hold
        {
            hold.saved(heard);
        }
        if told.is_err() {
            batch.pending = Some(delta);
        }
        told
    }

    async fn incoming(&self, frame: Value) -> anyhow::Result<acp::IncomingReply> {
        let params = &frame["params"];
        match field(&frame, "method") {
            "session/request_permission" => {
                let mut msg = self.message.lock().await;
                self.flush(&mut msg).await?;
                let mut params = params.clone();
                fill_tool_title(&mut params, &msg);
                drop(msg);
                let start = std::time::Instant::now();
                let answer = self.scene.listener.permission(&params).await;
                self.stats
                    .lock()
                    .map_err(|_| Error::internal())?
                    .permission_wait_ms += start.elapsed().as_millis();
                Ok(acp::IncomingReply::Result(answer?))
            }
            "fs/read_text_file" | "fs/write_text_file" => match file_request(
                self.scene.cwd,
                field(&frame, "method"),
                params,
                self.scene.read_only,
            )
            .await
            {
                Ok(value) => Ok(acp::IncomingReply::Result(value)),
                Err(error) => Ok(acp::IncomingReply::Error {
                    code: -32000,
                    message: error.to_string(),
                }),
            },
            "session/update" => {
                let mut msg = self.message.lock().await;
                let heard = self.heard.load(Ordering::Relaxed);
                self.written.store(heard, Ordering::Relaxed);
                self.update(&params["update"], &mut msg).await?;
                Ok(acp::IncomingReply::None)
            }
            _ => Ok(acp::IncomingReply::None),
        }
    }

    async fn update(&self, update: &Value, msg: &mut Value) -> Result<()> {
        let parts = msg["parts"].as_array_mut().ok_or_else(Error::internal)?;
        let kind = field(update, "sessionUpdate");
        let delta = match kind {
            "usage_update" => {
                let used = update["used"].as_i64().filter(|&n| n >= 0);
                let size = update["size"].as_i64().filter(|&n| n > 0);
                let cost = &update["cost"];
                let usd = (cost["currency"] == "USD")
                    .then(|| {
                        serde_json::from_value::<Dollars>(cost["amount"].clone())
                            .ok()
                            .and_then(|amount| amount.micros())
                    })
                    .flatten();
                if used.is_some() || size.is_some() || usd.is_some() {
                    let mut stats = self.stats.lock().map_err(|_| Error::internal())?;
                    if let Some(used) = used {
                        stats.context_used = Some(used);
                    }
                    if let Some(size) = size {
                        stats.context_size = Some(size);
                    }
                    if let Some(amount) = usd {
                        if stats
                            .cumulative_cost
                            .or(stats.baseline_cost)
                            .is_some_and(|previous| amount < previous)
                        {
                            stats.baseline_cost = None;
                        }
                        stats.cumulative_cost = Some(amount);
                        if let Some(headroom) = self.scene.budget_headroom
                            && stats.turn_cost().is_some_and(|turn| turn > headroom)
                        {
                            self.budget_stop.send_replace(true);
                        }
                    }
                }
                return Ok(());
            }

            "agent_message_chunk" | "agent_thought_chunk" => {
                let kind = if kind == "agent_message_chunk" {
                    "text"
                } else {
                    "thought"
                };
                let append = field(&update["content"], "text");
                if append.is_empty() {
                    return Ok(());
                }
                let mut stats = self.stats.lock().map_err(|_| Error::internal())?;
                if stats.ttft_ms.is_none() {
                    stats.ttft_ms = stats.start.map(|start| start.elapsed().as_millis());
                }
                drop(stats);
                let new = parts.last().is_none_or(|part| part["type"] != kind);
                if new {
                    parts.push(json!({"type":kind,"text":""}));
                }
                let index = parts.len() - 1;
                let previous = field(&parts[index], "text");
                parts[index]["text"] = json!(format!("{previous}{append}"));
                let mut delta = json!({"message_id":msg["id"],"part_index":index,"append":append});
                if new {
                    delta["type"] = json!(kind);
                }
                delta
            }
            "tool_call" | "tool_call_update" => {
                let id = field(update, "toolCallId");
                if id.is_empty() {
                    return Ok(());
                }
                let index = parts
                    .iter()
                    .position(|p| p["tool_call_id"] == id)
                    .unwrap_or_else(|| {
                        parts.push(json!({"type":"tool","tool_call_id":id}));
                        parts.len() - 1
                    });
                for key in ["kind", "title", "status"] {
                    if let Some(value) = update.get(key) {
                        parts[index][key] = value.clone();
                    }
                }
                let part = parts[index].clone();
                json!({"message_id":msg["id"],"part_index":index,"part":part})
            }
            _ => return Ok(()),
        };
        let mut batch = self.batch.lock().await;
        let text = delta.get("append").is_some();
        let same = batch.pending.as_ref().is_some_and(|p| {
            text && p.get("append").is_some()
                && p["part_index"] == delta["part_index"]
                && delta.get("type").is_none()
        });
        if same {
            let pending = batch.pending.as_mut().ok_or_else(Error::internal)?;
            let joined = format!("{}{}", field(pending, "append"), field(&delta, "append"));
            pending["append"] = json!(joined);
        } else {
            self.write(&mut batch, msg).await?;
            batch.pending = Some(delta);
        }
        if !text || batch.flushed.elapsed() >= FLUSH_EVERY {
            self.write(&mut batch, msg).await?;
        }
        Ok(())
    }
}

// Codex sends MCP approvals without a title; the earlier tool_call update carries it.
fn fill_tool_title(params: &mut Value, msg: &Value) {
    let call = &params["toolCall"];
    if !field(call, "title").is_empty() {
        return;
    }
    let id = field(call, "toolCallId");
    let title = msg["parts"]
        .as_array()
        .and_then(|parts| parts.iter().find(|part| part["tool_call_id"] == id))
        .map(|part| part["title"].clone());
    if let Some(title) = title.filter(Value::is_string) {
        params["toolCall"]["title"] = title;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titleless_codex_mcp_approval_takes_the_title_from_the_tool_part() {
        let msg = json!({"parts":[{"type":"text","text":"hi"},
            {"type":"tool","tool_call_id":"exec-1","title":"mcp.legos.draft_propose"}]});
        let mut params = json!({"toolCall":{"toolCallId":"exec-1","kind":"execute"},
            "_meta":{"is_mcp_tool_approval":true}});
        fill_tool_title(&mut params, &msg);
        assert_eq!(params["toolCall"]["title"], "mcp.legos.draft_propose");

        let mut titled = json!({"toolCall":{"toolCallId":"exec-1","title":"git status"}});
        fill_tool_title(&mut titled, &msg);
        assert_eq!(titled["toolCall"]["title"], "git status");

        let mut unknown = json!({"toolCall":{"toolCallId":"exec-9"}});
        fill_tool_title(&mut unknown, &msg);
        assert!(unknown["toolCall"]["title"].is_null());
    }
    #[derive(Default)]
    struct SlowListener(Mutex<Vec<String>>);

    impl Listener for SlowListener {
        async fn delta(&self, _: &Value, delta: &Value, _: &Progress) -> Result<()> {
            tokio::time::sleep(Duration::from_millis(300)).await;
            let mut told = self.0.lock().map_err(|_| Error::internal())?;
            told.push(field(delta, "append").into());
            Ok(())
        }

        async fn permission(&self, _: &Value) -> anyhow::Result<Value> {
            Ok(Value::Null)
        }
    }

    #[tokio::test]
    async fn a_piece_that_is_being_told_when_the_engine_ends_is_not_lost() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("engine");
        let chunk = json!({"jsonrpc":"2.0","method":"session/update","params":{"update":
            {"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"last words"}}}});
        let end = json!({"jsonrpc":"2.0","id":"1","result":{"stopReason":"end_turn"}});
        let script =
            format!("#!/bin/sh\nread -r _\necho '{chunk}'\nsleep 0.3\necho '{end}'\nsleep 5\n");
        std::fs::write(&program, script).unwrap();
        let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(&program, mode).unwrap();
        let mut engine = acp::engines(&[], None).unwrap().remove(0);
        engine.command = program.to_string_lossy().into_owned();
        let app = laravel::prelude::Application::configure()
            .try_create()
            .unwrap();
        app.boot().await.unwrap();
        app.scope(async || {
            let listener = SlowListener::default();
            let mut peer = acp::Peer::spawn(&engine, dir.path(), false).unwrap();
            let mut msg = json!({"id":"msg_1","parts":[]});
            let (_go_on, mut stop) = watch::channel(false);
            let stats = Mutex::default();
            let scene = Scene {
                listener: &listener,
                cwd: dir.path(),
                read_only: false,
                budget_headroom: None,
            };
            let task = Task::New {
                input: json!({}),
                turn: None,
            };
            let reply = speak(&mut peer, task, &mut msg, &stats, &mut stop, scene).await;
            assert!(matches!(reply, Ok(Reply::Answered(_))));
            assert_eq!(*listener.0.lock().unwrap(), ["last words"]);
        })
        .await;
    }

    #[tokio::test]
    async fn run_stats_round_trips_context_over_restart() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("engine");
        let u1 = json!({"jsonrpc":"2.0","method":"session/update","params":{"update":
            {"sessionUpdate":"usage_update","used":12000,"size":258400}}});
        let u2 = json!({"jsonrpc":"2.0","method":"session/update","params":{"update":
            {"sessionUpdate":"usage_update","used":32872,"size":258400}}});
        // Cost-only and size-only updates must preserve prior context_used / context_size.
        let u3 = json!({"jsonrpc":"2.0","method":"session/update","params":{"update":
            {"sessionUpdate":"usage_update","cost":{"currency":"USD","amount":0.02}}}});
        let u4 = json!({"jsonrpc":"2.0","method":"session/update","params":{"update":
            {"sessionUpdate":"usage_update","size":300000}}});
        let chunk = json!({"jsonrpc":"2.0","method":"session/update","params":{"update":
            {"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"ok"}}}});
        let end = json!({"jsonrpc":"2.0","id":"1","result":{"stopReason":"end_turn"}});
        let script = format!(
            "#!/bin/sh\nread -r _\necho '{u1}'\necho '{u2}'\necho '{u3}'\necho '{u4}'\necho '{chunk}'\necho '{end}'\nsleep 5\n"
        );
        std::fs::write(&program, script).unwrap();
        let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(&program, mode).unwrap();
        let mut engine = acp::engines(&[], None).unwrap().remove(0);
        engine.command = program.to_string_lossy().into_owned();
        let app = laravel::prelude::Application::configure()
            .try_create()
            .unwrap();
        app.boot().await.unwrap();
        app.scope(async || {
            let listener = SlowListener::default();
            let mut peer = acp::Peer::spawn(&engine, dir.path(), false).unwrap();
            let mut msg = json!({"id":"msg_1","parts":[]});
            let (_go_on, mut stop) = watch::channel(false);
            let stats = Mutex::default();
            let scene = Scene {
                listener: &listener,
                cwd: dir.path(),
                read_only: false,
                budget_headroom: None,
            };
            let task = Task::New {
                input: json!({}),
                turn: None,
            };
            let reply = speak(&mut peer, task, &mut msg, &stats, &mut stop, scene).await;
            assert!(matches!(reply, Ok(Reply::Answered(_))));
            let saved: Value = serde_json::from_str(&stats.lock().unwrap().at(1).stats).unwrap();
            assert_eq!(saved["context_used"], json!(32872));
            assert_eq!(saved["context_size"], json!(300000));
            assert_eq!(saved["cumulative_cost"], json!(20_000));
            let restored = RunStats::read(&saved);
            let again: Value = serde_json::from_str(&restored.at(1).stats).unwrap();
            assert_eq!(again["context_used"], json!(32872));
            assert_eq!(again["context_size"], json!(300000));
            assert_eq!(again["cumulative_cost"], json!(20_000));
        })
        .await;
    }
}
