//! Running the sign-in tool of an engine on a terminal nobody sees.

use std::collections::HashMap;
use std::ffi::OsString;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use application::engines::ports::{Active, Page, SignIn};
use domain::engines::{Ending, Engine, Recipe};
use domain::{Error, Kind, Result};
use tokio::process::Child;
use tokio::sync::{Notify, watch};
use tokio::time::{Sleep, sleep, timeout};

use super::install::{resolve_binary, spawn_path};
use super::sign_in::{find_code, find_url, has_gui, open_browser, strip_ansi};
use crate::db::internal;
use crate::pty::{Pty, Size};

const TIMEOUT: Duration = Duration::from_secs(15 * 60);
const TAIL: usize = 32 * 1024;

struct Running {
    id: u64,
    kind: &'static str,
    pty: Pty,
    shown: Mutex<(&'static str, Page)>,
    cancel: Notify,
    done: watch::Sender<bool>,
}

/// The sign-ins that run now, at most one for each engine.
#[derive(Default)]
pub struct SignIns {
    starting: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    running: Mutex<HashMap<String, Arc<Running>>>,
    next: AtomicU64,
    /// For tests: another limit than 15 minutes.
    pub timeout_ms: AtomicU64,
    /// For tests: never open a browser.
    pub no_open: AtomicBool,
}

impl SignIns {
    fn running(&self, engine_id: &str) -> Option<Arc<Running>> {
        self.running.lock().unwrap().get(engine_id).cloned()
    }

    pub fn active(&self, engine_id: &str) -> Option<Active> {
        let running = self.running(engine_id)?;
        let (state, page) = running.shown.lock().unwrap().clone();
        Some(Active {
            kind: running.kind,
            state,
            page,
        })
    }

    pub async fn cancel(&self, engine_id: &str) {
        let running = self.running.lock().unwrap().remove(engine_id);
        if let Some(running) = running {
            running.cancel.notify_one();
            let mut done = running.done.subscribe();
            let _ = timeout(Duration::from_secs(8), done.wait_for(|done| *done)).await;
        }
    }

    pub async fn submit(&self, engine_id: &str, code: &str) -> Result<&'static str> {
        let conflict = |detail: &str| Error::new(Kind::InvalidTransition, detail);
        let running = self
            .running(engine_id)
            .ok_or_else(|| conflict("No sign-in is in progress"))?;
        if running.kind != "browser_code" {
            return Err(conflict("This sign-in does not take a code"));
        }
        running.shown.lock().unwrap().0 = "finishing";
        let line = format!("{code}\r");
        running.pty.write(line.as_bytes()).await.map_err(internal)?;
        Ok(running.kind)
    }

    pub async fn start(
        self: &Arc<Self>,
        engine: &Engine,
        recipe: &Recipe,
        browser: bool,
        force: bool,
    ) -> Result<Session> {
        let id = engine.id();
        let (kind, args) = if browser {
            (recipe.kind, recipe.login)
        } else {
            (recipe.headless_kind, recipe.headless)
        };
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        let mut env = vec![("PATH", spawn_path())];
        if !browser || !recipe.native_browser() {
            env.push(("BROWSER", "true".into()));
        }
        env.extend(engine.env().iter().map(|&(key, value)| (key, value.into())));
        if recipe.bin == "gemini" {
            env.push(("NO_BROWSER", "true".into()));
        }
        let cwd = tempfile::tempdir().map_err(internal)?;
        let gate = self
            .starting
            .lock()
            .unwrap()
            .entry(id.clone())
            .or_default()
            .clone();
        let _starting = gate.lock().await;
        self.cancel(&id).await;
        let (pty, child) = Pty::spawn_exec(
            &resolve_binary(engine, recipe.bin),
            &args,
            cwd.path(),
            Size {
                cols: 1000,
                rows: 40,
            },
            crate::pty::own_env(),
            &env,
            true,
        )
        .map_err(|_| {
            let detail = "The engine's command line tool could not be started";
            Error::new(Kind::Engine, detail)
        })?;
        let empty = Page {
            url: None,
            code: None,
        };
        let running = Arc::new(Running {
            id: self.next.fetch_add(1, Ordering::Relaxed),
            kind,
            pty,
            shown: Mutex::new(("starting", empty)),
            cancel: Notify::new(),
            done: watch::channel(false).0,
        });
        self.running
            .lock()
            .unwrap()
            .insert(id.clone(), running.clone());
        let limit = match self.timeout_ms.load(Ordering::Relaxed) {
            0 => TIMEOUT,
            ms => Duration::from_millis(ms),
        };
        let gemini = recipe.bin == "gemini";
        Ok(Session {
            all: self.clone(),
            engine_id: id,
            recipe: *recipe,
            running,
            child,
            _cwd: cwd,
            limit: Box::pin(sleep(limit)),
            raw: vec![],
            opened: false,
            choose_google: gemini,
            switch_google: gemini && force,
            ending: None,
        })
    }
}

