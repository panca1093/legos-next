use std::time::{Duration, Instant};

use axum::http::{HeaderMap, StatusCode};
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{Error, Result, body, json_response, required, snapshot};
use crate::{
    Daemon, hub,
    store::{self, field},
    term,
};

pub fn routes(route: &mut Router) {
    route.get("/health", health);
    route.get("/node", node);
    route.get("/node/doctor", doctor);
    route.get("/node/settings", settings);
    route.patch("/node/settings", update_settings);
    route.post("/pair", pair);
    route.post("/pair/local", pair_local);
    route.post("/pairing-codes", pairing_code);
    route.get("/devices", devices);
    route.delete("/devices/{id}", revoke);
    route.put("/devices/{id}/permissions", update_device);
    route.post("/stream-tickets", ticket);
}

pub fn hash(plain: &str) -> String {
    Sha256::digest(plain.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn token() -> Result<String> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| Error::internal())?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get("authorization")?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .filter(|s| !s.is_empty())
}

fn unauthenticated() -> Error {
    Error::new(
        StatusCode::UNAUTHORIZED,
        "unauthenticated",
        "A valid device token is required",
    )
}

pub async fn auth(headers: &HeaderMap) -> Result<(String, bool)> {
    let digest = hash(bearer(headers).ok_or_else(unauthenticated)?);
    let mut db = store::connection().await?;
    sqlx::query_as("SELECT id, terminal FROM devices WHERE hash = ? AND revoked_at IS NULL")
        .bind(digest)
        .fetch_optional(&mut *db)
        .await?
        .ok_or_else(unauthenticated)
}

pub async fn new_pair_code(db: &mut SqliteConnection, port: u16) -> Result<Value> {
    sqlx::query("DELETE FROM pair_codes WHERE expires_at <= unixepoch()")
        .execute(&mut *db)
        .await?;
    for _ in 0..8 {
        let mut bytes = [0_u8; 6];
        getrandom::fill(&mut bytes).map_err(|_| Error::internal())?;
        let alphabet = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
        let code: String = bytes
            .iter()
            .map(|byte| alphabet[usize::from(*byte & 31)] as char)
            .collect();
        let inserted =
            sqlx::query("INSERT OR IGNORE INTO pair_codes VALUES (?, unixepoch() + 600)")
                .bind(hash(&code))
                .execute(&mut *db)
                .await?;
        if inserted.rows_affected() == 1 {
            return Ok(json!({"code":code,"expires_at":store::time(600),
                "qr_payload":format!("legos://pair?node=http%3A%2F%2F127.0.0.1%3A{port}&code={code}")}));
        }
    }
    Err(Error::internal())
}

async fn health() -> Json<Value> {
    Json(json!({"status":"ok","version":env!("CARGO_PKG_VERSION")}))
}

async fn node(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let id: String = sqlx::query_scalar("SELECT value FROM settings WHERE key = 'node_id'")
        .fetch_one(&mut *tx)
        .await?;
    let ready: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM engine_probes WHERE json_extract(result,'$.ok') = 1",
    )
    .fetch_one(&mut *tx)
    .await?;
    let spaces: i64 = sqlx::query_scalar("SELECT count(*) FROM entities WHERE kind = 'space'")
        .fetch_one(&mut *tx)
        .await?;
    let agents: i64 = sqlx::query_scalar("SELECT count(*) FROM entities WHERE kind = 'agent'")
        .fetch_one(&mut *tx)
        .await?;
    let name = daemon.config.name.as_deref().unwrap_or("Local");
    let kind = daemon.config.kind.as_deref().unwrap_or("local");
    Ok(snapshot(
        json!({"id":id,"name":name,"kind":kind,"port":daemon.config.port,"version":env!("CARGO_PKG_VERSION"),
        "acp_protocol_version":1,"engines_ready":ready,"counts":{"spaces":spaces,"agents":agents,"active_goals":0,"worktrees":0}}),
        seq,
        None,
    ))
}

