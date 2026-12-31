//! The node itself: health, counts, doctor, and its terminal switch.

use std::sync::atomic::{AtomicBool, Ordering};

use axum::http::StatusCode;
use domain::stopping::{Agreed, Running, may_stop};
use infrastructure::across;
use laravel::db::sqlx::Connection;
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::{Error, Result, body, json_response, snapshot};
use crate::{Daemon, hub, security, spaces, store};

pub fn public_routes(route: &mut Router) {
    route.get("/health", health);
    route.post("/node/stop", stop);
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
    let id = across::node_id(&mut tx).await?;
    let ready = across::engines_ready(&mut tx).await?;
    let spaces = across::count(&mut tx, "space").await?;
    let agents = across::count(&mut tx, "agent").await?;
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
    let remote = config.kind.as_deref() == Some("remote");
    domain::security::may_set_terminal(enabled, remote, terminal)?;
    let mut next = config.clone();
    next.terminal.enabled = enabled;
    crate::node::save_config(&next)?;
    let data = apply_terminal_setting(&daemon, &mut config, enabled).await?;
    Ok(json_response(StatusCode::OK, data))
}

/// Goes off also when the caller hangs up and the request is dropped halfway.
struct Asked<'a>(&'a AtomicBool);

impl<'a> Asked<'a> {
    fn on(flag: &'a AtomicBool) -> Self {
        flag.store(true, Ordering::Release);
        Self(flag)
    }
}

impl Drop for Asked<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// For the app on this machine, which proves itself with `local.token`, and for devices that may use terminals.
async fn stop(
    daemon: Inject<Daemon>,
    cases: Inject<security::Cases>,
    req: Request,
) -> Result<Response> {
    let input = body(&req)?;
    if let Some(token) = input["local_token"].as_str() {
        api::security::check_same_machine(&req)?;
        cases.is_on_this_machine(token)?;
    } else {
        security::auth(req.headers()).await?.may_change_devices()?;
    }
    let ids = input["may_end"].as_array().into_iter().flatten();
    let agreed = Agreed {
        ids: ids.filter_map(Value::as_str).map(str::to_owned).collect(),
        terminals: input["end_terminals"] == true,
    };
    // For a server that comes back: terminals that live in a host go on.
    let keep = input["keep_terminals"] == true;
    // The owner has to be asked about these too.
    if !keep && daemon.terminals.host_is_silent().await {
        // The retries would queue before this one, and the app does not wait that long.
        let _asked = Asked::on(&daemon.asked_to_stop);
        spaces::take_over().await;
    }
    // Opening a terminal holds the settings too, so none opens between the look and the stop.
    let _settings = daemon.settings.lock().await;
    let mut running = Running::default();
    let allowed = daemon.turns.close(keep, |turns| {
        running = Running {
            turns,
            // A server that comes back drives them again.
            goals: if keep { vec![] } else { daemon.drivers.ids() },
            terminals: if keep {
                daemon.terminals.ids_without_host()
            } else {
                daemon.terminals.ids()
            },
        };
        may_stop(&running, &agreed)
    });
    if let Err(error) = allowed {
        let (status, code) = api::error::status(error.kind);
        let ids: Vec<_> = running.ids().collect();
        let extra = json!({"running":{"turns":running.turns.len(),"goals":running.goals.len(),
            "terminals":running.terminals.len(),"ids":ids}});
        return Ok(api::error::problem(
            status,
            code,
            &error.detail,
            Some(extra),
        ));
    }
    daemon.keep_terminals.store(keep, Ordering::Release);
    daemon.shutting_down.store(true, Ordering::Release);
    daemon.stop.notify_one();
    Ok(json_response(
        StatusCode::ACCEPTED,
        json!({"status":"stopping"}),
    ))
}

pub async fn apply_terminal_setting(
    daemon: &Daemon,
    config: &mut crate::node::Config,
    enabled: bool,
) -> Result<Value> {
    config.terminal.enabled = enabled;
    if !enabled {
        spaces::record_closed(daemon.terminals.revoke(None, 4010)).await?;
    }
    let data = json!({"terminal":config.terminal});
    let mut db = store::connection().await?;
    hub::emit(&mut db, "node", "node.settings_changed", &data).await?;
    hub::notify(daemon);
    Ok(data)
}
