//! Preparing an engine for its first use, in the background.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};

use domain::engines::recipe;
use infrastructure::engines::install::{Failure, engines_dir, install, resolve};
use infrastructure::engines::keys::ApiKeys;
use infrastructure::engines::sign_in::{Status, status_with_keys};
use laravel::db::sqlx::Connection;
use serde_json::json;

use crate::{
    Daemon,
    acp::{self, Engine},
    hub, store,
};

static RUNNING: Mutex<Option<HashSet<String>>> = Mutex::new(None);
static LAST: Mutex<Option<HashMap<String, serde_json::Value>>> = Mutex::new(None);

async fn needs_login(daemon: &Daemon, engine: &Engine, data: &Path) -> Result<bool, Failure> {
    let engine_auth = daemon
        .apikeys
        .engine_auth(&engine.key)
        .map_err(|e| Failure("initialize_failed", e.to_string()))?;
    let cwd = tempfile::tempdir_in(data).map_err(|e| Failure("install_failed", e.to_string()))?;
    let mut peer = acp::Peer::spawn_with_auth(engine, cwd.path(), true, engine_auth.as_ref())
        .map_err(|e| Failure("initialize_failed", format!("{e:#}")))?;
    peer.initialize(cwd.path(), true)
        .await
        .map_err(|e| Failure("initialize_failed", format!("{e:#}")))?;
    peer.authenticate(engine_auth.as_ref())
        .await
        .map_err(|e| Failure("initialize_failed", format!("{e:#}")))?;
    if engine.key == "pi" || recipe(&engine.key).is_some_and(|r| r.uses_acp_status()) {
        let probe = peer
            .session(engine, cwd.path(), true, json!([]), &[], None)
            .await;
        return Ok(login_needed(&engine.key, probe));
    }
    Ok(signed_out(Some(&daemon.apikeys), engine).await)
}

/// A session error that is not an auth request leaves the engine ready but unverified,
/// so one odd provider reply never blocks prepare (Pi was ready without this probe).
fn login_needed(key: &str, probe: anyhow::Result<()>) -> bool {
    match probe {
        Ok(()) => false,
        Err(err) if err.is::<acp::AuthRequired>() => true,
        Err(err) => {
            let detail = acp::redact_secrets(&format!("{err:#}"));
            eprintln!("prepare {key}: provider readiness unverified: {detail}");
            false
        }
    }
}

/// Latest `engine.prepare` payload since daemon start, so clients that missed the event can resync.
pub fn last(key: &str) -> Option<serde_json::Value> {
    LAST.lock().ok()?.as_ref()?.get(key).cloned()
}

fn remember(engine: &Engine, state: &str, cause: Option<&str>) {
    if let Ok(mut last) = LAST.lock() {
        last.get_or_insert_default()
            .insert(engine.key.clone(), json!({"state": state, "cause": cause}));
    }
}

async fn emit(daemon: &Daemon, engine: &Engine, state: &str, cause: Option<&str>) {
    remember(engine, state, cause);
    let result = async {
        let mut db = store::connection().await?;
        let mut tx = db.begin().await?;
        let data = json!({"engine_id": engine.id(), "state": state, "cause": cause});
        hub::emit(&mut tx, "node", "engine.prepare", &data).await?;
        tx.commit().await?;
        crate::http::Result::Ok(())
    }
    .await;
    if result.is_err() {
        eprintln!("engine.prepare event for {} was not stored", engine.key);
    }
    hub::notify(daemon);
}

struct Slot(String);

impl Slot {
    fn take(key: &str) -> Option<Self> {
        let mut running = RUNNING.lock().ok()?;
        running
            .get_or_insert_default()
            .insert(key.to_owned())
            .then(|| Self(key.to_owned()))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        if let Ok(mut running) = RUNNING.lock() {
            running.get_or_insert_default().remove(&self.0);
        }
    }
}

async fn signed_out(apikeys: Option<&ApiKeys>, engine: &Engine) -> bool {
    match recipe(&engine.key) {
        Some(recipe) => status_with_keys(apikeys, engine, &recipe).await == Status::Out,
        None => false,
    }
}

/// Resolve or install the engine, run ACP `initialize`, then check sign-in: no login flow and no tokens.
/// Returns false when a preparation for this engine is already running.
pub fn prepare(daemon: Arc<Daemon>, engine: Engine) -> bool {
    let Some(slot) = Slot::take(&engine.key) else {
        return false;
    };
    remember(&engine, "preparing", None);
    laravel::task::spawn(async move {
        let _slot = slot;
        emit(&daemon, &engine, "preparing", None).await;
        let dir =
            engines_dir().map_or_else(|| daemon.config.data.join("engines"), Path::to_path_buf);
        let run = async {
            if resolve(&engine.command).is_none() {
                install(&engine, &dir).await?;
            }
            needs_login(&daemon, &engine, &daemon.config.data).await
        }
        .await;
        match run {
            Ok(true) => emit(&daemon, &engine, "needs_login", None).await,
            Ok(false) => emit(&daemon, &engine, "ready", None).await,
            Err(Failure(code, detail)) => {
                eprintln!("prepare {} failed ({code}): {detail}", engine.key);
                emit(&daemon, &engine, "failed", Some(code)).await;
            }
        }
    });
    true
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    static ENV: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    fn exe(dir: &Path, name: &str, body: &str) {
        std::fs::create_dir_all(dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn a_non_auth_session_error_leaves_the_engine_ready() {
        assert!(!login_needed("pi", Ok(())));
        assert!(login_needed(
            "gemini",
            Err(acp::AuthRequired(String::new()).into())
        ));
        assert!(!login_needed(
            "kimi",
            Err(anyhow::anyhow!("provider replied 500"))
        ));
    }

    #[tokio::test]
    async fn signed_out_follows_the_login_cli_status() {
        let _env = ENV.lock().await;
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("bin");
        exe(&bin, "codex", "exit $CODE");
        let engine = acp::presets()
            .into_iter()
            .find(|e| e.key == "codex")
            .unwrap();
        let old = std::env::var_os("PATH").unwrap_or_default();
        let path =
            std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&old))).unwrap();
        // SAFETY: only this test touches PATH and CODE concurrently with the npm test below, which restores it.
        unsafe { std::env::set_var("PATH", path) };
        unsafe { std::env::set_var("CODE", "1") };
        assert!(signed_out(None, &engine).await);
        unsafe { std::env::set_var("CODE", "0") };
        assert!(!signed_out(None, &engine).await);
        unsafe { std::env::set_var("CODE", "7") };
        assert!(!signed_out(None, &engine).await);
        unsafe { std::env::set_var("PATH", old) };
    }
}