async fn doctor(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let repo_path = super::query(&req, "repo_path")
        .map(|p| p.trim().to_owned())
        .filter(|p| !p.is_empty());
    let report = crate::node::diagnose(
        &daemon.config,
        &daemon.engines,
        false,
        false,
        repo_path.as_deref().map(std::path::Path::new),
    )
    .await
    .map_err(|error| {
        eprintln!("node/doctor failed: {error:#}");
        Error::internal()
    })?;
    let mut db = store::connection().await?;
    let seq = store::head(&mut db).await?;
    Ok(snapshot(
        serde_json::to_value(report).map_err(|_| Error::internal())?,
        seq,
        None,
    ))
}

async fn settings(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let config = daemon.settings.lock().await;
    Ok(snapshot(
        json!({"terminal":config.terminal}),
        store::head(&mut *store::connection().await?).await?,
        None,
    ))
}

async fn update_settings(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    let mut config = daemon.settings.lock().await;
    let (_, terminal) = auth(req.headers()).await?;
    let input = body(&req)?;
    let enabled = input["terminal"]["enabled"]
        .as_bool()
        .ok_or_else(|| Error::invalid("terminal.enabled must be a boolean"))?;
    if enabled && config.kind.as_deref() == Some("remote") {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Enable remote terminals with the node CLI",
        ));
    }
    if enabled {
        term::gate(true, terminal)?;
    }
    let mut next = config.clone();
    next.terminal.enabled = enabled;
    crate::node::save_config(&next)?;
    let data = apply_terminal_setting(&daemon, &mut config, enabled).await?;
    Ok(json_response(StatusCode::OK, data))
}

pub async fn apply_terminal_setting(
    daemon: &Daemon,
    config: &mut crate::node::Config,
    enabled: bool,
) -> Result<Value> {
    config.terminal.enabled = enabled;
    if !enabled {
        term::record_closed(daemon, daemon.terminals.revoke(None, 4010)).await?;
    }
    let data = json!({"terminal":config.terminal});
    let mut db = store::connection().await?;
    hub::emit(&mut db, "node", "node.settings_changed", &data).await?;
    hub::notify(daemon);
    Ok(data)
}

async fn pairing_code(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    Ok(json_response(
        StatusCode::CREATED,
        new_pair_code(&mut db, daemon.config.port).await?,
    ))
}

fn rate_limit(attempts: &std::sync::Mutex<(Instant, u8)>) -> Result<()> {
    let mut attempts = attempts.lock().map_err(|_| Error::internal())?;
    if attempts.0.elapsed() >= Duration::from_secs(60) {
        *attempts = (Instant::now(), 0);
    }
    if attempts.1 >= 10 {
        return Err(Error::new(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            "Try pairing again in one minute",
        ));
    }
    attempts.1 += 1;
    Ok(())
}

fn device_input(data: &Value) -> Result<(&str, &str)> {
    let name = required(data, "device_name", 64)?;
    let platform = required(data, "platform", 16)?;
    if !matches!(platform, "macos" | "windows" | "android" | "ios" | "cli") {
        return Err(Error::invalid("Unknown device platform"));
    }
    Ok((name, platform))
}

async fn register(tx: &mut SqliteConnection, name: &str, platform: &str) -> Result<Response> {
    let id = store::id("dev");
    let raw = token()?;
    let terminal: bool = sqlx::query_scalar("SELECT NOT EXISTS (SELECT 1 FROM devices)")
        .fetch_one(&mut *tx)
        .await?;
    let now = store::now();
    sqlx::query(
        "INSERT INTO devices(id,hash,name,platform,terminal,last_seen_at) VALUES (?,?,?,?,?,?)",
    )
    .bind(&id)
    .bind(hash(&raw))
    .bind(name)
    .bind(platform)
    .bind(terminal)
    .bind(&now)
    .execute(&mut *tx)
    .await?;
    Ok(json_response(
        StatusCode::CREATED,
        json!({"device":as_device(id,name.into(),platform.into(),terminal,Some(now),None),"token":raw}),
    ))
}

