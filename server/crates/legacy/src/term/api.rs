use std::path::Path;

use domain::security::may_use_terminals;
use laravel::http::Response;
use laravel::prelude::{Inject, Params, Request, Router};

use super::*;
use crate::{
    http::{body, json_response, query, required},
    node, security,
    store::field,
};

pub fn routes(route: &mut Router) {
    route.get("/terminals", list);
    route.post("/terminals", open);
    route.get("/terminals/{id}", detail);
    route.patch("/terminals/{id}", rename);
    route.delete("/terminals/{id}", close);
    route.post("/terminals/{id}/resize", resize);
}

/// The socket carries no header; its single-use ticket is the proof.
pub fn public_routes(route: &mut Router) {
    route.get("/terminals/{id}/stream", stream::upgrade);
}

async fn authorized<'a>(
    daemon: &'a Daemon,
    req: &Request,
) -> Result<tokio::sync::MutexGuard<'a, node::Config>> {
    let settings = daemon.settings.lock().await;
    let device = security::auth(req.headers()).await?;
    may_use_terminals(settings.terminal.enabled, device.terminal)?;
    Ok(settings)
}

async fn open(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    let paths = daemon.terminal_paths.lock().await;
    let settings = daemon.settings.lock().await;
    let device = security::auth(req.headers()).await?;
    if daemon
        .shutting_down
        .load(std::sync::atomic::Ordering::Acquire)
    {
        return Err(Error::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "shutting_down",
            "The node is shutting down",
        ));
    }
    if let Err(error) = may_use_terminals(settings.terminal.enabled, device.terminal) {
        let mut db = store::connection().await?;
        let detail = json!({"detail":error.detail});
        store::record_activity(
            &mut db,
            "",
            "you",
            "terminal.open_denied",
            "terminal",
            "",
            Some(&detail),
        )
        .await?;
        return Err(error.into());
    }
    let owner = device.id;
    let data = body(&req)?;
    let size = Size::parse(&data)?;
    let mut db = store::connection().await?;
    let (worktree_id, source_id, target, space_id) =
        match (!data["worktree_id"].is_null(), !data["source_id"].is_null()) {
            (true, false) => {
                let id = required(&data, "worktree_id", 128)?;
                let (tree, _) = store::get(&mut db, "worktree", id).await?;
                if tree["state"] != "active" {
                    return Err(Error::conflict("The worktree is no longer available"));
                }
                let (source, _) = store::get(&mut db, "source", field(&tree, "source_id")).await?;
                (
                    Some(id.to_owned()),
                    None,
                    tree,
                    field(&source, "space_id").to_owned(),
                )
            }
            (false, true) => {
                let id = required(&data, "source_id", 128)?;
                let (source, _) = store::get(&mut db, "source", id).await?;
                if !matches!(field(&source, "kind"), "repo" | "folder") {
                    return Err(Error::new(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "outside_space",
                        "Choose a local repository or folder",
                    ));
                }
                let space_id = field(&source, "space_id").to_owned();
                (None, Some(id.to_owned()), source, space_id)
            }
            _ => {
                return Err(Error::invalid(
                    "Choose exactly one worktree_id or source_id",
                ));
            }
        };
    let unavailable = || {
        Error::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "outside_space",
            "The terminal directory is no longer available",
        )
    };
    let path = Path::new(field(&target, "path"));
    let cwd = path.canonicalize().map_err(|_| unavailable())?;
    let expected = match worktree_id.as_deref() {
        Some(id) if target["external"] != true => daemon
            .config
            .data
            .canonicalize()?
            .join("worktrees")
            .join(id),
        _ => path.to_owned(),
    };
    if !path.is_absolute() || cwd != expected || !cwd.is_dir() {
        return Err(unavailable());
    }
    let occupied = {
        let registry = daemon.terminals.0.lock().unwrap();
        registry.running.len() + registry.closing.len()
    };
    if occupied >= MAX_RUNNING {
        return Err(Error::new(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            "Close a terminal before opening another",
        ));
    }
    let shell = std::env::var_os("SHELL")
        .filter(|s| Path::new(s).is_absolute())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/bin/sh"));
    let title = if data["title"].is_null() {
        shell
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    } else {
        required(&data, "title", 128)?.to_owned()
    };
    let terminal = Terminal {
        id: store::id("trm"),
        space_id,
        worktree_id,
        source_id,
        cwd,
        shell,
        title,
        size,
        state: "running",
        exit_code: None,
        created_at: store::now(),
    };
    let (pty, child) = pty::Pty::spawn(&terminal.shell, &terminal.cwd, &terminal.id, size)?;
    let session = Arc::new(Session {
        owner,
        terminal: Mutex::new(terminal.clone()),
        pty,
        output: Mutex::new(Output {
            bytes: VecDeque::new(),
            end: 0,
        }),
        updated: watch::channel(()).0,
        ended: watch::channel(None).0,
        devices: Mutex::default(),
        stopping: Mutex::default(),
    });
    let payload = json!(terminal);
    if let Err(error) = hub::emit(
        &mut db,
        &format!("space:{}", terminal.space_id),
        "terminal.created",
        &payload,
    )
    .await
    {
        session.close(1000);
        drop(settings);
        drop(paths);
        laravel::task::spawn(monitor(daemon.into(), terminal, session, child));
        return Err(error);
    }
    daemon
        .terminals
        .0
        .lock()
        .unwrap()
        .running
        .insert(terminal.id.clone(), session.clone());
    hub::notify(&daemon);
    drop(settings);
    drop(paths);
    laravel::task::spawn(monitor(daemon.into(), terminal, session, child));
    Ok(json_response(StatusCode::CREATED, payload))
}

