//! The node itself: health, counts, doctor, and its terminal switch.

use axum::http::StatusCode;
use domain::security::may_use_terminals;
use laravel::db::sqlx::{self, Connection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::{Error, Result, body, json_response, snapshot};
use crate::{Daemon, hub, security, store, term};

pub fn public_routes(route: &mut Router) {
    route.get("/health", health);
}

pub fn routes(route: &mut Router) {
    route.get("/node", node);
    route.get("/node/doctor", doctor);
    route.get("/node/settings", settings);
    route.patch("/node/settings", update_settings);
}

async fn health() -> Json<Value> {
    Json(json!({"status":"ok","version":env!("CARGO_PKG_VERSION")}))
}

async fn node(daemon: Inject<Daemon>, _req: Request) -> Result<Response> {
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

async fn settings(daemon: Inject<Daemon>, _req: Request) -> Result<Response> {
    let config = daemon.settings.lock().await;
    Ok(snapshot(
        json!({"terminal":config.terminal}),
        store::head(&mut *store::connection().await?).await?,
        None,
    ))
}

async fn update_settings(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    let mut config = daemon.settings.lock().await;
    let terminal = security::auth(req.headers()).await?.terminal;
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
        may_use_terminals(true, terminal)?;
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
