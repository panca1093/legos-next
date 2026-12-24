use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use axum::http::{HeaderMap, StatusCode};
use laravel::db::sqlx::{self, Connection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::device::{as_device, auth, hash, token};
use super::{Error, Result, body, json_response, required};
use crate::{Daemon, hub, store};

const MAX_PENDING_PER_IP: i64 = 5;
const MAX_PENDING: i64 = 50;
const MAX_TRACKED_IPS: usize = 1024;
const TTL_SECONDS: i64 = 300;

pub static ATTEMPTS: LazyLock<Mutex<HashMap<IpAddr, (Instant, u8)>>> =
    LazyLock::new(Default::default);

fn rate_limited(message: &'static str) -> Error {
    Error::new(StatusCode::TOO_MANY_REQUESTS, "rate_limited", message)
}

fn check_rate(ip: IpAddr) -> Result<()> {
    let mut map = ATTEMPTS.lock().map_err(|_| Error::internal())?;
    let minute = Duration::from_secs(60);
    if map.len() >= MAX_TRACKED_IPS {
        map.retain(|_, (at, _)| at.elapsed() < minute);
    }
    if map.len() >= MAX_TRACKED_IPS && !map.contains_key(&ip) {
        return Err(rate_limited("Try again in one minute"));
    }
    let entry = map.entry(ip).or_insert((Instant::now(), 0));
    if entry.0.elapsed() >= minute {
        *entry = (Instant::now(), 0);
    }
    if entry.1 >= 10 {
        return Err(rate_limited("Try again in one minute"));
    }
    entry.1 += 1;
    Ok(())
}

// An approved request nobody collected within its TTL loses its token and its device.
async fn expire_approved(tx: &mut sqlx::SqliteConnection) -> Result<()> {
    let now = store::now();
    sqlx::query(
        "UPDATE devices SET revoked_at = ? WHERE revoked_at IS NULL AND id IN
         (SELECT device_id FROM pair_requests WHERE state = 'approved' AND expires_at <= ?)",
    )
    .bind(&now)
    .bind(&now)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE pair_requests SET state = 'expired', token = NULL WHERE state = 'approved' AND expires_at <= ?",
    )
    .bind(&now)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

pub fn routes(route: &mut Router) {
    route.post("/pair-requests", create);
    route.get("/pair-requests", list);
    route.get("/pair-requests/{request_id}", poll);
    route.post("/pair-requests/{request_id}/approve", approve);
    route.post("/pair-requests/{request_id}/deny", deny);
}

type PollRow = (String, String, Option<String>, Option<String>, String);

type Row = (String, String, String, String, String, String);

fn as_request((id, device_name, platform, code, requested_at, expires_at): Row) -> Value {
    json!({"id":id,"device_name":device_name,"platform":platform,"code":code,
        "requested_at":requested_at,"expires_at":expires_at})
}

fn not_found() -> Error {
    Error::not_found()
}

async fn terminal_caller(headers: &HeaderMap) -> Result<()> {
    if auth(headers).await?.1 {
        return Ok(());
    }
    Err(Error::new(
        StatusCode::FORBIDDEN,
        "forbidden",
        "Only a device with terminal permission may handle pairing requests",
    ))
}

async fn create(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    let data = body(&req)?;
    let name = required(&data, "device_name", 64)?;
    let platform = required(&data, "platform", 16)?;
    if !matches!(platform, "macos" | "windows" | "android" | "ios" | "cli") {
        return Err(Error::invalid("Unknown device platform"));
    }
    let peer = req.ip();
    check_rate(peer)?;
    let mut bytes = [0_u8; 4];
    getrandom::fill(&mut bytes).map_err(|_| Error::internal())?;
    let code = format!("{:04}", u32::from_le_bytes(bytes) % 10_000);
    let secret = token()?;
    let (id, now, expires) = (store::id("prq"), store::now(), store::time(TTL_SECONDS));
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    expire_approved(&mut tx).await?;
    sqlx::query("DELETE FROM pair_requests WHERE expires_at < ?")
        .bind(store::time(-3600))
        .execute(&mut *tx)
        .await?;
    let (pending, mine): (i64, i64) = sqlx::query_as(
        "SELECT count(*), coalesce(sum(peer_ip = ?), 0) FROM pair_requests WHERE state = 'pending' AND expires_at > ?",
    )
    .bind(peer.to_string())
    .bind(&now)
    .fetch_one(&mut *tx)
    .await?;
    if pending >= MAX_PENDING || mine >= MAX_PENDING_PER_IP {
        return Err(rate_limited("Too many pending pairing requests"));
    }
    sqlx::query(
        "INSERT INTO pair_requests(id,secret_hash,device_name,platform,code,requested_at,expires_at,state,peer_ip)
         VALUES (?,?,?,?,?,?,?,'pending',?)",
    )
    .bind(&id)
    .bind(hash(&secret))
    .bind(name)
    .bind(platform)
    .bind(&code)
    .bind(&now)
    .bind(&expires)
    .bind(peer.to_string())
    .execute(&mut *tx)
    .await?;
    let event = as_request((
        id.clone(),
        name.into(),
        platform.into(),
        code.clone(),
        now,
        expires.clone(),
    ));
    hub::emit(&mut tx, "node", "pair_request.created", &event).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(json_response(
        StatusCode::CREATED,
        json!({"id":id,"secret":secret,"code":code,"expires_at":expires}),
    ))
}

async fn list(req: Request) -> Result<Response> {
    terminal_caller(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    expire_approved(&mut tx).await?;
    let seq = store::head(&mut tx).await?;
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id,device_name,platform,code,requested_at,expires_at FROM pair_requests WHERE state = 'pending' AND expires_at > ? ORDER BY id",
    )
    .bind(store::now())
    .fetch_all(&mut *tx)
    .await?;
    Ok(super::snapshot(
        store::items(rows.into_iter().map(as_request).collect()),
        seq,
        None,
    ))
}

async fn poll(Params(id): Params<String>, req: Request) -> Result<Response> {
    let given = hash(
        req.headers()
            .get("x-pair-secret")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default(),
    );
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    expire_approved(&mut tx).await?;
    let row: Option<PollRow> = sqlx::query_as(
        "SELECT secret_hash,state,token,device_id,expires_at FROM pair_requests WHERE id = ?",
    )
    .bind(&id)
    .fetch_optional(&mut *tx)
    .await?;
    let (secret_hash, state, token, device_id, expires_at) = row.ok_or_else(not_found)?;
    let equal = secret_hash.len() == given.len()
        && secret_hash
            .bytes()
            .zip(given.bytes())
            .fold(0, |acc, (a, b)| acc | (a ^ b))
            == 0;
    if !equal {
        return Err(not_found());
    }
    let out = match state.as_str() {
        "pending" if expires_at <= store::now() => json!({"state":"expired"}),
        "approved" => {
            let device: (String, String, String, bool, Option<String>, Option<String>) =
                sqlx::query_as(
                    "SELECT id,name,platform,terminal,last_seen_at,revoked_at FROM devices WHERE id = ?",
                )
                .bind(device_id)
                .fetch_one(&mut *tx)
                .await?;
            sqlx::query("UPDATE pair_requests SET state = 'consumed', token = NULL WHERE id = ?")
                .bind(&id)
                .execute(&mut *tx)
                .await?;
            let (id, name, platform, terminal, seen, revoked) = device;
            json!({"state":"approved","token":token,"device":as_device(id,name,platform,terminal,seen,revoked)})
        }
        other => json!({"state":other}),
    };
    tx.commit().await?;
    Ok(json_response(StatusCode::OK, out))
}

async fn approve(
    Params(id): Params<String>,
    daemon: Inject<Daemon>,
    req: Request,
) -> Result<Response> {
    terminal_caller(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (name, platform, state, expires_at): (String, String, String, String) = sqlx::query_as(
        "SELECT device_name,platform,state,expires_at FROM pair_requests WHERE id = ?",
    )
    .bind(&id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(not_found)?;
    if state != "pending" || expires_at <= store::now() {
        return Err(Error::conflict("Pairing request is no longer pending"));
    }
    let (device_id, raw) = (store::id("dev"), token()?);
    sqlx::query(
        "INSERT INTO devices(id,hash,name,platform,terminal,last_seen_at) VALUES (?,?,?,?,0,?)",
    )
    .bind(&device_id)
    .bind(hash(&raw))
    .bind(&name)
    .bind(&platform)
    .bind(store::now())
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE pair_requests SET state = 'approved', token = ?, device_id = ? WHERE id = ?",
    )
    .bind(&raw)
    .bind(&device_id)
    .bind(&id)
    .execute(&mut *tx)
    .await?;
    hub::emit(
        &mut tx,
        "node",
        "pair_request.resolved",
        &json!({"id":id,"state":"approved"}),
    )
    .await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(json_response(StatusCode::NO_CONTENT, Value::Null))
}

async fn deny(
    Params(id): Params<String>,
    daemon: Inject<Daemon>,
    req: Request,
) -> Result<Response> {
    terminal_caller(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let changed = sqlx::query(
        "UPDATE pair_requests SET state = 'denied' WHERE id = ? AND state = 'pending' AND expires_at > ?",
    )
    .bind(&id)
    .bind(store::now())
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if changed == 0 {
        return Err(not_found());
    }
    hub::emit(
        &mut tx,
        "node",
        "pair_request.resolved",
        &json!({"id":id,"state":"denied"}),
    )
    .await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(json_response(StatusCode::NO_CONTENT, Value::Null))
}
