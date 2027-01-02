//! The engines of this machine, as the use cases see them.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use application::engines::ports::{Active, Programs};
use domain::engines::{Engine, Failure, PollResult, Recipe, Status, recipe};
use domain::{Error, Kind, Result};
use serde_json::json;

use super::acp;
use super::install::{engines_dir, install, resolve};
use super::keys::{self, ApiKeys, KeyStoreError, VerifyError};
use super::session::{Session, SignIns};
use super::sign_in::{has_gui, status_with_keys};
use super::usage::poll_engine;
use crate::db::internal;

const KEY_TIMEOUT: Duration = Duration::from_secs(30);

pub struct EnginePrograms {
    /// The data folder of Studio.
    pub data: PathBuf,
    pub keys: Arc<ApiKeys>,
    pub sign_ins: Arc<SignIns>,
}

pub fn is_installed(engine: &Engine) -> bool {
    resolve(&engine.command).is_some()
}

fn locked(error: KeyStoreError) -> Error {
    Error::new(Kind::KeychainUnavailable, error.to_string())
}

/// A session error that is not an auth request leaves the engine ready but unverified,
/// so one odd provider reply never blocks prepare (Pi was ready without this probe).
fn login_needed(key: &str, probe: anyhow::Result<()>) -> bool {
    match probe {
        Ok(()) => false,
        Err(err) if err.is::<acp::AuthRequired>() => true,
        Err(err) => {
            let detail = super::redact::redact_secrets(&format!("{err:#}"));
            eprintln!("prepare {key}: provider readiness unverified: {detail}");
            false
        }
    }
}

async fn signed_out(keys: Option<&ApiKeys>, engine: &Engine) -> bool {
    match recipe(&engine.key) {
        Some(recipe) => status_with_keys(keys, engine, &recipe).await == Status::Out,
        None => false,
    }
}

impl Programs for EnginePrograms {
    type SignIn = Session;

    fn is_installed(&self, engine: &Engine) -> bool {
        is_installed(engine)
    }

    async fn install_if_missing(&self, engine: &Engine) -> std::result::Result<(), Failure> {
        if is_installed(engine) {
            return Ok(());
        }
        let own = || self.data.join("engines");
        install(engine, &engines_dir().map_or_else(own, Into::into)).await
    }

    async fn needs_sign_in(&self, engine: &Engine) -> std::result::Result<bool, Failure> {
        fn failed(error: impl std::fmt::Display) -> Failure {
            Failure("initialize_failed", format!("{error:#}"))
        }
        let auth = self.keys.engine_auth(&engine.key).map_err(failed)?;
        let cwd = tempfile::tempdir_in(&self.data)
            .map_err(|error| Failure("install_failed", error.to_string()))?;
        let mut peer =
            acp::Peer::spawn_with_auth(engine, cwd.path(), true, auth.as_ref()).map_err(failed)?;
        peer.initialize(cwd.path(), true).await.map_err(failed)?;
        peer.authenticate(auth.as_ref()).await.map_err(failed)?;
        if engine.key == "pi" || recipe(&engine.key).is_some_and(|r| r.uses_acp_status()) {
            let probe = peer
                .session(engine, cwd.path(), true, json!([]), &[], None)
                .await;
            return Ok(login_needed(&engine.key, probe));
        }
        Ok(signed_out(Some(&self.keys), engine).await)
    }

    async fn poll(&self, engines: &[Engine]) -> Vec<(String, PollResult)> {
        let asked = engines
            .iter()
            .map(|engine| async move { (engine.id(), poll_engine(engine).await) });
        futures_util::future::join_all(asked).await
    }

    async fn status(&self, engine: &Engine, recipe: &Recipe, with_key: bool) -> Status {
        status_with_keys(with_key.then_some(&self.keys), engine, recipe).await
    }

    fn has_screen(&self) -> bool {
        has_gui()
    }

    async fn sign_in(
        &self,
        engine: &Engine,
        recipe: &Recipe,
        browser: bool,
        force: bool,
    ) -> Result<Session> {
        self.sign_ins.start(engine, recipe, browser, force).await
    }

    fn active(&self, engine_id: &str) -> Option<Active> {
        self.sign_ins.active(engine_id)
    }

    async fn submit(&self, engine_id: &str, code: &str) -> Result<&'static str> {
        self.sign_ins.submit(engine_id, code).await
    }

    async fn cancel(&self, engine_id: &str) {
        self.sign_ins.cancel(engine_id).await;
    }

    fn takes_key(&self, engine: &Engine) -> bool {
        keys::supported(&engine.key)
    }

    fn has_key(&self, engine: &Engine) -> bool {
        self.keys.has(&engine.key).unwrap_or(false)
    }

    async fn check_key(&self, engine: &Engine, key: &str) -> Result<()> {
        self.keys
            .verify(&engine.key, key)
            .await
            .map_err(|refused| match refused {
                VerifyError::Rejected => Error::new(
                    Kind::KeyRejected,
                    "The API key was rejected. Check the key and try again.",
                ),
                VerifyError::ManagementKey => Error::new(
                    Kind::KeyRejected,
                    "This is an OpenRouter management key, which cannot chat. Use a normal API key.",
                ),
                VerifyError::Network => Error::new(
                    Kind::Network,
                    "Could not verify the API key right now. Check your connection and try again.",
                ),
                VerifyError::Unsupported => Error::new(
                    Kind::EngineUnsupported,
                    "API key sign-in is not available for this engine.",
                ),
            })?;
        let auth = ApiKeys::auth_for_candidate(&engine.key, key);
        let cwd = tempfile::tempdir_in(&self.data).map_err(internal)?;
        let probe = acp::probe_with_auth(engine, cwd.path(), &[], auth.as_ref());
        let failed = |detail: &str| Error::new(Kind::Engine, detail);
        tokio::time::timeout(KEY_TIMEOUT, probe)
            .await
            .map_err(|_| failed("The engine did not start with this API key in time."))?
            .map_err(|_| failed("The engine could not start with this API key."))?;
        Ok(())
    }

    fn save_key(&self, engine: &Engine, key: &str) -> Result<()> {
        self.keys.set(&engine.key, key).map_err(locked)
    }

    fn delete_key(&self, engine: &Engine) -> Result<()> {
        self.keys.delete(&engine.key).map_err(locked)
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use std::path::Path;

    use domain::engines::presets;

    use super::*;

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
        let _env = super::super::ENV.lock().await;
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("bin");
        exe(&bin, "codex", "exit $CODE");
        let engine = presets().into_iter().find(|e| e.key == "codex").unwrap();
        let old = std::env::var_os("PATH").unwrap_or_default();
        let path =
            std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&old))).unwrap();
        // SAFETY: ENV keeps other tests away from PATH, and the end of this one restores it.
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
