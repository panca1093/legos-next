use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::{Extension, extract::Request, middleware::Next, response::Response as AxumResponse};
use domain::security::STREAM;
use infrastructure::security::is_paired;
use laravel::context::Context;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::time::{Instant, MissedTickBehavior};

use crate::{Daemon, http, security, store};

pub async fn emit(
    tx: &mut SqliteConnection,
    topic: &str,
    kind: &str,
    data: &Value,
) -> http::Result<i64> {
    Ok(infrastructure::events::emit(tx, &ActivityLog, topic, kind, data).await?)
}

/// The activity log, and what the new crates ask areas that have not moved.
#[derive(Clone, Copy)]
pub struct ActivityLog;

impl infrastructure::events::Activity for ActivityLog {
    async fn record(
        &self,
        db: &mut SqliteConnection,
        topic: &str,
        kind: &str,
        data: &Value,
    ) -> domain::Result<()> {
        infrastructure::ops::record(db, topic, kind, data).await
    }
}

/// The live stream, as the new crates see it.
pub struct Stream(pub watch::Sender<()>);

impl application::ports::Changes for Stream {
    fn notify(&self) {
        self.0.send_replace(());
    }
}

/// The running node, as the new crates see it.
pub struct Running(pub Arc<Daemon>);

impl application::ports::Changes for Running {
    fn notify(&self) {
        notify(&self.0);
    }
}

pub fn notify(daemon: &Daemon) {
    daemon.changed.send_replace(());
}

#[derive(Clone)]
pub struct TicketQuery(pub String);

pub async fn redact_stream_query(mut req: Request, next: Next) -> AxumResponse {
    let path = req.uri().path();
    if path == "/api/v1/stream"
        || path
            .strip_prefix("/api/v1/terminals/")
            .and_then(|rest| rest.strip_suffix("/stream"))
            .is_some_and(|id| !id.is_empty() && !id.contains('/'))
    {
        let ticket = req
            .uri()
            .query()
            .unwrap_or_default()
            .split('&')
            .find_map(|kv| kv.strip_prefix("ticket="))
            .unwrap_or_default()
            .to_owned();
        let mut parts = req.uri().clone().into_parts();
        parts.path_and_query = path.parse().ok();
        *req.uri_mut() =
            axum::http::Uri::from_parts(parts).expect("a URI without its query is valid");
        req.extensions_mut().remove::<axum::extract::OriginalUri>();
        req.extensions_mut().insert(TicketQuery(ticket));
        let method = req.method().clone();
        let path = req.uri().path().to_owned();
        let response = next.run(req).await;
        eprintln!("{method} {path} {}", response.status().as_u16());
        return response;
    }
    next.run(req).await
}

pub async fn upgrade(
    daemon: Inject<Daemon>,
    Extension(ticket): Extension<TicketQuery>,
    up: WebSocketUpgrade,
) -> http::Result<Response> {
    let device = security::use_ticket(&ticket.0, STREAM).await?.id;
    let context = Context::current().ok_or_else(http::Error::internal)?;
    let daemon = Arc::from(daemon);
    Ok(Response::from_http(
        up.max_message_size(16 * 1024)
            .max_frame_size(16 * 1024)
            .on_upgrade(move |socket| context.scope(serve(daemon, socket, device))),
    ))
}

async fn bounds() -> http::Result<(i64, i64)> {
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let head = store::head(&mut tx).await?;
    let oldest: Option<i64> =
        sqlx::query_scalar("SELECT min(seq) FROM events WHERE at >= unixepoch()-604800")
            .fetch_one(&mut *tx)
            .await?;
    Ok((head, oldest.unwrap_or(head + 1)))
}

async fn send(socket: &mut WebSocket, frame: Value) -> bool {
    tokio::time::timeout(
        Duration::from_secs(1),
        socket.send(Message::Text(frame.to_string().into())),
    )
    .await
    .is_ok_and(|result| result.is_ok())
}

pub async fn close(socket: &mut WebSocket, code: u16, reason: &'static str) {
    let _ = tokio::time::timeout(
        Duration::from_millis(250),
        socket.send(Message::Close(Some(CloseFrame {
            code,
            reason: reason.into(),
        }))),
    )
    .await;
}

fn valid_topic(topic: &str) -> bool {
    topic.len() <= 64
        && (matches!(topic, "node" | "needs")
            || topic.split_once(':').is_some_and(|(kind, id)| {
                matches!(kind, "space" | "session" | "goal" | "issue" | "agent")
                    && !id.is_empty()
                    && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            }))
}

async fn error(socket: &mut WebSocket, detail: &str) -> bool {
    send(
        socket,
        json!({"op":"error","code":"validation_failed","detail":detail}),
    )
    .await
}

type EventRow = (i64, String, String, String);

