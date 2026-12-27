//! The running shells: their output, who looks at it, and how they end.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use application::spaces::ports::{Ended, Next, Shells, View};
use domain::spaces::Terminal;
use domain::{Error, Kind, Result};
use tokio::process::Child;
use tokio::sync::watch;

use crate::pty::{self, Size};

const FRAME: usize = 64 * 1024;
const REPLAY: usize = 256 * 1024;
const BACKLOG: usize = 1024 * 1024;
const MAX_EXITED: usize = 16;

#[derive(Clone, Copy)]
enum End {
    Closed(u16),
    Exit(Option<i32>),
}

struct Output {
    bytes: VecDeque<u8>,
    end: usize,
}

struct Session {
    owner: String,
    terminal: Mutex<Terminal>,
    pty: pty::Pty,
    output: Mutex<Output>,
    updated: watch::Sender<()>,
    ended: watch::Sender<Option<End>>,
    devices: Mutex<HashMap<String, watch::Sender<Option<u16>>>>,
    stopping: Mutex<Option<pty::ProcessGroups>>,
}

fn exited() -> Error {
    Error::new(Kind::InvalidTransition, "The terminal has exited")
}

impl Session {
    fn close(&self, code: u16) {
        *self.stopping.lock().unwrap() = Some(self.pty.hang_up());
        self.ended.send_replace(Some(End::Closed(code)));
    }

    fn resize(&self, cols: u16, rows: u16) -> Result<()> {
        if self.ended.borrow().is_some() {
            return Err(exited());
        }
        self.pty
            .resize(Size { cols, rows })
            .map_err(|_| Error::internal())?;
        let mut terminal = self.terminal.lock().unwrap();
        (terminal.cols, terminal.rows) = (cols, rows);
        Ok(())
    }

    async fn read(&self) {
        let mut chunk = [0; FRAME];
        while let Ok(n @ 1..) = self.pty.read(&mut chunk).await {
            {
                let mut output = self.output.lock().unwrap();
                let trim = (output.bytes.len() + n).saturating_sub(BACKLOG);
                output.bytes.drain(..trim);
                output.bytes.extend(&chunk[..n]);
                output.end += n;
            }
            self.updated.send_replace(());
        }
    }
}

#[derive(Default)]
struct Registry {
    running: HashMap<String, Arc<Session>>,
    closing: HashMap<String, Option<String>>,
    exited: VecDeque<(Instant, Terminal)>,
}

impl Registry {
    fn prune(&mut self) {
        self.exited
            .retain(|(at, _)| at.elapsed() < Duration::from_secs(300));
    }

    fn live(&mut self, id: &str) -> Result<Arc<Session>> {
        self.prune();
        if self.exited.iter().any(|(_, term)| term.id == id) {
            return Err(exited());
        }
        self.running.get(id).cloned().ok_or_else(Error::not_found)
    }
}

/// A shell that was started and is not listed yet.
pub struct Shell {
    terminal: Terminal,
    session: Arc<Session>,
    child: Child,
}

#[derive(Default, Clone)]
pub struct Terminals(Arc<Mutex<Registry>>);

impl Terminals {
    fn registry(&self) -> std::sync::MutexGuard<'_, Registry> {
        self.0.lock().unwrap()
    }

    /// The terminals that a stop would end, with those that are closing.
    pub fn ids(&self) -> Vec<String> {
        let registry = self.registry();
        let (running, closing) = (registry.running.keys(), registry.closing.keys());
        running.chain(closing).cloned().collect()
    }

    /// Ends the terminals of a device, or all, and its views of others. Returns space and id of each.
    pub fn revoke(&self, device: Option<&str>, code: u16) -> Vec<(String, String)> {
        let mut registry = self.registry();
        let Registry {
            running, closing, ..
        } = &mut *registry;
        let mut closed = Vec::new();
        running.retain(|id, session| {
            if device.is_none_or(|device| session.owner == device) {
                session.close(code);
                let terminal = session.terminal.lock().unwrap();
                closing.insert(id.clone(), terminal.worktree_id.clone());
                closed.push((terminal.space_id.clone(), id.clone()));
                false
            } else {
                if let Some(device) = device
                    && let Some(sender) = session.devices.lock().unwrap().remove(device)
                {
                    sender.send_replace(Some(code));
                }
                true
            }
        });
        closed
    }
}

impl Shells for Terminals {
    type Shell = Shell;
    type View = SessionView;