async fn pair(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    let data = body(&req)?;
    let (name, platform) = device_input(&data)?;
    let code = field(&data, "code").trim().to_ascii_uppercase();
    if code.len() != 6 {
        return Err(Error::invalid(
            "Enter the six-character code printed by studio pair",
        ));
    }
    rate_limit(&daemon.pairing_attempts)?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let deleted = sqlx::query("DELETE FROM pair_codes WHERE hash = ? AND expires_at > unixepoch()")
        .bind(hash(&code))
        .execute(&mut *tx)
        .await?;
    if deleted.rows_affected() != 1 {
        return Err(Error::invalid("Pairing code is invalid, used or expired"));
    }
    let res = register(&mut tx, name, platform).await?;
    tx.commit().await?;
    Ok(res)
}

pub fn origin_allowed(origin: &str) -> bool {
    matches!(
        origin,
        "tauri://localhost" | "http://tauri.localhost" | "https://tauri.localhost"
    ) || url::Url::parse(origin).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && matches!(url.host_str(), Some("localhost" | "127.0.0.1"))
    })
}

pub(crate) fn is_desktop_origin(headers: &HeaderMap) -> bool {
    headers
        .get("origin")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|origin| {
            matches!(
                origin,
                "tauri://localhost" | "http://tauri.localhost" | "https://tauri.localhost"
            )
        })
}

pub fn is_local_peer(ip: std::net::IpAddr) -> bool {
    ip.is_loopback()
}

pub(crate) fn same_machine(headers: &HeaderMap) -> bool {
    let proxied = [
        "x-forwarded-for",
        "forwarded",
        "x-real-ip",
        "tailscale-user-login",
    ];
    if proxied.iter().any(|h| headers.contains_key(*h)) {
        return false;
    }
    let host_ok = headers
        .get("host")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| url::Url::parse(&format!("http://{v}")).ok())
        .is_some_and(|url| matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")));
    let origin_ok = match headers.get("origin") {
        None => true,
        Some(value) => value.to_str().is_ok_and(origin_allowed),
    };
    host_ok && origin_ok
}

async fn pair_local(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    if !same_machine(req.headers()) || !is_local_peer(req.ip()) {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Local pairing needs a local Host and Origin",
        ));
    }
    let data = body(&req)?;
    let (name, platform) = device_input(&data)?;
    rate_limit(&daemon.local_pairing_attempts)?;
    let expected = std::fs::read_to_string(daemon.config.data.join("local.token"))
        .map_err(|_| Error::invalid("local.token is missing; run studio init"))?;
    let given = field(&data, "token");
    let expected = expected.trim().as_bytes();
    let matches = given.len() == expected.len()
        && given
            .bytes()
            .zip(expected)
            .fold(0, |acc, (a, b)| acc | (a ^ b))
            == 0;
    if expected.is_empty() || !matches {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "local.token does not match",
        ));
    }
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let res = register(&mut tx, name, platform).await?;
    tx.commit().await?;
    Ok(res)
}

type DeviceRow = (String, String, String, bool, Option<String>, Option<String>);

pub(crate) fn as_device(
    id: String,
    name: String,
    platform: String,
    terminal: bool,
    last_seen_at: Option<String>,
    revoked_at: Option<String>,
) -> Value {
    json!({"id":id,"name":name,"platform":platform,"permissions":if terminal {vec!["terminal"]} else {vec![]},"last_seen_at":last_seen_at,"revoked_at":revoked_at})
}

async fn devices(req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let rows: Vec<DeviceRow> = sqlx::query_as(
        "SELECT id,name,platform,terminal,last_seen_at,revoked_at FROM devices ORDER BY id",
    )
    .fetch_all(&mut *tx)
    .await?;
    Ok(snapshot(
        store::items(
            rows.into_iter()
                .map(|(id, name, platform, terminal, last, revoked)| {
                    as_device(id, name, platform, terminal, last, revoked)
                })
                .collect(),
        ),
        seq,
        None,
    ))
}

async fn revoke(
    Params(id): Params<String>,
    daemon: Inject<Daemon>,
    req: Request,
) -> Result<Response> {
    let _settings = daemon.settings.lock().await;
    let (caller, terminal) = auth(req.headers()).await?;
    if caller != id && !terminal {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Only a device with terminal permission may revoke another device",
        ));
    }
    let mut db = store::connection().await?;
    let changed =
        sqlx::query("UPDATE devices SET revoked_at = ? WHERE id = ? AND revoked_at IS NULL")
            .bind(store::now())
            .bind(&id)
            .execute(&mut *db)
            .await?
            .rows_affected();
    if changed == 0 {
        return Err(Error::not_found());
    }
    let closed = daemon.terminals.revoke(Some(&id), 4003);
    hub::emit(&mut db, "node", "device.revoked", &json!({"device_id":id})).await?;
    drop(db);
    hub::notify(&daemon);
    term::record_closed(&daemon, closed).await?;
    Ok(json_response(StatusCode::NO_CONTENT, Value::Null))
}

