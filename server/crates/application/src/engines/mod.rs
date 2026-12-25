//! Making engines usable: preparing them, signing in, API keys, and how much of a plan is used.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use domain::engines::{
    Engine, Event, Failure, Outcome, Prepared, Probe, SignInStep, Status, UsageItem, outcome,
    recipe,
};
use domain::{Error, Kind, Result};

pub mod ports;
/// The page and code of a running sign-in go only to its `waiting` event, and are never stored.
pub fn waiting_engine(event: &serde_json::Value) -> Option<&str> {
    event["engine_id"]
        .as_str()
        .filter(|_| event["state"] == "waiting")
}

/// Adds the page and code of a running sign-in to the event.
pub fn show_page(event: &mut serde_json::Value, url: serde_json::Value, code: serde_json::Value) {
    event["url"] = url;
    event["code"] = code;
}

#[cfg(test)]
mod tests;
mod usage;

pub use usage::Usage;

use ports::{Active, Adapters, Node, Probes, Programs, SignIn};

use crate::ports::{Changes, Database, Events, Moment, Transaction};

pub struct Engines<A: Adapters> {
    pub db: A::Db,
    pub programs: A::Programs,
    pub node: A::Node,
    pub usage: Usage,
    pub preparing: Preparing,
}

/// Which engines are being prepared, and how the last time ended.
#[derive(Default)]
pub struct Preparing {
    running: Arc<Mutex<HashSet<String>>>,
    last: Mutex<HashMap<String, Prepared>>,
}

/// The right to prepare one engine. Dropped, also after a panic, somebody else may.
pub struct Slot {
    engine: Engine,
    running: Arc<Mutex<HashSet<String>>>,
}

impl Drop for Slot {
    fn drop(&mut self) {
        if let Ok(mut running) = self.running.lock() {
            running.remove(&self.engine.key);
        }
    }
}

/// An engine as the owner sees it.
pub struct Seen {
    pub engine: Engine,
    pub installed: bool,
    pub probe: Probe,
    pub prepared: Option<Prepared>,
}

/// Where a request about sign-in comes from.
#[derive(Clone, Copy)]
pub struct Caller {
    /// From this machine, without a proxy between.
    pub same_machine: bool,
    /// From the desktop app.
    pub desktop: bool,
}

/// How to sign in.
#[derive(Clone, Copy, Default)]
pub struct How {
    /// Also when signed in already, to change the account.
    pub force: bool,
    /// With a code, even where a browser could open.
    pub manual: bool,
}

pub struct SignInView {
    pub state: &'static str,
    pub status: Status,
    pub active: Option<Active>,
    pub takes_key: bool,
    pub has_key: bool,
}

pub enum Started<S> {
    Already(SignInView),
    Running(Engine, S),
}

fn unsupported(detail: &str) -> Error {
    Error::new(Kind::EngineUnsupported, detail)
}

impl<A: Adapters> Engines<A> {
    pub fn engine(&self, id: &str) -> Result<&Engine> {
        let engines = self.node.engines().iter();
        let mut found = engines.filter(|engine| engine.id() == id);
        found.next().ok_or_else(Error::not_found)
    }

    fn seen(&self, engine: &Engine, probe: Probe) -> Seen {
        let last = self.preparing.last.lock().ok();
        Seen {
            installed: self.programs.is_installed(engine),
            prepared: last.and_then(|last| last.get(&engine.key).copied()),
            engine: engine.clone(),
            probe,
        }
    }