    fn check(&self, id: &str) -> Result<()> {
        self.registry().live(id).map(|_| ())
    }

    fn holds_worktree(&self, id: &str) -> bool {
        let registry = self.registry();
        registry
            .closing
            .values()
            .any(|worktree| worktree.as_deref() == Some(id))
            || registry
                .running
                .values()
                .any(|session| session.terminal.lock().unwrap().worktree_id.as_deref() == Some(id))
    }

    fn occupied(&self) -> usize {
        let registry = self.registry();
        registry.running.len() + registry.closing.len()
    }

    fn program(&self) -> String {
        std::env::var_os("SHELL")
            .filter(|s| Path::new(s).is_absolute())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/bin/sh"))
            .to_string_lossy()
            .into_owned()
    }

    fn spawn(&self, terminal: Terminal, owner: &str) -> Result<Shell> {
        let size = Size {
            cols: terminal.cols,
            rows: terminal.rows,
        };
        let (pty, child) = pty::Pty::spawn(
            Path::new(&terminal.shell),
            Path::new(&terminal.cwd),
            &terminal.id,
            size,
        )
        .map_err(|_| Error::internal())?;
        let session = Arc::new(Session {
            owner: owner.to_owned(),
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
        Ok(Shell {
            terminal,
            session,
            child,
        })
    }

    fn keep(&self, shell: &Shell) {
        self.registry()
            .running
            .insert(shell.terminal.id.clone(), shell.session.clone());
    }

    fn discard(&self, shell: &Shell) {
        shell.session.close(1000);
    }

    /// Reads the output until the shell ends. Returns the exit code when it ended by itself.
    fn follow(&self, shell: Shell) -> impl Future<Output = Ended> + Send + 'static {
        let terminals = self.clone();
        async move {
            let Shell {
                terminal,
                session,
                mut child,
            } = shell;
            let mut ended = session.ended.subscribe();
            let status = {
                let output = session.read();
                tokio::pin!(output);
                let wait = async {
                    tokio::select! {
                        status = child.wait() => {
                            let _ = tokio::time::timeout(Duration::from_millis(250), output).await;
                            status
                        },
                        _ = &mut output => child.wait().await,
                    }
                };
                tokio::select! {
                    biased;
                    _ = ended.wait_for(|end| matches!(end, Some(End::Closed(_)))) => None,
                    status = wait => Some(status),
                }
            };
            let natural = {
                let mut registry = terminals.registry();
                if status.is_some() && registry.running.remove(&terminal.id).is_some() {
                    let code = status
                        .and_then(std::result::Result::ok)
                        .and_then(|status| status.code());
                    let mut shown = session.terminal.lock().unwrap().clone();
                    shown.state = "exited";
                    shown.exit_code = code;
                    registry.prune();
                    if registry.exited.len() == MAX_EXITED {
                        registry.exited.pop_front();
                    }
                    registry.exited.push_back((Instant::now(), shown));
                    session.ended.send_replace(Some(End::Exit(code)));
                    session.updated.send_replace(());
                    Some(code)
                } else {
                    None
                }
            };
            if natural.is_none() {
                let groups = session.stopping.lock().unwrap().take();
                if let Some(groups) = groups {
                    groups.wait_or_kill(&mut child, &session.pty).await;
                }
            }
            terminals.registry().closing.remove(&terminal.id);
            Ended {
                terminal,
                code: natural,
            }
        }
    }

    fn list(&self) -> Vec<Terminal> {
        let mut registry = self.registry();
        registry.prune();
        let mut items = registry
            .running
            .values()
            .map(|s| s.terminal.lock().unwrap().clone())
            .chain(registry.exited.iter().map(|(_, t)| t.clone()))
            .collect::<Vec<_>>();
        items.sort_by(|a, b| a.id.cmp(&b.id));
        items
    }

    fn detail(&self, id: &str, title: Option<&str>) -> Result<Terminal> {
        let mut registry = self.registry();
        registry.prune();
        let change = |terminal: &mut Terminal| {
            if let Some(title) = title {
                terminal.title = title.to_owned();
            }
            terminal.clone()
        };
        if let Some(session) = registry.running.get(id) {
            return Ok(change(&mut session.terminal.lock().unwrap()));
        }
        registry
            .exited
            .iter_mut()
            .find(|(_, terminal)| terminal.id == id)
            .map(|(_, terminal)| change(terminal))
            .ok_or_else(Error::not_found)
    }

    fn close(&self, id: &str, code: u16) -> Result<(Terminal, bool)> {
        let mut registry = self.registry();
        if let Some(session) = registry.running.remove(id) {
            session.close(code);
            let terminal = session.terminal.lock().unwrap().clone();
            registry
                .closing
                .insert(id.to_owned(), terminal.worktree_id.clone());
            return Ok((terminal, true));
        }
        registry.prune();
        let index = registry
            .exited
            .iter()
            .position(|(_, term)| term.id == id)
            .ok_or_else(Error::not_found)?;
        Ok((registry.exited.remove(index).unwrap().1, false))
    }

    fn resize(&self, id: &str, cols: u16, rows: u16) -> Result<()> {
        let session = self.registry().live(id)?;
        session.resize(cols, rows)
    }

    fn view(&self, id: &str, device: String) -> Result<SessionView> {
        let session = self.registry().live(id)?;
        let revoked = session
            .devices
            .lock()
            .unwrap()
            .entry(device)
            .or_insert_with(|| watch::channel(None).0)
            .subscribe();
        let ended = session.ended.subscribe();
        let updated = session.updated.subscribe();
        let (cursor, replay) = {
            let output = session.output.lock().unwrap();
            let replay = output.bytes.len().min(REPLAY);
            (output.end - replay, replay)
        };
        Ok(SessionView {
            session,
            ended,
            revoked,
            updated,
            cursor,
            replay,
            replay_until: cursor + replay,
        })
    }
}

/// One socket's look at a terminal.
pub struct SessionView {
    session: Arc<Session>,
    ended: watch::Receiver<Option<End>>,
    revoked: watch::Receiver<Option<u16>>,
    updated: watch::Receiver<()>,
    cursor: usize,
    replay: usize,
    replay_until: usize,
}

impl View for SessionView {
    fn size(&self) -> (u16, u16) {
        let terminal = self.session.terminal.lock().unwrap();
        (terminal.cols, terminal.rows)
    }

