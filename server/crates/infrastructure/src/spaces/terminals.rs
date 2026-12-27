//! The running shells: their output, who looks at it, and how they end.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use application::spaces::ports::{Ended, Next, Resumed, Shells, View};
use domain::spaces::{OpenTerminal, Terminal};
use domain::{Error, Kind, Result};
use serde::{Deserialize, Serialize};
use tokio::process::Child;
use tokio::sync::watch;

use super::commands::{self, Process, Seat};
use super::host::{EngineOrder, Exit, Found, Host, Inventory, KEPT, Order, Place};
use crate::engines::acp::Far;
use crate::pty::{self, Size};

const FRAME: usize = 64 * 1024;
const REPLAY: usize = KEPT;
const BACKLOG: usize = 1024 * 1024;
const MAX_EXITED: usize = 16;
/// The server goes away and the terminal does not: a client connects again.
const RESTART: u16 = 1012;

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
    /// Holds the shell, when this server does not.
    host: Option<Arc<Host>>,
}

/// What the host keeps about a terminal for the next server.
#[derive(Serialize)]
struct Note<'a> {
    owner: &'a str,
    terminal: &'a Terminal,
}

#[derive(Deserialize)]
struct Noted {
    owner: String,
    terminal: NotedTerminal,
}

#[derive(Deserialize)]
struct NotedTerminal {
    id: String,
    space_id: String,
    worktree_id: Option<String>,
    source_id: Option<String>,
    cwd: String,
    shell: String,
    title: String,
    cols: u16,
    rows: u16,
    created_at: String,
}

fn note(owner: &str, terminal: &Terminal) -> String {
    serde_json::to_string(&Note { owner, terminal }).unwrap_or_default()
}

fn read_note(
    note: &str,
    state: &'static str,
    exit_code: Option<i32>,
) -> Option<(String, Terminal)> {
    let Noted { owner, terminal: t } = serde_json::from_str(note).ok()?;
    let terminal = Terminal {
        id: t.id,
        space_id: t.space_id,
        worktree_id: t.worktree_id,
        source_id: t.source_id,
        cwd: t.cwd,
        shell: t.shell,
        title: t.title,
        cols: t.cols,
        rows: t.rows,
        state,
        exit_code,
        created_at: t.created_at,
    };
    Some((owner, terminal))
}

fn exited() -> Error {
    Error::new(Kind::InvalidTransition, "The terminal has exited")
}

impl Session {
    fn close(&self, code: u16) {
        match &self.host {
            Some(host) => host.hang_up(&self.terminal.lock().unwrap().id),
            None => *self.stopping.lock().unwrap() = Some(self.pty.hang_up()),
        }
        self.ended.send_replace(Some(End::Closed(code)));
    }

    fn command(&self, processes: &[Process]) -> Option<String> {
        let seat = Seat {
            shell: self.pty.pid(),
            program: &self.terminal.lock().unwrap().shell,
            foreground: self.pty.foreground(),
            line_mode: self.pty.line_mode(),
        };
        commands::running(processes, &seat)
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
        self.write_down(&terminal);
        Ok(())
    }