async fn events(after: i64) -> http::Result<Vec<EventRow>> {
    let mut db = store::connection().await?;
    Ok(sqlx::query_as("SELECT seq,topic,type,data FROM events WHERE seq > ? AND at >= unixepoch()-604800 ORDER BY seq LIMIT 1025")
        .bind(after).fetch_all(&mut *db).await?)
}

struct NodeSubGuard {
    daemon: Arc<Daemon>,
    active: bool,
}

impl NodeSubGuard {
    fn set(&mut self, subscribed: bool) {
        if self.active == subscribed {
            return;
        }
        if subscribed {
            self.daemon.node_subscribers.fetch_add(1, Ordering::Relaxed);
        } else {
            self.daemon.node_subscribers.fetch_sub(1, Ordering::Relaxed);
        }
        self.active = subscribed;
    }
}

impl Drop for NodeSubGuard {
    fn drop(&mut self) {
        if self.active {
            self.daemon.node_subscribers.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

async fn serve(daemon: Arc<Daemon>, mut socket: WebSocket, device: String) {
    let mut node_sub = NodeSubGuard {
        daemon: Arc::clone(&daemon),
        active: false,
    };
    let mut changed = daemon.changed.subscribe();
    let Ok((mut baseline, _)) = bounds().await else {
        return;
    };
    let mut cursor = None;
    let mut delivered = 0;
    let mut start = None;
    let mut topics = HashSet::new();
    let mut timer = tokio::time::interval(Duration::from_secs(1));
    timer.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        if let Some(after) = cursor {
            let Ok(batch) = events(after).await else {
                return;
            };
            if batch.len() > 1024 && batch.iter().all(|row| topics.contains(&row.1)) {
                close(&mut socket, 4008, "slow consumer").await;
                return;
            }
            let full = batch.len() == 1025;
            for (seq, topic, kind, data) in batch {
                cursor = Some(seq);
                if topics.contains(&topic) {
                    let Ok(mut data) = store::parse(&data) else {
                        return;
                    };
                    if kind == "engine.login" {
                        crate::engines::reveal(&daemon, &mut data);
                    }
                    if !send(
                        &mut socket,
                        json!({"op":"event","seq":seq,"topic":topic,"type":kind,"data":data}),
                    )
                    .await
                    {
                        close(&mut socket, 4008, "slow consumer").await;
                        return;
                    }
                    delivered = seq;
                }
            }
            if full {
                changed.mark_changed();
            }
        }
        tokio::select! {
            _ = changed.changed() => {}
            _ = timer.tick() => {
                if !is_paired(&device).await.unwrap_or(false) {
                    close(&mut socket,4003,"device revoked").await;
                    return;
                }
            }
            _ = async { if let Some(deadline) = start { tokio::time::sleep_until(deadline).await; } }, if start.is_some() => {
                cursor = Some(baseline);
                start = None;
            }
            frame = socket.recv() => {
                let text = match frame {
                    Some(Ok(Message::Text(text))) => text,
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                    _ => return,
                };
                let Ok(frame) = serde_json::from_str::<Value>(&text) else {
                    if !error(&mut socket,"Expected a JSON frame").await { return; }
                    continue;
                };
                let ok = match store::field(&frame,"op") {
                    "hello" => {
                        let Ok((head,oldest)) = bounds().await else { return };
                        if cursor.is_none() && start.is_none() { baseline = head; }
                        send(&mut socket,json!({"op":"welcome","seq":head,"oldest_seq":oldest,"server_time":store::now()})).await
                    }
                    "subscribe" | "unsubscribe" => {
                        let subscribe = frame["op"] == "subscribe";
                        let mut valid = frame["topics"].is_array();
                        if let Some(requested) = frame["topics"].as_array() {
                            for topic in requested {
                                let Some(topic) = topic.as_str().filter(|t| valid_topic(t)) else { valid = false; continue; };
                                if !subscribe { topics.remove(topic); }
                                else if topics.len() < 128 || topics.contains(topic) { topics.insert(topic.to_owned()); }
                                else { valid = false; }
                            }
                        }
                        if subscribe && cursor.is_none() && start.is_none() && !topics.is_empty() {
                            start = Some(Instant::now()+Duration::from_millis(250));
                        }
                        node_sub.set(topics.contains("node"));
                        valid || error(&mut socket,"One or more topics are invalid").await
                    }
                    "resume" => {
                        let Ok((head,oldest)) = bounds().await else { return };
                        match frame["after"].as_i64() {
                            Some(after) if after >= delivered && after >= oldest - 1 && after <= head => {
                                cursor = Some(after);
                                start = None;
                                true
                            }
                            Some(_) => send(&mut socket,json!({"op":"resync_required","oldest_seq":oldest})).await,
                            None => error(&mut socket,"after must be an integer").await,
                        }
                    }
                    "ping" => send(&mut socket,json!({"op":"pong","server_time":store::now()})).await,
                    _ => error(&mut socket,"Unknown stream operation").await,
                };
                if !ok { return; }
            }
        }
    }
}