    fn replay(&self) -> usize {
        self.replay
    }

    /// Cancel safe: the cursor moves only when something is returned.
    async fn next(&mut self) -> Next {
        loop {
            let end = *self.ended.borrow_and_update();
            if let Some(code) = *self.revoked.borrow_and_update() {
                return Next::Stopped(code);
            }
            if let Some(End::Closed(code)) = end {
                return Next::Stopped(code);
            }
            {
                let out = self.session.output.lock().unwrap();
                let remaining = out.end - self.cursor;
                if remaining > out.bytes.len() {
                    return Next::Stopped(4008);
                }
                if remaining > 0 {
                    let limit = if self.cursor < self.replay_until {
                        self.replay_until - self.cursor
                    } else {
                        remaining
                    };
                    let len = limit.min(FRAME);
                    let offset = out.bytes.len() - remaining;
                    let bytes = out.bytes.range(offset..offset + len).copied().collect();
                    drop(out);
                    self.cursor += len;
                    return Next::Output(bytes);
                }
            }
            if let Some(End::Exit(code)) = end {
                return Next::Exit(code);
            }
            tokio::select! {
                _ = self.revoked.changed() => (),
                _ = self.ended.changed() => (),
                _ = self.updated.changed() => (),
            }
        }
    }

    fn stopped(&self) -> impl Future<Output = ()> + Send + 'static {
        let (mut revoked, mut ended) = (self.revoked.clone(), self.ended.clone());
        async move {
            tokio::select! {
                biased;
                _ = revoked.wait_for(Option::is_some) => (),
                _ = ended.wait_for(|end| matches!(end, Some(End::Closed(_)))) => (),
            }
        }
    }

    fn why_stopped(&self) -> Option<u16> {
        self.revoked.borrow().or(match *self.ended.borrow() {
            Some(End::Closed(code)) => Some(code),
            _ => None,
        })
    }

    async fn write(&mut self, data: &[u8]) -> bool {
        tokio::select! {
            biased;
            _ = self.revoked.wait_for(Option::is_some) => true,
            _ = self.ended.wait_for(Option::is_some) => true,
            result = tokio::time::timeout(Duration::from_secs(1), self.session.pty.write(data)) =>
                result.is_ok(),
        }
    }

    fn resize(&self, cols: u16, rows: u16) {
        let _ = self.session.resize(cols, rows);
    }
}
