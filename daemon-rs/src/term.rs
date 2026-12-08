mod api;
mod pty;
mod stream;

pub use api::routes;

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::process::Child;
use tokio::sync::watch;

use crate::{
    Daemon,
    http::{Error, Result},
    hub, store,
};

const MAX_RUNNING: usize = 16;
const FRAME: usize = 64 * 1024;
const REPLAY: usize = 256 * 1024;
const BACKLOG: usize = 1024 * 1024;

#[derive(Clone, Copy, Serialize)]
struct Size {
    cols: u16,
    rows: u16,
}

impl Size {
    fn parse(data: &Value) -> Result<Self> {
        let dimension = |key: &str| {
            data[key]
                .as_u64()
                .filter(|n| (1..=1000).contains(n))
                .map(|n| n as u16)
                .ok_or_else(|| Error::invalid(format!("{key} must be between 1 and 1000")))
        };
        Ok(Self {
            cols: dimension("cols")?,
            rows: dimension("rows")?,
        })
    }
}

#[derive(Clone, Serialize)]
struct Terminal {
    id: String,
    space_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    worktree_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_id: Option<String>,
    cwd: PathBuf,
    shell: PathBuf,
    title: String,
    #[serde(flatten)]
    size: Size,
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    exit_code: Option<i32>,
    created_at: String,
}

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

impl Session {
    fn close(&self, code: u16) {
        *self.stopping.lock().unwrap() = Some(self.pty.hang_up());
        self.ended.send_replace(Some(End::Closed(code)));
    }

    fn resize(&self, size: Size) -> Result<()> {
        if self.ended.borrow().is_some() {
            return Err(exited());
        }
        self.pty.resize(size)?;
        self.terminal.lock().unwrap().size = size;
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

    fn close(&mut self, id: &str, code: u16) -> Result<(Terminal, bool)> {
        if let Some(session) = self.running.remove(id) {
            session.close(code);
            let terminal = session.terminal.lock().unwrap().clone();
            self.closing
                .insert(id.to_owned(), terminal.worktree_id.clone());
            return Ok((terminal, true));
        }
        self.prune();
        let index = self
            .exited
            .iter()
            .position(|(_, term)| term.id == id)
            .ok_or_else(Error::not_found)?;
        Ok((self.exited.remove(index).unwrap().1, false))
    }

    fn live(&mut self, id: &str) -> Result<Arc<Session>> {
        self.prune();
        if self.exited.iter().any(|(_, term)| term.id == id) {
            return Err(exited());
        }
        self.running.get(id).cloned().ok_or_else(Error::not_found)
    }

    fn detail(&mut self, id: &str, title: Option<&str>) -> Result<Terminal> {
        self.prune();
        let change = |terminal: &mut Terminal| {
            if let Some(title) = title {
                terminal.title = title.to_owned();
            }
            terminal.clone()
        };
        if let Some(session) = self.running.get(id) {
            return Ok(change(&mut session.terminal.lock().unwrap()));
        }
        self.exited
            .iter_mut()
            .find(|(_, terminal)| terminal.id == id)
            .map(|(_, terminal)| change(terminal))
            .ok_or_else(Error::not_found)
    }
}

#[derive(Default)]
pub struct Terminals(Mutex<Registry>);

impl Terminals {
    pub fn check(&self, id: &str) -> Result<()> {
        self.0.lock().unwrap().live(id).map(|_| ())
    }

    pub fn holds_worktree(&self, id: &str) -> bool {
        let registry = self.0.lock().unwrap();
        registry
            .closing
            .values()
            .any(|worktree| worktree.as_deref() == Some(id))
            || registry
                .running
                .values()
                .any(|session| session.terminal.lock().unwrap().worktree_id.as_deref() == Some(id))
    }

    pub fn revoke(&self, device: Option<&str>, code: u16) -> Vec<(String, String)> {
        let mut registry = self.0.lock().unwrap();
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

pub fn gate(enabled: bool, allowed: bool) -> Result<()> {
    match (enabled, allowed) {
        (false, _) => Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "terminal_disabled",
        )),
        (_, false) => Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "terminal_forbidden",
        )),
        _ => Ok(()),
    }
}

fn exited() -> Error {
    Error::conflict("The terminal has exited")
}

async fn monitor(daemon: Arc<Daemon>, terminal: Terminal, session: Arc<Session>, mut child: Child) {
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
        let mut registry = daemon.terminals.0.lock().unwrap();
        if status.is_some() && registry.running.remove(&terminal.id).is_some() {
            let code = status
                .and_then(std::result::Result::ok)
                .and_then(|status| status.code());
            let mut terminal = session.terminal.lock().unwrap().clone();
            terminal.state = "exited";
            terminal.exit_code = code;
            registry.prune();
            if registry.exited.len() == MAX_RUNNING {
                registry.exited.pop_front();
            }
            registry.exited.push_back((Instant::now(), terminal));
            session.ended.send_replace(Some(End::Exit(code)));
            session.updated.send_replace(());
            Some(code)
        } else {
            None
        }
    };
    if let Some(code) = natural {
        if let Ok(mut db) = store::connection().await {
            let _ = hub::emit(
                &mut db,
                &format!("space:{}", terminal.space_id),
                "terminal.exited",
                &json!({"terminal_id":terminal.id,"exit_code":code}),
            )
            .await;
            hub::notify(&daemon);
        }
    } else {
        let groups = session.stopping.lock().unwrap().take();
        if let Some(groups) = groups {
            let release = async {
                groups.kill_remaining().await;
                // macOS may defer reaping the session leader until the PTY master closes.
                session.pty.disconnect();
            };
            tokio::join!(release, async {
                let _ = child.wait().await;
            });
        }
    }
    daemon
        .terminals
        .0
        .lock()
        .unwrap()
        .closing
        .remove(&terminal.id);
    if let Some(id) = terminal.worktree_id {
        let _ = crate::http::worktree::cleanup_delivered(&daemon, &id, false).await;
    }
}

pub async fn record_closed(daemon: &Daemon, closed: Vec<(String, String)>) -> Result<()> {
    if !closed.is_empty() {
        let mut db = store::connection().await?;
        for (space, id) in closed {
            hub::emit(
                &mut db,
                &format!("space:{space}"),
                "terminal.closed",
                &json!({"terminal_id":id}),
            )
            .await?;
        }
        hub::notify(daemon);
    }
    Ok(())
}
