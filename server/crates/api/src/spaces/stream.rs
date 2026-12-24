//! The socket of one terminal.

use std::time::Duration;

use application::spaces::Spaces;
use application::spaces::ports::{Next, View};
use axum::Extension;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::{Json, size};
use crate::error::ApiError;
use crate::http::{TicketQuery, close};

const FRAME: usize = 64 * 1024;
const BACKLOG: usize = 1024 * 1024;

pub(super) async fn upgrade<A: Json>(
    Params(id): Params<String>,
    spaces: Inject<Spaces<A>>,
    Extension(ticket): Extension<TicketQuery>,
    up: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let view = spaces.attach_terminal(&ticket.0, &id).await?;
    Ok(Response::from_http(
        up.max_message_size(FRAME)
            .max_frame_size(FRAME)
            .max_write_buffer_size(BACKLOG)
            .on_upgrade(move |socket| serve(socket, view)),
    ))
}

async fn send(socket: &mut WebSocket, frame: Message, view: &impl View) -> bool {
    tokio::select! {
        biased;
        _ = view.stopped() => false,
        result = tokio::time::timeout(Duration::from_secs(1), socket.send(frame)) =>
            result.is_ok_and(|result| result.is_ok()),
    }
}

fn control(frame: Value) -> Message {
    Message::Text(frame.to_string().into())
}

async fn serve(mut socket: WebSocket, mut view: impl View) {
    let (cols, rows) = view.size();
    let ready = json!({"op":"ready","cols":cols,"rows":rows,"state":"running","replay_bytes":view.replay()});
    let mut pending = Some(control(ready));
    let code = loop {
        if let Some(code) = view.why_stopped() {
            break code;
        }
        if let Some(frame) = pending.take() {
            if !send(&mut socket, frame, &view).await {
                break view.why_stopped().unwrap_or(4008);
            }
            continue;
        }
        tokio::select! {
            next = view.next() => match next {
                Next::Output(bytes) => pending = Some(Message::Binary(bytes.into())),
                Next::Exit(code) => {
                    let _ = send(&mut socket, control(json!({"op":"exit","code":code})), &view).await;
                    break 1000;
                }
                Next::Stopped(code) => break code,
            },
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Binary(data))) => {
                    if !view.write(&data).await {
                        break 4008;
                    }
                }
                Some(Ok(Message::Text(data))) => {
                    if let Ok(data) = serde_json::from_str::<Value>(&data)
                        && data["op"] == "resize"
                        && let Ok((cols, rows)) = size(&data)
                    {
                        view.resize(cols, rows);
                    }
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                _ => (),
            },
        }
    };
    let reason = match code {
        4003 => "Device revoked",
        4008 => "Slow terminal consumer",
        4009 => "Terminal permission revoked",
        4010 => "Terminals disabled",
        _ => "Terminal closed",
    };
    close(&mut socket, code, reason).await;
}