    fn write_down(&self, terminal: &Terminal) {
        if let Some(host) = &self.host {
            host.note(&terminal.id, note(&self.owner, terminal));
        }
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

    fn remember(&mut self, terminal: Terminal) {
        self.prune();
        if self.exited.len() == MAX_EXITED {
            self.exited.pop_front();
        }
        self.exited.push_back((Instant::now(), terminal));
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
    process: Holder,
}

enum Holder {
    Own(Child),
    Hosted(Exit),
}

impl Holder {
    async fn wait(&mut self) -> Option<i32> {
        match self {
            Self::Own(child) => child.wait().await.ok().and_then(|status| status.code()),
            Self::Hosted(exit) => exit.await.ok().flatten(),
        }
    }
}

#[derive(Default)]
struct Shared {
    registry: Mutex<Registry>,
    place: Option<Place>,
    host: tokio::sync::Mutex<Connection>,
}

#[derive(Default)]
struct Connection {
    running: Option<Arc<Host>>,
    /// It did not start once, so nobody waits for it again.
    failed: bool,
    /// One is there with terminals of an earlier server, and did not answer yet.
    silent: bool,
    /// What the last server left, until it is taken over.
    found: Option<Inventory>,
    /// The open port of this server, for the host to hold.
    port: Option<(String, OwnedFd)>,
}

impl Connection {
    fn hand_port(&self, place: &Place, host: &Host) {
        if let Some((address, port)) = &self.port
            && let Ok(port) = port.try_clone()
        {
            place.note_port(address);
            host.hold_port(address.clone(), port);
        }
    }

    /// Finds the host of the last server and what it holds.
    async fn meet(&mut self, place: &Place) {
        if self.running.is_some() {
            return;
        }
        let answer = place.running().await;
        use std::io::ErrorKind::{ConnectionRefused, NotFound, Unsupported};
        self.silent = answer.as_ref().is_err_and(|error| {
            !matches!(error.kind(), NotFound | ConnectionRefused | Unsupported)
        });
        let Ok((host, found)) = answer else {
            return;
        };
        self.hand_port(place, &host);
        self.running = Some(host);
        self.found = Some(found);
    }
}

#[derive(Default, Clone)]
pub struct Terminals(Arc<Shared>);

impl Terminals {
    fn registry(&self) -> std::sync::MutexGuard<'_, Registry> {
        self.0.registry.lock().unwrap()
    }

    /// Terminals that live in a host at `place`, if there is one.
    pub fn at(place: Option<Place>) -> Self {
        Self(Arc::new(Shared {
            place,
            ..Shared::default()
        }))
    }

    /// Finds what the last server left in the host: the port `address`, if it had that one open.
    pub async fn meet(&self, address: &str) -> Option<OwnedFd> {
        let place = self.0.place.as_ref()?;
        let mut connection = self.0.host.lock().await;
        connection.meet(place).await;
        let port = connection.found.as_mut()?.port.take();
        port.filter(|(of, _)| of == address).map(|(_, port)| port)
    }

    /// Asks a silent host once more for the port, and then ends it: without the port no server runs.
    pub async fn wrest_port(&self, address: &str) -> Option<OwnedFd> {
        let place = self.0.place.as_ref()?;
        // Another program may have it. Then ending the host would help nobody.
        if !self.host_is_silent().await || !place.holds_port(address) {
            return None;
        }
        let port = self.meet(address).await;
        if self.host_is_silent().await {
            eprintln!("host: it holds the port and does not answer, so it is ended with its work");
            place.end_silent().await;
            self.0.host.lock().await.silent = false;
        }
        port
    }

    /// The host keeps this port open while the server is away.
    pub async fn hold_port(&self, address: String, port: OwnedFd) {
        let mut connection = self.0.host.lock().await;
        connection.port = Some((address, port));
        if let (Some(host), Some(place)) = (&connection.running, &self.0.place) {
            connection.hand_port(place, host);
        }
    }

    /// The engines that an earlier server left in the middle of a turn, by the note of that turn.
    pub async fn left_engines(&self) -> Vec<(String, Far)> {
        let mut connection = self.0.host.lock().await;
        let found = connection.found.as_mut();
        found
            .map(|found| std::mem::take(&mut found.engines))
            .unwrap_or_default()
    }

    /// Starts an engine in the host. `None` when there is no host.
    pub async fn engine(&self, command: &std::process::Command) -> Option<Far> {
        let host = self.host().await?;
        let text = |text: &std::ffi::OsStr| text.to_str().map(str::to_owned);
        let mut env: std::collections::HashMap<_, _> = std::env::vars_os().collect();
        for (key, value) in command.get_envs() {
            match value {
                Some(value) => env.insert(key.into(), value.into()),
                None => env.remove(key),
            };
        }
        let env = env.into_iter();
        Some(
            host.engine(EngineOrder {
                id: crate::db::new_id("eng"),
                program: text(command.get_program())?,
                args: command.get_args().map(text).collect::<Option<_>>()?,
                cwd: text(command.get_current_dir()?.as_os_str())?,
                env: env
                    .filter_map(|(k, v)| Some((text(&k)?, text(&v)?)))
                    .collect(),
            }),
        )
    }

    /// The host, started if need be. `None` when this server holds its terminals itself.
    async fn host(&self) -> Option<Arc<Host>> {
        let place = self.0.place.as_ref()?;
        let mut host = self.0.host.lock().await;
        if !host.failed && !host.silent && host.running.as_ref().is_none_or(|host| host.is_gone()) {
            let started = place.start().await;
            host.running = match started {
                Ok(started) => {
                    host.hand_port(place, &started);
                    Some(started)
                }
                Err(error) => {
                    eprintln!("terminal host: {error}; terminals end with the server");
                    host.failed = true;
                    None
                }
            };
        }
        host.running.clone()
    }

    fn session(
        owner: String,
        terminal: Terminal,
        pty: pty::Pty,
        host: Option<Arc<Host>>,
    ) -> Arc<Session> {
        Arc::new(Session {
            owner,
            terminal: Mutex::new(terminal),
            pty,
            output: Mutex::new(Output {
                bytes: VecDeque::new(),
                end: 0,
            }),
            updated: watch::channel(()).0,
            ended: watch::channel(None).0,
            devices: Mutex::default(),
            stopping: Mutex::default(),
            host,
        })
    }

    /// Lets go of the terminals that live in a host, for a server that stops.
    pub async fn leave(&self, keep: bool) {
        {
            let mut registry = self.registry();
            let Registry {
                running, closing, ..
            } = &mut *registry;
            running.retain(|id, session| {
                if session.host.is_some() {
                    session.ended.send_replace(Some(End::Closed(RESTART)));
                    closing.insert(id.clone(), None);
                }
                session.host.is_none()
            });
        }
        let handed_over = async {
            while !self.registry().closing.is_empty() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        let _ = tokio::time::timeout(Duration::from_secs(2), handed_over).await;
        let host = self.0.host.lock().await.running.take();
        match (host, &self.0.place) {
            // It was lost, with terminals that were shown as ended.
            (Some(host), Some(place)) if host.is_gone() && !keep => {
                if let Ok((host, _)) = place.running().await {
                    host.leave(keep).await;
                }
            }
            (Some(host), _) => host.leave(keep).await,
            _ => (),
        }
    }

    /// Whether a host with terminals of an earlier server did not answer yet.
    pub async fn host_is_silent(&self) -> bool {
        self.0.host.lock().await.silent
    }

    /// The terminals that a restart of this server would end.
    pub fn ids_without_host(&self) -> Vec<String> {
        let registry = self.registry();
        let own = registry
            .running
            .iter()
            .filter(|(_, session)| session.host.is_none());
        own.map(|(id, _)| id.clone()).collect()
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

    async fn spawn(&self, terminal: Terminal, owner: &str) -> Result<Shell> {
        let host = self.host().await;
        let (pty, process) = match &host {
            Some(host) => {
                let order = Order {
                    id: &terminal.id,
                    shell: &terminal.shell,
                    cwd: &terminal.cwd,
                    cols: terminal.cols,
                    rows: terminal.rows,
                    note: note(owner, &terminal),
                };
                let spawned = host.spawn(order).await;
                spawned.map(|(pty, exit)| (pty, Holder::Hosted(exit)))
            }
            None => pty::Pty::spawn(
                Path::new(&terminal.shell),
                Path::new(&terminal.cwd),
                &terminal.id,
                Size {
                    cols: terminal.cols,
                    rows: terminal.rows,
                },
                pty::own_env(),
            )
            .map(|(pty, child)| (pty, Holder::Own(child))),
        }
        .map_err(|_| Error::internal())?;
        Ok(Shell {
            session: Self::session(owner.to_owned(), terminal.clone(), pty, host),
            terminal,
            process,
        })
    }

    async fn resume(&self) -> Resumed<Shell> {
        let mut resumed = Resumed::default();
        let Some(place) = &self.0.place else {
            return resumed;
        };
        let mut connection = self.0.host.lock().await;
        connection.meet(place).await;
        let Some((found, host)) = connection.found.take().zip(connection.running.clone()) else {
            return resumed;
        };
        drop(connection);
        // Found only now, when their turns were given up already.
        found.engines.iter().for_each(|(_, far)| far.hold.let_go());
        for (note, code) in found.gone {
            if let Some((_, terminal)) = read_note(&note, "exited", code) {
                self.registry().remember(terminal.clone());
                let code = Some(code);
                resumed.ended.push(Ended {
                    terminal,
                    code,
                    goes_on: false,
                });
            }
        }
        for Found {
            note,
            pty,
            output,
            exit,
            ..
        } in found.running
        {
            let Some((owner, terminal)) = read_note(&note, "running", None) else {
                continue;
            };
            let host = Some(host.clone());
            let session = Self::session(owner.clone(), terminal.clone(), pty, host);
            *session.output.lock().unwrap() = Output {
                end: output.len(),
                bytes: output.into(),
            };
            let process = Holder::Hosted(exit);
            resumed.running.push((
                owner,
                Shell {
                    terminal,
                    session,
                    process,
                },
            ));
        }
        resumed
    }

    fn id<'a>(&self, shell: &'a Shell) -> &'a str {
        &shell.terminal.id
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
                mut process,
            } = shell;
            let mut ended = session.ended.subscribe();
            let status = {
                let output = session.read();
                tokio::pin!(output);
                let wait = async {
                    tokio::select! {
                        status = process.wait() => {
                            let _ = tokio::time::timeout(Duration::from_millis(250), output).await;
                            status
                        },
                        _ = &mut output => process.wait().await,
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
                    let code = status.flatten();
                    let mut shown = session.terminal.lock().unwrap().clone();
                    shown.state = "exited";
                    shown.exit_code = code;
                    registry.remember(shown);
                    session.ended.send_replace(Some(End::Exit(code)));
                    session.updated.send_replace(());
                    Some(code)
                } else {
                    None
                }
            };
            let mut goes_on = false;
            if natural.is_none() {
                let groups = session.stopping.lock().unwrap().take();
                let leaves = matches!(*session.ended.borrow(), Some(End::Closed(RESTART)));
                match (&mut process, &session.host) {
                    (_, Some(host)) if leaves => {
                        goes_on = true;
                        let output = session
                            .output
                            .lock()
                            .unwrap()
                            .bytes
                            .make_contiguous()
                            .to_vec();
                        host.keep(&terminal.id, &output);
                    }
                    (Holder::Own(child), _) => {
                        if let Some(groups) = groups {
                            groups.wait_or_kill(child, &session.pty).await;
                        }
                    }
                    // The host kills after five seconds what does not end by itself.
                    (hosted, _) => {
                        let _ = tokio::time::timeout(Duration::from_secs(8), hosted.wait()).await;
                    }
                }
            }
            terminals.registry().closing.remove(&terminal.id);
            Ended {
                terminal,
                code: natural,
                goes_on,
            }
        }
    }