async fn update_device(
    Params(id): Params<String>,
    daemon: Inject<Daemon>,
    req: Request,
) -> Result<Response> {
    let _settings = daemon.settings.lock().await;
    let (_, terminal) = auth(req.headers()).await?;
    if !terminal {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Device lacks terminal permission",
        ));
    }
    let enabled = body(&req)?["terminal"]
        .as_bool()
        .ok_or_else(|| Error::invalid("terminal must be a boolean"))?;
    let mut db = store::connection().await?;
    let (id,name,platform,terminal,last,revoked): DeviceRow =
        sqlx::query_as("UPDATE devices SET terminal = ? WHERE id = ? AND revoked_at IS NULL RETURNING id,name,platform,terminal,last_seen_at,revoked_at")
        .bind(enabled).bind(id).fetch_optional(&mut *db).await?.ok_or_else(Error::not_found)?;
    let closed = if enabled {
        Vec::new()
    } else {
        daemon.terminals.revoke(Some(&id), 4009)
    };
    hub::emit(
        &mut db,
        "node",
        "terminal.permission_changed",
        &json!({"device_id":id,"terminal":terminal}),
    )
    .await?;
    drop(db);
    hub::notify(&daemon);
    term::record_closed(&daemon, closed).await?;
    Ok(json_response(
        StatusCode::OK,
        as_device(id, name, platform, terminal, last, revoked),
    ))
}

async fn ticket(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    let data = body(&req)?;
    let settings = if field(&data, "target") == "terminal" {
        Some(daemon.settings.lock().await)
    } else {
        None
    };
    let (device, allowed) = auth(req.headers()).await?;
    let target = match settings.as_ref() {
        Some(settings) => {
            term::gate(settings.terminal.enabled, allowed)?;
            let id = required(&data, "terminal_id", 128)?;
            daemon.terminals.check(id)?;
            format!("terminal:{id}")
        }
        None if field(&data, "target") == "stream" && data["terminal_id"].is_null() => {
            "stream".to_owned()
        }
        None => return Err(Error::invalid("Expected target: stream or terminal")),
    };
    let raw = token()?;
    let mut db = store::connection().await?;
    sqlx::query("DELETE FROM stream_tickets WHERE expires_at <= ?")
        .bind(chrono::Utc::now().timestamp_millis())
        .execute(&mut *db)
        .await?;
    let expiry = store::time(30);
    sqlx::query("INSERT INTO stream_tickets VALUES (?, ?, ?, ?)")
        .bind(hash(&raw))
        .bind(device)
        .bind(target)
        .bind(chrono::Utc::now().timestamp_millis() + 30_000)
        .execute(&mut *db)
        .await?;
    Ok(json_response(
        StatusCode::CREATED,
        json!({"ticket":raw,"expires_at":expiry}),
    ))
}

pub async fn consume_ticket(raw: &str, target: &str) -> Result<(String, bool)> {
    let reject = || {
        Error::new(
            StatusCode::UNAUTHORIZED,
            "invalid_ticket",
            "A fresh stream ticket is required",
        )
    };
    if raw.len() != 64 {
        return Err(reject());
    }
    let mut db = store::connection().await?;
    sqlx::query_as(
        "DELETE FROM stream_tickets WHERE hash = ? AND target = ? AND expires_at > ?
        AND device_id IN (SELECT id FROM devices WHERE revoked_at IS NULL)
        RETURNING device_id, (SELECT terminal FROM devices WHERE id = device_id)",
    )
    .bind(hash(raw))
    .bind(target)
    .bind(chrono::Utc::now().timestamp_millis())
    .fetch_optional(&mut *db)
    .await?
    .ok_or_else(reject)
}
