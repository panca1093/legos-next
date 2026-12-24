use std::sync::Arc;
use std::time::Duration;

use axum::Extension;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use domain::security::{may_use_terminals, terminal_target};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};
use tokio::sync::watch;

use super::{BACKLOG, End, FRAME, REPLAY, Session, read_size};
use crate::{Daemon, http::Result, hub, security};

pub(super) async fn upgrade(
    Params(id): Params<String>,
    daemon: Inject<Daemon>,
    Extension(ticket): Extension<hub::TicketQuery>,
    up: WebSocketUpgrade,
) -> Result<Response> {
    let settings = daemon.settings.lock().await;
    let device = security::use_ticket(&ticket.0, &terminal_target(&id)).await?;
    may_use_terminals(settings.terminal.enabled, device.terminal)?;
    let session = daemon.terminals.0.lock().unwrap().live(&id)?;
    let revoked = session
        .devices
        .lock()
        .unwrap()
        .entry(device.id)
        .or_insert_with(|| watch::channel(None).0)
        .subscribe();
    let ended = session.ended.subscribe();
    Ok(Response::from_http(
        up.max_message_size(FRAME)
            .max_frame_size(FRAME)
            .max_write_buffer_size(BACKLOG)
            .on_upgrade(move |socket| serve(socket, session, ended, revoked)),
    ))
}

fn binary(bytes: Vec<u8>) -> Message {
    Message::Binary(bytes.into())
}

async fn send(
    socket: &mut WebSocket,
    frame: Message,
    ended: &mut watch::Receiver<Option<End>>,
    revoked: &mut watch::Receiver<Option<u16>>,
) -> bool {
    tokio::select! {
        biased;
        _ = revoked.wait_for(Option::is_some) => false,
        _ = ended.wait_for(|end| matches!(end, Some(End::Closed(_)))) => false,
        result = tokio::time::timeout(Duration::from_secs(1), socket.send(frame)) =>
            result.is_ok_and(|result| result.is_ok()),
    }
}

fn control(frame: Value) -> Message {
    Message::Text(frame.to_string().into())
}

async fn serve(
    mut socket: WebSocket,
    session: Arc<Session>,
    mut ended: watch::Receiver<Option<End>>,
    mut revoked: watch::Receiver<Option<u16>>,
) {
    let mut updated = session.updated.subscribe();
    let size = session.terminal.lock().unwrap().size;
    let (mut cursor, replay) = {
        let output = session.output.lock().unwrap();
        let replay = output.bytes.len().min(REPLAY);
        (output.end - replay, replay)
    };
    let ready = control(
        json!({"op":"ready","cols":size.cols,"rows":size.rows,"state":"running","replay_bytes":replay}),
    );
    let mut pending = Some(ready);
    let replay_until = cursor + replay;
    let code = loop {
        let end = *ended.borrow_and_update();
        let lost = *revoked.borrow_and_update();
        if let Some(code) = lost {
            break code;
        }
        if let Some(End::Closed(code)) = end {
            break code;
        }
        if let Some(frame) = pending.take() {
            if !send(&mut socket, frame, &mut ended, &mut revoked).await {
                let lost = *revoked.borrow();
                let code = match *ended.borrow() {
                    Some(End::Closed(code)) => code,
                    _ => 4008,
                };
                break lost.unwrap_or(code);
            }
            continue;
        }
        let next = {
            let out = session.output.lock().unwrap();
            let remaining = out.end - cursor;
            if remaining > out.bytes.len() {
                break 4008;
            }
            if remaining == 0 {
                None
            } else {
                let limit = if cursor < replay_until {
                    replay_until - cursor
                } else {
                    remaining
                };
                let len = limit.min(FRAME);
                let offset = out.bytes.len() - remaining;
                Some(
                    out.bytes
                        .range(offset..offset + len)
                        .copied()
                        .collect::<Vec<_>>(),
                )
            }
        };
        if next.is_none()
            && let Some(End::Exit(code)) = end
        {
            let _ = send(
                &mut socket,
                control(json!({"op":"exit","code":code})),
                &mut ended,
                &mut revoked,
            )
            .await;
            break 1000;
        }
        tokio::select! {
            _ = revoked.changed() => (),
            _ = ended.changed() => (),
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Binary(data))) => {
                    tokio::select! {
                        biased;
                        _ = revoked.wait_for(Option::is_some) => (),
                        _ = ended.wait_for(Option::is_some) => (),
                        result = tokio::time::timeout(Duration::from_secs(1), session.pty.write(&data)) => {
                            if result.is_err() { break 4008; }
                        }
                    }
                }
                Some(Ok(Message::Text(data))) => {
                    if let Ok(data) = serde_json::from_str::<Value>(&data)
                        && data["op"] == "resize" && let Ok(size) = read_size(&data)
                    {
                        let _ = session.resize(size);
                    }
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                _ => (),
            },
            _ = std::future::ready(()), if next.is_some() => {
                let bytes = next.unwrap();
                cursor += bytes.len();
                pending = Some(binary(bytes));
            },
            _ = updated.changed() => (),
        }
    };
    let reason = match code {
        4003 => "Device revoked",
        4008 => "Slow terminal consumer",
        4009 => "Terminal permission revoked",
        4010 => "Terminals disabled",
        _ => "Terminal closed",
    };
    hub::close(&mut socket, code, reason).await;
}
