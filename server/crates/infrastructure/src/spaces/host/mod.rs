//! The host as the server sees it: it holds shells and engines while the server restarts.

mod engines;
#[cfg(test)]
pub(super) mod fake;
mod launch;
mod link;
mod serve;
mod wire;

use std::collections::HashMap;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use tokio::net::UnixStream;
use tokio::sync::{mpsc, oneshot, watch};

use crate::engines::acp::{Far, Heard};
use crate::pty::Pty;
pub use launch::Place;
pub use serve::serve;
pub use wire::EngineOrder;
use wire::{Reader, Spawn, ToHost, ToServer, VERSION, send};

/// How much output is kept for whoever looks next.
pub(super) const KEPT: usize = 256 * 1024;

type Waiting = Mutex<HashMap<String, oneshot::Sender<io::Result<(Pty, Exit)>>>>;

/// Tells when a shell ended, with its code if it is known.
pub type Exit = oneshot::Receiver<Option<i32>>;

pub struct Host {
    say: mpsc::UnboundedSender<(ToHost, Option<OwnedFd>)>,
    engines: Mutex<HashMap<String, mpsc::UnboundedSender<Heard>>>,
    /// Set when the server stops: whether it leaves its work here.
    leaving: OnceLock<bool>,
    waiting: Waiting,
    /// Dropped with the connection, so everyone who waits for an end hears that the host is gone.
    exits: Mutex<HashMap<String, oneshot::Sender<Option<i32>>>>,
    closed: watch::Receiver<bool>,
}

/// A shell that ran before this server.
pub struct Found {
    pub id: String,
    pub note: String,
    pub pty: Pty,
    pub output: Vec<u8>,
    pub exit: Exit,
}

#[derive(Default)]
pub struct Inventory {
    pub running: Vec<Found>,
    /// Those that ended meanwhile, by their note.
    pub gone: Vec<(String, Option<i32>)>,
    /// Engines in the middle of a turn, by its note.
    pub engines: Vec<(String, Far)>,
    /// The port that the last server had open.
    pub port: Option<(String, OwnedFd)>,
}

pub struct Order<'a> {
    pub id: &'a str,
    pub shell: &'a str,
    pub cwd: &'a str,
    pub cols: u16,
    pub rows: u16,
    pub note: String,
}