pub struct Session {
    all: Arc<SignIns>,
    engine_id: String,
    recipe: Recipe,
    running: Arc<Running>,
    child: Child,
    _cwd: tempfile::TempDir,
    limit: Pin<Box<Sleep>>,
    raw: Vec<u8>,
    opened: bool,
    choose_google: bool,
    switch_google: bool,
    ending: Option<Ending>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.release();
        self.running.pty.disconnect();
        self.running.done.send_replace(true);
    }
}

impl Session {
    fn exited(&self, clean: bool) -> Ending {
        let submitted = self.running.shown.lock().unwrap().0 == "finishing";
        Ending::Exited { clean, submitted }
    }

    /// Reads more of what the tool prints, or says how it ended.
    async fn read(&mut self) -> std::result::Result<(), Ending> {
        let mut chunk = [0_u8; 4096];
        let n = tokio::select! {
            _ = &mut self.limit => return Err(Ending::TimedOut),
            _ = self.running.cancel.notified() => return Err(Ending::Cancelled),
            status = self.child.wait() => {
                return Err(self.exited(status.is_ok_and(|status| status.success())));
            }
            read = self.running.pty.read(&mut chunk) => read.unwrap_or(0),
        };
        if n == 0 {
            let clean = self.recipe.native_browser()
                && matches!(timeout(Duration::from_secs(1), self.child.wait()).await, Ok(Ok(status)) if status.success());
            return Err(self.exited(clean));
        }
        self.raw.extend_from_slice(&chunk[..n]);
        if self.raw.len() > TAIL {
            self.raw.drain(..self.raw.len() - TAIL);
        }
        Ok(())
    }

    async fn type_in(&mut self, line: &[u8]) -> std::result::Result<(), Ending> {
        self.raw.clear();
        let written = self.running.pty.write(line).await;
        written.map_err(|_| self.exited(false))
    }

    /// Gemini has no command to sign in, so its menu is answered. True when something was typed.
    async fn answer_gemini(&mut self, text: &str) -> std::result::Result<bool, Ending> {
        let menu = text.contains("1. Sign in with Google");
        let ready = text.contains("Type your message");
        if self.switch_google && ready && !menu {
            self.switch_google = false;
            self.type_in(b"/auth login\r").await?;
            return Ok(true);
        }
        if self.choose_google && menu {
            self.choose_google = false;
            self.switch_google = false;
            self.type_in(b"\r").await?;
            return Ok(true);
        }
        let finishing = self.running.shown.lock().unwrap().0 == "finishing";
        if finishing && (ready || text.contains("Failed to authenticate with user code")) {
            return Err(self.exited(false));
        }
        Ok(false)
    }

    /// The page in what was printed, if it is complete and another one than before.
    fn new_page(&self, text: &str) -> Option<Page> {
        let needs_code = self.running.kind == "device_code";
        let page = Page {
            url: find_url(text, self.recipe.hosts),
            code: needs_code.then(|| find_code(text)).flatten(),
        };
        let complete = page.url.is_some() && (!needs_code || page.code.is_some());
        let mut shown = self.running.shown.lock().unwrap();
        if !complete || shown.1 == page {
            return None;
        }
        *shown = ("waiting", page.clone());
        Some(page)
    }

    async fn next_page(&mut self) -> std::result::Result<Page, Ending> {
        loop {
            self.read().await?;
            let text = strip_ansi(&self.raw);
            if self.recipe.bin == "gemini" && self.answer_gemini(&text).await? {
                continue;
            }
            if let Some(page) = self.new_page(&text) {
                return Ok(page);
            }
        }
    }
}

impl SignIn for Session {
    fn kind(&self) -> &'static str {
        self.running.kind
    }

    async fn next(&mut self) -> Option<Page> {
        match self.next_page().await {
            Ok(page) => Some(page),
            Err(ending) => {
                self.ending = Some(ending);
                None
            }
        }
    }

    async fn open(&mut self, page: &Page) {
        let allowed = !self.all.no_open.load(Ordering::Relaxed);
        if let Some(url) = &page.url
            && !self.opened
            && allowed
            && !self.recipe.native_browser()
            && has_gui()
        {
            self.opened = true;
            open_browser(url).await;
        }
    }

    async fn finish(&mut self) -> Ending {
        let groups = self.running.pty.hang_up();
        groups
            .wait_or_kill(&mut self.child, &self.running.pty)
            .await;
        self.ending.unwrap_or(Ending::Cancelled)
    }

    fn release(&self) {
        let mut all = self.all.running.lock().unwrap();
        if all
            .get(&self.engine_id)
            .is_some_and(|running| running.id == self.running.id)
        {
            all.remove(&self.engine_id);
        }
    }
}