    async fn list(&self) -> Vec<OpenTerminal> {
        let (running, mut items) = {
            let mut registry = self.registry();
            registry.prune();
            let running: Vec<_> = registry.running.values().cloned().collect();
            let ended = registry.exited.iter().map(|(_, terminal)| OpenTerminal {
                terminal: terminal.clone(),
                command: None,
                device_id: None,
            });
            (running, ended.collect::<Vec<_>>())
        };
        let processes = match running.is_empty() {
            true => vec![],
            false => commands::processes().await.unwrap_or_default(),
        };
        items.extend(running.iter().map(|session| {
            // First, because looking for the command takes the same lock.
            let terminal = session.terminal.lock().unwrap().clone();
            OpenTerminal {
                terminal,
                command: session.command(&processes),
                device_id: Some(session.owner.clone()),
            }
        }));
        items.sort_by(|a, b| a.terminal.id.cmp(&b.terminal.id));
        items
    }

    async fn command(&self, id: &str) -> Option<String> {
        let session = self.registry().running.get(id).cloned()?;
        match commands::processes().await {
            Some(processes) => session.command(&processes),
            // Not knowing is no reason to end it.
            None => Some(commands::UNKNOWN.into()),
        }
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
            let changed = change(&mut session.terminal.lock().unwrap());
            session.write_down(&changed);
            return Ok(changed);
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

#[cfg(test)]
mod tests {
    use super::super::host::fake::{Fake, in_app};
    use super::*;

    #[tokio::test]
    async fn a_full_stop_reaches_a_host_whose_connection_was_lost() {
        let folder = tempfile::tempdir().unwrap();
        let fake = Fake::at(&folder.path().join("host.sock"));
        let terminals = Terminals::at(Some(Place::of_test(folder.path())));
        let stop = async {
            terminals.resume().await;
            fake.lose().await;
            while !terminals
                .0
                .host
                .lock()
                .await
                .running
                .as_ref()
                .unwrap()
                .is_gone()
            {
                tokio::task::yield_now().await;
            }
            terminals.leave(false).await;
        };
        let heard = in_app(async { tokio::join!(fake.hear(), stop).0 }).await;
        assert_eq!(heard, ["End", "Bye"]);
    }
}