impl Host {
    /// Connects to a running host and takes over what it holds.
    pub async fn connect(socket: &Path) -> io::Result<(Arc<Self>, Inventory)> {
        let stream = UnixStream::connect(socket).await?;
        let mut reader = Reader::default();
        let mut inventory = Inventory::default();
        let mut exits = HashMap::new();
        let (mut engines, mut found) = (HashMap::new(), vec![]);
        let hello = async {
            loop {
                let Some(message) = reader.next::<ToServer>(&stream).await? else {
                    return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
                };
                match message {
                    ToServer::Hello { version } if version != VERSION => {
                        return Err(io::ErrorKind::Unsupported.into());
                    }
                    ToServer::Running {
                        id,
                        pid,
                        note,
                        output,
                    } => {
                        let (tell, exit) = oneshot::channel();
                        exits.insert(id.clone(), tell);
                        inventory.running.push(Found {
                            id,
                            note,
                            pty: Pty::adopt(reader.terminal()?, pid)?,
                            output: STANDARD.decode(output).unwrap_or_default(),
                            exit,
                        });
                    }
                    ToServer::Gone { note, code } => inventory.gone.push((note, code)),
                    ToServer::Engine { id, note } => {
                        let (tell, heard) = mpsc::unbounded_channel();
                        engines.insert(id.clone(), tell);
                        found.push((id, note, heard));
                    }
                    ToServer::Port { address } => {
                        inventory.port = Some((address, reader.terminal()?));
                    }
                    ToServer::Ready => return Ok(()),
                    _ => (),
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(5), hello).await??;
        let (say, mut said) = mpsc::unbounded_channel::<(ToHost, Option<OwnedFd>)>();
        let (gone, closed) = watch::channel(false);
        let mut over = closed.clone();
        let host = Arc::new(Self {
            say,
            engines: Mutex::new(engines),
            leaving: OnceLock::new(),
            waiting: Mutex::default(),
            exits: Mutex::new(exits),
            closed,
        });
        for (id, note, heard) in found {
            let hold = Arc::new(link::Link {
                host: host.clone(),
                id,
            });
            inventory.engines.push((note, Far { heard, hold }));
        }
        let stream = Arc::new(stream);
        let writes = stream.clone();
        laravel::task::spawn(async move {
            let write = async {
                while let Some((message, fd)) = said.recv().await {
                    let fd = fd.as_ref().map(AsRawFd::as_raw_fd);
                    if send(&writes, &message, fd).await.is_err() {
                        break;
                    }
                }
            };
            // Both ends let go of the socket, or the host would think that a server is still there.
            tokio::select! {
                () = write => (),
                _ = over.wait_for(|over| *over) => (),
            }
        });
        let listener = Arc::downgrade(&host);
        laravel::task::spawn(async move {
            while let Ok(Some(message)) = reader.next::<ToServer>(&stream).await {
                let Some(host) = listener.upgrade() else {
                    break;
                };
                if !host.hear(message, &mut reader) {
                    break;
                }
            }
            // First, so that who hears the end of an engine knows why.
            gone.send_replace(true);
            if let Some(host) = listener.upgrade() {
                host.waiting.lock().unwrap().clear();
                host.exits.lock().unwrap().clear();
                host.engines.lock().unwrap().clear();
            }
        });
        Ok((host, inventory))
    }

    /// False when nothing more comes.
    fn hear(&self, message: ToServer, reader: &mut Reader) -> bool {
        let answer = |id: &str, answer| {
            let waiting = self.waiting.lock().unwrap().remove(id);
            waiting.is_some_and(|waiting| waiting.send(answer).is_ok())
        };
        match message {
            ToServer::Spawned { id, pid } => {
                let (tell, exit) = oneshot::channel();
                self.exits.lock().unwrap().insert(id.clone(), tell);
                let pty = reader.terminal().and_then(|fd| Pty::adopt(fd, pid));
                let usable = pty.is_ok();
                // Without somebody who waits for it, or the terminal, nobody would ever see it.
                if !answer(&id, pty.map(|pty| (pty, exit))) || !usable {
                    self.hang_up(&id);
                }
            }
            ToServer::Refused { id } => {
                answer(&id, Err(io::ErrorKind::Other.into()));
            }
            ToServer::Exited { id, code } => {
                if let Some(tell) = self.exits.lock().unwrap().remove(&id) {
                    let _ = tell.send(code);
                }
            }
            ToServer::Said {
                id,
                number,
                line,
                answered,
                at,
            } => self.heard(
                &id,
                Heard::Line {
                    number,
                    line,
                    answered,
                    at,
                },
            ),
            ToServer::Complained { id, text } => self.heard(&id, Heard::Complaint(text)),
            ToServer::EngineEnded { id, at } => {
                self.heard(&id, Heard::Ended(at));
                self.engines.lock().unwrap().remove(&id);
            }
            ToServer::Bye => return false,
            _ => (),
        }
        true
    }

    fn heard(&self, id: &str, heard: Heard) {
        if let Some(engine) = self.engines.lock().unwrap().get(id) {
            let _ = engine.send(heard);
        }
    }

    /// Starts an engine. That it could not start is heard as its complaint and its end.
    pub fn engine(self: &Arc<Self>, order: EngineOrder) -> Far {
        let (tell, heard) = mpsc::unbounded_channel();
        let id = order.id.clone();
        self.engines.lock().unwrap().insert(id.clone(), tell);
        self.tell(ToHost::Engine(order));
        let host = self.clone();
        let hold = Arc::new(link::Link { host, id });
        Far { heard, hold }
    }

    /// Keeps the port of this server open, so that who calls while it restarts waits.
    pub fn hold_port(&self, address: String, port: OwnedFd) {
        let _ = self.say.send((ToHost::Port { address }, Some(port)));
    }

    pub fn is_gone(&self) -> bool {
        *self.closed.borrow()
    }

    pub async fn spawn(&self, order: Order<'_>) -> io::Result<(Pty, Exit)> {
        let (tell, answer) = oneshot::channel();
        self.waiting
            .lock()
            .unwrap()
            .insert(order.id.to_owned(), tell);
        let env = crate::pty::own_env()
            .into_iter()
            .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
            .collect();
        self.tell(ToHost::Spawn(Spawn {
            id: order.id.to_owned(),
            shell: order.shell.to_owned(),
            cwd: order.cwd.to_owned(),
            cols: order.cols,
            rows: order.rows,
            env,
            note: order.note,
        }));
        tokio::time::timeout(Duration::from_secs(5), answer)
            .await?
            .map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))?
    }

