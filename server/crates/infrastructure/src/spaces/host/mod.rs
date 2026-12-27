//! The terminal host as the server sees it: it holds the shells while the server restarts.

mod launch;
mod serve;
mod wire;

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use tokio::net::UnixStream;
use tokio::sync::{mpsc, oneshot, watch};

use crate::pty::Pty;
pub use launch::Place;
pub use serve::serve;
use wire::{Reader, Spawn, ToHost, ToServer, VERSION, send};

/// How much output is kept for whoever looks next.
pub(super) const KEPT: usize = 256 * 1024;

type Waiting = Mutex<HashMap<String, oneshot::Sender<io::Result<(Pty, Exit)>>>>;

/// Tells when a shell ended, with its code if it is known.
pub type Exit = oneshot::Receiver<Option<i32>>;

pub struct Host {
    say: mpsc::UnboundedSender<ToHost>,
    waiting: Waiting,
    /// Dropped with the connection, so everyone who waits for an end hears that the host is gone.
    exits: Mutex<HashMap<String, oneshot::Sender<Option<i32>>>>,
    closed: watch::Receiver<bool>,
}

/// A shell that ran before this server.
pub struct Found {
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
                        exits.insert(id, tell);
                        inventory.running.push(Found {
                            note,
                            pty: Pty::adopt(reader.terminal()?, pid)?,
                            output: STANDARD.decode(output).unwrap_or_default(),
                            exit,
                        });
                    }
                    ToServer::Gone { note, code } => inventory.gone.push((note, code)),
                    ToServer::Ready => return Ok(()),
                    _ => (),
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(5), hello).await??;
        let (say, mut said) = mpsc::unbounded_channel::<ToHost>();
        let (gone, closed) = watch::channel(false);
        let host = Arc::new(Self {
            say,
            waiting: Mutex::default(),
            exits: Mutex::new(exits),
            closed,
        });
        let stream = Arc::new(stream);
        let writes = stream.clone();
        laravel::task::spawn(async move {
            while let Some(message) = said.recv().await {
                if send(&writes, &message, None).await.is_err() {
                    break;
                }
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
            if let Some(host) = listener.upgrade() {
                host.waiting.lock().unwrap().clear();
                host.exits.lock().unwrap().clear();
            }
            gone.send_replace(true);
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
                // Nobody waits for it any more, so nobody would ever see it.
                if !answer(&id, pty.map(|pty| (pty, exit))) {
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
            ToServer::Bye => return false,
            _ => (),
        }
        true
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
        if !keep {
            self.tell(ToHost::End);
        }
        self.tell(ToHost::Bye);
        let mut closed = self.closed.clone();
        let _ = tokio::time::timeout(Duration::from_secs(2), closed.wait_for(|gone| *gone)).await;
    }

    fn tell(&self, message: ToHost) {
        let _ = self.say.send(message);
    }
}
