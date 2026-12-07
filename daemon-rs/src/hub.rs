use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use laravel::axum::extract::RawQuery;
use laravel::axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use laravel::axum::response::Response;
use laravel::context::Context;
use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::Daemon;

pub async fn emit(d: &Daemon, topic: &str, kind: &str, data: &Value) -> laravel::Result<i64> {
    let data = data.to_string();
    let seq = db::query!("INSERT INTO events(topic,type,data) VALUES ({topic},{kind},{data}) RETURNING seq").insert_returning_id().await?;
    d.changed.send_modify(|v| *v += 1);
    Ok(seq.unwrap_or_default())
}

async fn head() -> laravel::Result<i64> {
    Ok(db::query!("SELECT COALESCE((SELECT seq FROM sqlite_sequence WHERE name='events'),0)").scalar::<i64>().await?.unwrap_or(0))
}

fn param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query.split('&').find_map(|kv| kv.strip_prefix(key)?.strip_prefix('='))
}

pub async fn upgrade(d: Inject<Daemon>, RawQuery(query): RawQuery, up: WebSocketUpgrade) -> Response {
    let d = Arc::<Daemon>::from(d);
    let query = query.unwrap_or_default();
    let topics: HashSet<String> = param(&query, "topics").unwrap_or_default().split(',').filter(|t| !t.is_empty()).map(Into::into).collect();
    let last_seq = param(&query, "last_seq").and_then(|s| s.parse::<i64>().ok());
    let scope = Context::current().expect("handler context");
    up.on_upgrade(move |socket| scope.scope(serve(d, socket, topics, last_seq)))
}

async fn send(socket: &mut WebSocket, value: Value) -> bool {
    socket.send(Message::Text(value.to_string().into())).await.is_ok()
}

// Same shape as Go's Hub.Serve: the events table is the log; each connection tails it from a cursor and is woken by `changed`.
async fn serve(d: Arc<Daemon>, mut socket: WebSocket, topics: HashSet<String>, last_seq: Option<i64>) {
    let mut changed = d.changed.subscribe();
    let Ok(head) = head().await else { return };
    let mut cursor = match last_seq {
        Some(n) if n < 0 || n > head => {
            send(&mut socket, json!({"op": "resync_required", "seq": head})).await;
            let _ = socket.send(Message::Close(None)).await;
            return;
        }
        Some(n) => n,
        None => head,
    };
    if !send(&mut socket, json!({"op": "welcome", "seq": head})).await {
        return;
    }
    loop {
        loop {
            let after = cursor;
            let Ok(rows) = db::query!("SELECT seq,topic,type,data FROM events WHERE seq > {after} ORDER BY seq LIMIT 256").select().await else { return };
            let full = rows.len() == 256;
            for row in rows {
                let (seq, topic): (i64, String) = (row.try_get("seq").unwrap_or_default(), row.try_get("topic").unwrap_or_default());
                cursor = seq;
                if topics.contains(&topic) {
                    let (kind, data): (String, String) = (row.try_get("type").unwrap_or_default(), row.try_get("data").unwrap_or_default());
                    let data: Value = serde_json::from_str(&data).unwrap_or_default();
                    if !send(&mut socket, json!({"op": "event", "seq": seq, "topic": topic, "type": kind, "data": data})).await {
                        return;
                    }
                }
            }
            if !full {
                break;
            }
        }
        tokio::select! {
            _ = changed.changed() => {}
            _ = tokio::time::sleep(Duration::from_secs(1)) => {}
            msg = socket.recv() => match msg {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                Some(Ok(_)) => {}
            },
        }
    }
}

pub async fn post_event(d: Inject<Daemon>, request: Request) -> laravel::Result<Json<Value>> {
    let body: Value = request.json()?;
    let topic = body["topic"].as_str().or_abort(400)?;
    let seq = emit(&d, topic, body["type"].as_str().unwrap_or("test"), &body["data"]).await?;
    Ok(Json(json!({"seq": seq})))
}