    pub fn note(&self, id: &str, note: String) {
        self.tell(ToHost::Note {
            id: id.to_owned(),
            note,
        });
    }

    pub fn keep(&self, id: &str, output: &[u8]) {
        let output = STANDARD.encode(&output[output.len().saturating_sub(KEPT)..]);
        self.tell(ToHost::Keep {
            id: id.to_owned(),
            output,
        });
    }

    pub fn hang_up(&self, id: &str) {
        self.tell(ToHost::HangUp { id: id.to_owned() });
    }

    /// Waits until the host has heard everything. Without `keep` it ends all its shells.
    pub async fn leave(&self, keep: bool) {
        let _ = self.leaving.set(keep);
        if !keep {
            self.tell(ToHost::End);
        }
        self.tell(ToHost::Bye);
        let mut closed = self.closed.clone();
        let _ = tokio::time::timeout(Duration::from_secs(2), closed.wait_for(|gone| *gone)).await;
    }

    fn tell(&self, message: ToHost) {
        let _ = self.say.send((message, None));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::UnixListener;

    /// A host that says `last` when a shell is asked for, and what it hears after that.
    async fn told_after(last: &[u8]) -> Vec<String> {
        let folder = tempfile::tempdir().unwrap();
        let socket = folder.path().join("s");
        let listener = UnixListener::bind(&socket).unwrap();
        let fake = async {
            let (stream, _) = listener.accept().await.unwrap();
            let hello = ToServer::Hello { version: VERSION };
            send(&stream, &hello, None).await.unwrap();
            send(&stream, &ToServer::Ready, None).await.unwrap();
            let mut reader = Reader::default();
            let asked = reader.next::<ToHost>(&stream).await.unwrap();
            assert!(matches!(asked, Some(ToHost::Spawn(_))));
            stream.writable().await.unwrap();
            assert_eq!(stream.try_write(last).unwrap(), last.len());
            let mut heard = vec![];
            while let Ok(Some(message)) = reader.next::<ToHost>(&stream).await {
                heard.push(format!("{message:?}"));
                if heard.len() == 1 {
                    break;
                }
            }
            heard
        };
        let server = async {
            let (host, _) = Host::connect(&socket).await.unwrap();
            let order = Order {
                id: "trm_1",
                shell: "/bin/sh",
                cwd: "/",
                cols: 80,
                rows: 24,
                note: String::new(),
            };
            assert!(host.spawn(order).await.is_err());
            std::future::pending::<()>().await;
        };
        let both = async {
            tokio::select! {
                heard = fake => heard,
                () = server => vec![],
            }
        };
        let app = laravel::prelude::Application::configure()
            .try_create()
            .expect("application");
        let limit = Duration::from_secs(3);
        app.scope(async || tokio::time::timeout(limit, both).await)
            .await
            .expect("the host still waits for the server")
    }

    #[tokio::test]
    async fn a_shell_whose_terminal_did_not_arrive_is_hung_up() {
        let body = br#"{"op":"spawned","id":"trm_1","pid":1}"#;
        let mut frame = (body.len() as u32).to_be_bytes().to_vec();
        frame.extend(body);
        assert_eq!(told_after(&frame).await, [r#"HangUp { id: "trm_1" }"#]);
    }

    #[tokio::test]
    async fn a_host_that_cannot_be_understood_hears_that_the_server_is_gone() {
        assert_eq!(told_after(&u32::MAX.to_be_bytes()).await, [""; 0]);
    }
}