    pub async fn all(&self) -> Result<(Vec<Seen>, i64)> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        let mut seen = vec![];
        for engine in self.node.engines() {
            seen.push(self.seen(engine, tx.probe(engine).await?.0));
        }
        Ok((seen, head))
    }

    /// An engine, the version of its last test, and the newest event.
    pub async fn one(&self, id: &str) -> Result<(Seen, i64, i64)> {
        let engine = self.engine(id)?;
        let mut tx = self.db.read().await?;
        let (probe, version) = tx.probe(engine).await?;
        Ok((self.seen(engine, probe), version, tx.head().await?))
    }

    async fn tell(&self, event: Event) {
        let stored = async {
            let mut tx = self.db.begin().await?;
            tx.publish(&event).await?;
            tx.commit().await
        };
        if stored.await.is_err() {
            eprintln!("an engine event was not stored");
        }
        self.node.notify();
    }

    fn remember(&self, engine: &Engine, state: &'static str, cause: Option<&'static str>) -> Event {
        let prepared = Prepared { state, cause };
        if let Ok(mut last) = self.preparing.last.lock() {
            last.insert(engine.key.clone(), prepared);
        }
        let engine_id = engine.id();
        Event::Prepare {
            engine_id,
            prepared,
        }
    }

    /// `None` when this engine is being prepared already.
    pub fn start_preparing(&self, id: &str) -> Result<Option<Slot>> {
        let engine = self.engine(id)?.clone();
        let running = self.preparing.running.clone();
        let mut keys = running.lock().map_err(|_| Error::internal())?;
        if !keys.insert(engine.key.clone()) {
            return Ok(None);
        }
        drop(keys);
        self.remember(&engine, "preparing", None);
        Ok(Some(Slot { engine, running }))
    }

    /// Installs the engine if it is missing, starts it once, and checks the sign-in.
    pub async fn prepare(&self, slot: Slot) {
        let engine = &slot.engine;
        self.tell(self.remember(engine, "preparing", None)).await;
        let run = async {
            self.programs.install_if_missing(engine).await?;
            self.programs.needs_sign_in(engine).await
        };
        let (state, cause) = match run.await {
            Ok(true) => ("needs_login", None),
            Ok(false) => ("ready", None),
            Err(Failure(cause, detail)) => {
                eprintln!("prepare {} failed ({cause}): {detail}", engine.key);
                ("failed", Some(cause))
            }
        };
        self.tell(self.remember(engine, state, cause)).await;
    }

    async fn ready(&self) -> Result<Vec<Engine>> {
        let mut tx = self.db.read().await?;
        let mut ready = vec![];
        for engine in self.node.engines() {
            if self.programs.is_installed(engine) && tx.probe(engine).await?.0.ok != Some(false) {
                ready.push(engine.clone());
            }
        }
        Ok(ready)
    }

    pub async fn usage(&self) -> Result<(Vec<UsageItem>, i64)> {
        let ready = self.ready().await?;
        let missing = self.usage.missing(&ready)?;
        if !missing.is_empty() {
            let polled = self.programs.poll(&missing).await;
            let now = self.db.read().await?.now();
            self.usage.fill(polled, &now)?;
        }
        self.usage.shown(&self.db, &ready).await
    }

    pub async fn poll_usage(&self) -> Result<Vec<UsageItem>> {
        let ready = self.ready().await?;
        let polled = self.programs.poll(&ready).await;
        if self.usage.update(&self.db, polled).await? {
            self.node.notify();
        }
        Ok(self.usage.shown(&self.db, &ready).await?.0)
    }

    pub async fn refresh_usage(&self) -> Result<Vec<UsageItem>> {
        self.usage.allow_refresh(Instant::now())?;
        self.poll_usage().await
    }

    fn takes_key(&self, engine: &Engine, caller: Caller) -> bool {
        self.is_local(caller) && self.programs.takes_key(engine)
    }

    fn is_local(&self, caller: Caller) -> bool {
        caller.same_machine && self.node.is_local()
    }

    /// `active_only` answers at once, without asking an engine.
    pub async fn sign_in_state(
        &self,
        id: &str,
        caller: Caller,
        active_only: bool,
    ) -> Result<SignInView> {
        let engine = self.engine(id)?;
        let takes_key = self.takes_key(engine, caller);
        let active = self.programs.active(id);
        if active.is_some() {
            return Ok(SignInView {
                state: "in_progress",
                status: Status::Out,
                active,
                takes_key,
                has_key: self.programs.has_key(engine),
            });
        }
        let status = match recipe(&engine.key) {
            Some(recipe) if !active_only => self.programs.status(engine, &recipe, true).await,
            _ => Status::Unknown,
        };
        Ok(SignInView {
            state: status.name(),
            active,
            takes_key,
            has_key: match status {
                Status::ApiKey => true,
                Status::Unknown => self.programs.has_key(engine),
                Status::In(_) | Status::Out => false,
            },
            status,
        })
    }

    /// `how` carries its own error, so that an engine without sign-in is reported first.
    pub async fn sign_in(
        &self,
        id: &str,
        caller: Caller,
        how: Result<How>,
    ) -> Result<Started<<A::Programs as Programs>::SignIn>> {
        let engine = self.engine(id)?;
        let recipe = recipe(&engine.key).ok_or_else(|| {
            unsupported("Sign-in through Studio is not available for this engine")
        })?;
        let How { force, manual } = how?;
        if !force {
            let status = self.programs.status(engine, &recipe, true).await;
            if status.is_in() {
                return Ok(Started::Already(SignInView {
                    state: status.name(),
                    active: None,
                    takes_key: self.takes_key(engine, caller),
                    has_key: status == Status::ApiKey,
                    status,
                }));
            }
            if status == Status::Unknown && recipe.native_browser() {
                let detail = "Could not check sign-in. Try again.";
                return Err(Error::new(Kind::Engine, detail));
            }
        }
        // A tool that opens the browser itself opens it here, so the person must be here.
        let here = !recipe.native_browser() || (self.is_local(caller) && !manual);
        let browser = self.programs.has_screen() && here;
        let running = self
            .programs
            .sign_in(engine, &recipe, browser, force)
            .await?;
        self.step(id, "starting", Some(running.kind())).await;
        Ok(Started::Running(engine.clone(), running))
    }

    async fn step(&self, id: &str, state: &'static str, kind: Option<&'static str>) {
        self.tell(Event::SignIn(SignInStep {
            engine_id: id.into(),
            state,
            kind,
            ..SignInStep::default()
        }))
        .await;
    }

    /// Sees a sign-in through to its end.
    pub async fn follow(&self, engine: Engine, mut running: <A::Programs as Programs>::SignIn) {
        let id = engine.id();
        let kind = Some(running.kind());
        while let Some(page) = running.next().await {
            self.step(&id, "waiting", kind).await;
            running.open(&page).await;
        }
        let ending = running.finish().await;
        let Some(recipe) = recipe(&engine.key) else {
            return;
        };
        let status = match ending {
            domain::engines::Ending::Exited { .. } => {
                self.programs.status(&engine, &recipe, false).await
            }
            _ => Status::Unknown,
        };
        let mut step = SignInStep {
            engine_id: id,
            kind,
            ..SignInStep::default()
        };
        match outcome(&recipe, ending, status) {
            Outcome::Verified(account) => {
                // The account counts from now on, so a stored key must not win over it.
                if self.programs.has_key(&engine) {
                    let _ = self.programs.delete_key(&engine);
                    self.node.restart_engines();
                }
                step.state = "signed_in";
                step.account = Some(account);
                step.auth_method = Some("account");
            }
            Outcome::Assumed => {
                step.state = "signed_in";
                step.auth_method = Some("account");
            }
            Outcome::Cancelled => step.state = "cancelled",
            Outcome::Failed(cause) => {
                step.state = "failed";
                step.cause = Some(cause);
            }
        }
        running.release();
        self.tell(Event::SignIn(step)).await;
    }

    pub async fn submit_code(&self, id: &str, code: Result<&str>) -> Result<()> {
        self.engine(id)?;
        let code = code?;
        if code.chars().any(char::is_control) {
            let detail = "code must not contain control characters";
            return Err(Error::new(Kind::Validation, detail));
        }
        let kind = self.programs.submit(id, code).await?;
        self.step(id, "finishing", Some(kind)).await;
        Ok(())
    }

    pub async fn cancel_sign_in(&self, id: &str) -> Result<()> {
        self.engine(id)?;
        self.programs.cancel(id).await;
        Ok(())
    }

    /// The engine, if this caller may manage its key.
    fn key_engine(&self, id: &str, caller: Caller) -> Result<&Engine> {
        let engine = self.engine(id)?;
        if !self.is_local(caller) || !caller.desktop {
            let detail = "API keys can only be managed from the local desktop app.";
            return Err(Error::new(Kind::Forbidden, detail));
        }
        if !self.programs.takes_key(engine) {
            let detail = "API key sign-in is not available for this engine.";
            return Err(unsupported(detail));
        }
        Ok(engine)
    }

    /// `key` carries its own error, so that a caller who may not do this learns that first.
    pub async fn save_key(
        &self,
        id: &str,
        caller: Caller,
        key: Result<&str>,
    ) -> Result<SignInView> {
        let engine = self.key_engine(id, caller)?;
        let key = key?;
        if key.chars().any(char::is_control) {
            let detail = "api_key must not contain control characters";
            return Err(Error::new(Kind::Validation, detail));
        }
        self.programs.check_key(engine, key).await?;
        // End a running account sign-in first: its end deletes the stored key.
        self.programs.cancel(id).await;
        self.programs.save_key(engine, key)?;
        self.node.restart_engines();
        self.tell(Event::SignIn(SignInStep {
            engine_id: id.into(),
            state: "signed_in",
            auth_method: Some("api_key"),
            ..SignInStep::default()
        }))
        .await;
        Ok(SignInView {
            state: Status::ApiKey.name(),
            status: Status::ApiKey,
            active: None,
            takes_key: true,
            has_key: true,
        })
    }

    pub async fn delete_key(&self, id: &str, caller: Caller) -> Result<SignInView> {
        let engine = self.key_engine(id, caller)?;
        self.programs.delete_key(engine)?;
        self.node.restart_engines();
        let status = match recipe(&engine.key) {
            Some(recipe) => self.programs.status(engine, &recipe, true).await,
            None => Status::Out,
        };
        Ok(SignInView {
            state: status.name(),
            status,
            active: None,
            takes_key: true,
            has_key: false,
        })
    }
}

#[cfg(test)]
mod waiting_tests {
    use super::*;

    #[test]
    fn only_a_waiting_sign_in_shows_its_page() {
        let of = |state: &str| serde_json::json!({"engine_id":"e","state":state});
        assert_eq!(waiting_engine(&of("waiting")), Some("e"));
        assert_eq!(waiting_engine(&of("done")), None);
    }
}