async fn list(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    let _settings = authorized(&daemon, &req).await?;
    let space = query(&req, "space_id");
    let worktree = query(&req, "worktree_id");
    let mut registry = daemon.terminals.0.lock().unwrap();
    registry.prune();
    let mut items = registry
        .running
        .values()
        .map(|s| s.terminal.lock().unwrap().clone())
        .chain(registry.exited.iter().map(|(_, t)| t.clone()))
        .filter(|t| {
            space.as_ref().is_none_or(|id| t.space_id == *id)
                && worktree
                    .as_ref()
                    .is_none_or(|id| t.worktree_id.as_ref() == Some(id))
        })
        .collect::<Vec<_>>();
    items.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(json_response(StatusCode::OK, json!({"items":items})))
}

async fn detail(
    Params(id): Params<String>,
    daemon: Inject<Daemon>,
    req: Request,
) -> Result<Response> {
    let _settings = authorized(&daemon, &req).await?;
    let entry = daemon.terminals.0.lock().unwrap().detail(&id, None)?;
    Ok(json_response(StatusCode::OK, json!(entry)))
}

async fn rename(
    Params(id): Params<String>,
    daemon: Inject<Daemon>,
    req: Request,
) -> Result<Response> {
    let _settings = authorized(&daemon, &req).await?;
    let data = body(&req)?;
    let entry = daemon
        .terminals
        .0
        .lock()
        .unwrap()
        .detail(&id, Some(required(&data, "title", 128)?))?;
    Ok(json_response(StatusCode::OK, json!(entry)))
}

async fn resize(
    Params(id): Params<String>,
    daemon: Inject<Daemon>,
    req: Request,
) -> Result<Response> {
    let _settings = authorized(&daemon, &req).await?;
    let size = Size::parse(&body(&req)?)?;
    daemon.terminals.0.lock().unwrap().live(&id)?.resize(size)?;
    Ok(json_response(StatusCode::NO_CONTENT, Value::Null))
}

async fn close(
    Params(id): Params<String>,
    daemon: Inject<Daemon>,
    req: Request,
) -> Result<Response> {
    let _settings = authorized(&daemon, &req).await?;
    let (terminal, was_running) = daemon.terminals.0.lock().unwrap().close(&id, 1000)?;
    if was_running {
        record_closed(&daemon, vec![(terminal.space_id, id)]).await?;
    }
    Ok(json_response(StatusCode::NO_CONTENT, Value::Null))
}
