use std::time::Duration;

use axum::http::Method;
use futures_util::{SinkExt, StreamExt};
use laravel::db::sqlx;
use serde_json::json;
use tokio_tungstenite::{connect_async, tungstenite::Message};

use super::{Env, server};
use crate::{node, security, store};

const PUBLIC: &[(&str, &str, &str)] = &[
    (
        "GET",
        "/api/v1/health",
        "tells a client that the server runs, and its version",
    ),
    (
        "POST",
        "/api/v1/pair",
        "a new device has no token yet; it sends the pairing code",
    ),
    (
        "POST",
        "/api/v1/pair/local",
        "a new device has no token yet; it sends the local token file",
    ),
    (
        "POST",
        "/api/v1/pair-requests",
        "a new device asks the owner to let it in",
    ),
    (
        "GET",
        "/api/v1/pair-requests/{request_id}",
        "the waiting device asks for the answer with its own secret",
    ),
    (
        "GET",
        "/oauth/callback",
        "the browser returns from a sign-in; the one-time state is the proof",
    ),
    (
        "GET",
        "/mcp-proxy/{harness}/{id}",
        "the proof is exchanged inside the socket; see mcp_proxy_socket_needs_its_proof",
    ),
];

// The framework adds this route itself. It accepts only links signed with the app's key, and Studio makes none.
const FRAMEWORK_SIGNED: &str = "/_workflow/resume";

fn made_up(uri: &str) -> String {
    uri.split('/')
        .map(|part| {
            if part.starts_with('{') {
                "made-up"
            } else {
                part
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

async fn revoked_token(env: &Env) -> String {
    let token = security::token().unwrap_or_else(|_| panic!("random token"));
    env.app
        .scope(async || {
            let mut db = store::connection().await.expect("db");
            sqlx::query(
                "INSERT INTO devices(id,hash,name,platform,terminal,revoked_at) VALUES (?,?,'old','cli',1,?)",
            )
            .bind(store::id("dev"))
            .bind(security::hash(&token))
            .bind(store::now())
            .execute(&mut *db)
            .await
            .expect("revoked device");
        })
        .await;
    token
}

#[tokio::test]
async fn every_route_outside_the_public_list_needs_a_login() {
    let env = server().await;
    let origin = env.base.trim_end_matches("/api/v1");
    let revoked = revoked_token(&env).await;
    let callers = [
        ("no token", None),
        ("wrong token", Some("0".repeat(64))),
        ("revoked device", Some(revoked)),
    ];
    let routes: Vec<(&str, &str)> = env
        .app
        .routes()
        .iter()
        .flat_map(|route| {
            route
                .methods
                .iter()
                .map(|method| (method.as_str(), route.uri.as_str()))
        })
        .filter(|(method, _)| *method != "HEAD")
        .collect();
    assert!(routes.len() > 150, "only {} routes found", routes.len());

    let mut wrong = vec![];
    for (method, uri, _) in PUBLIC {
        if !routes.contains(&(method, uri)) {
            wrong.push(format!("{method} {uri}: public, but not a route"));
        }
    }
    for (method, uri) in &routes {
        if PUBLIC.iter().any(|(m, u, _)| (m, u) == (method, uri)) {
            continue;
        }
        let want = if *uri == FRAMEWORK_SIGNED { 403 } else { 401 };
        for (caller, token) in &callers {
            let mut req = env.client.request(
                Method::from_bytes(method.as_bytes()).expect("method"),
                format!(
                    "{origin}{}?ticket={}",
                    made_up(uri),
                    token.as_deref().unwrap_or_default()
                ),
            );
            if let Some(token) = token {
                req = req.bearer_auth(token);
            }
            req = if *method == "GET" {
                // Without these a socket route answers 400 before it looks at the ticket.
                req.header("connection", "upgrade")
                    .header("upgrade", "websocket")
                    .header("sec-websocket-version", "13")
                    .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
            } else {
                req.json(&json!({}))
            };
            let answer = match req.timeout(Duration::from_secs(5)).send().await {
                Ok(resp) if resp.status() == want => continue,
                Ok(resp) => resp.status().to_string(),
                Err(error) => error.to_string(),
            };
            wrong.push(format!(
                "{method} {uri} with {caller}: {answer}, not {want}"
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong answers:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[tokio::test]
async fn mcp_proxy_socket_needs_its_proof() {
    let env = server().await;
    node::ensure_proxy_token(&env.data).expect("proxy token");
    let url = format!(
        "{}/mcp-proxy/codex/made-up",
        env.base
            .trim_end_matches("/api/v1")
            .replacen("http", "ws", 1)
    );
    let call = json!({"jsonrpc":"2.0","id":1,"method":"initialize"}).to_string();

    let (mut socket, _) = connect_async(&url).await.expect("socket");
    socket
        .send(Message::Text(call.clone().into()))
        .await
        .expect("send");
    let reply = tokio::time::timeout(Duration::from_secs(5), socket.next()).await;
    assert!(
        !matches!(reply, Ok(Some(Ok(Message::Text(_)))) | Err(_)),
        "call before the proof: {reply:?}"
    );

    let (mut socket, _) = connect_async(&url).await.expect("socket");
    socket
        .send(Message::Text("0".repeat(64).into()))
        .await
        .expect("send");
    let challenge = socket.next().await;
    assert!(
        matches!(challenge, Some(Ok(Message::Text(_)))),
        "{challenge:?}"
    );
    for text in ["bm90IGEgcHJvb2Y=".to_owned(), call] {
        let _ = socket.send(Message::Text(text.into())).await;
    }
    let reply = tokio::time::timeout(Duration::from_secs(5), socket.next()).await;
    assert!(
        !matches!(reply, Ok(Some(Ok(Message::Text(_)))) | Err(_)),
        "call after a wrong proof: {reply:?}"
    );
}
