//! The host: starts shells and holds their terminals, so that they outlive the server.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use tokio::net::{UnixListener, UnixStream};
use tokio::process::Child;
use tokio::sync::{Mutex, Notify, watch};
use tokio::task::JoinSet;

use super::KEPT;
use super::wire::{Reader, Spawn, ToHost, ToServer, VERSION, send};
use crate::pty::{Pty, Size};

struct Held {
    pty: Arc<Pty>,
    note: String,
    output: Arc<Mutex<VecDeque<u8>>>,
    hang_up: Arc<Notify>,
    /// Somebody closed it, so no later server hears of it.
    ending: bool,
}

impl Held {
    fn end(&mut self) {
        self.ending = true;
        self.hang_up.notify_one();
    }
}

type Shells = JoinSet<(String, Option<i32>)>;

fn keep(output: &mut VecDeque<u8>, bytes: &[u8]) {
    output.extend(bytes);
    let extra = output.len().saturating_sub(KEPT);
    output.drain(..extra);
}

/// Holds the output as long as it reads: whoever gets the lock knows that this has stopped.
async fn drain(pty: &Pty, output: &Mutex<VecDeque<u8>>) {
    let mut output = output.lock().await;
    let mut part = vec![0; 64 * 1024];
    while let Ok(count @ 1..) = pty.read(&mut part).await {
        keep(&mut output, &part[..count]);
    }
}

/// Waits for the shell to end. It reads the terminal only while no server does.
async fn watch_over(
    mut child: Child,
    pty: Arc<Pty>,
    output: Arc<Mutex<VecDeque<u8>>>,
    hang_up: Arc<Notify>,
    mut alone: watch::Receiver<bool>,
) -> Option<i32> {
    let mut finished = false;
    loop {
        let reads = *alone.borrow_and_update() && !finished;
        tokio::select! {
            biased;
            () = hang_up.notified() => {
                pty.hang_up().wait_or_kill(&mut child, &pty).await;
                return None;
            }
            status = child.wait() => {
                if reads {
                    let _ = tokio::time::timeout(Duration::from_millis(250), drain(&pty, &output)).await;
                }
                return status.ok().and_then(|status| status.code());
            }
            _ = alone.changed() => (),
            () = drain(&pty, &output), if reads => finished = true,
        }
    }
}

fn start(spawn: &Spawn, alone: &watch::Sender<bool>, shells: &mut Shells) -> io::Result<Held> {
    let env: Vec<_> = spawn
        .env
        .iter()
        .map(|(k, v)| (k.into(), v.into()))
        .collect();
    let size = Size {
        cols: spawn.cols,
        rows: spawn.rows,
    };
    let (pty, child) = Pty::spawn(
        Path::new(&spawn.shell),
        Path::new(&spawn.cwd),
        &spawn.id,
        size,
        env,
    )?;
    let held = Held {
        pty: Arc::new(pty),
        note: spawn.note.clone(),
        output: Arc::default(),
        hang_up: Arc::default(),
        ending: false,
    };
    let ended = watch_over(
        child,
        held.pty.clone(),
        held.output.clone(),
        held.hang_up.clone(),
        alone.subscribe(),
    );
    let id = spawn.id.clone();
    shells.spawn(async move { (id, ended.await) });
    Ok(held)
}

/// One server, from its hello until it is gone.
async fn attend(
    stream: &UnixStream,
    held: &mut HashMap<String, Held>,
    gone: &mut Vec<(String, Option<i32>)>,
    shells: &mut Shells,
    alone: &watch::Sender<bool>,
) -> io::Result<()> {
    send(stream, &ToServer::Hello { version: VERSION }, None).await?;
    let mut reader = Reader::default();
    for (id, shell) in held.iter().filter(|(_, shell)| !shell.ending) {
        let Ok(terminal) = shell.pty.raw() else {
            continue;
        };
        let output = shell.output.lock().await.make_contiguous().to_vec();
        let running = ToServer::Running {
            id: id.clone(),
            pid: shell.pty.pid(),
            note: shell.note.clone(),
            output: STANDARD.encode(output),
        };
        send(stream, &running, Some(terminal)).await?;
    }
    for (note, code) in &*gone {
        let (note, code) = (note.clone(), *code);
        send(stream, &ToServer::Gone { note, code }, None).await?;
    }
    send(stream, &ToServer::Ready, None).await?;
    gone.clear();
    for shell in held.values() {
        shell.output.lock().await.clear();
    }
    loop {
        tokio::select! {
            Some(Ok((id, code))) = shells.join_next(), if !shells.is_empty() => {
                held.remove(&id);
                send(stream, &ToServer::Exited { id, code }, None).await?;
            }
            message = reader.next::<ToHost>(stream) => match message? {
                None => return Ok(()),
                Some(ToHost::Spawn(spawn)) => match start(&spawn, alone, shells) {
                    Ok(shell) => {
                        let spawned = ToServer::Spawned { id: spawn.id.clone(), pid: shell.pty.pid() };
                        let terminal = shell.pty.raw()?;
                        held.insert(spawn.id, shell);
                        send(stream, &spawned, Some(terminal)).await?;
                    }
                    Err(_) => send(stream, &ToServer::Refused { id: spawn.id }, None).await?,
                },
                Some(ToHost::Note { id, note }) => {
                    if let Some(shell) = held.get_mut(&id) {
                        shell.note = note;
                    }
                }
                Some(ToHost::Keep { id, output }) => {
                    if let Some(shell) = held.get(&id) {
                        keep(&mut *shell.output.lock().await, &STANDARD.decode(output).unwrap_or_default());
                    }
                }
                Some(ToHost::HangUp { id }) => {
                    if let Some(shell) = held.get_mut(&id) {
                        shell.end();
                    }
                }
                Some(ToHost::End) => held.values_mut().for_each(Held::end),
                Some(ToHost::Bye) => return send(stream, &ToServer::Bye, None).await,
            },
        }
    }
}

/// Runs until no shell is left and no server is there.
pub async fn serve(socket: &Path) -> io::Result<()> {
    if UnixStream::connect(socket).await.is_ok() {
        return Err(io::ErrorKind::AddrInUse.into());
    }
    let _ = std::fs::remove_file(socket);
    // Only for the socket: the shells inherit what stands here.
    // SAFETY: umask cannot fail, and no other thread makes files yet.
    let usual = unsafe { libc::umask(0o077) };
    let listener = UnixListener::bind(socket);
    unsafe { libc::umask(usual) };
    let listener = listener?;
    let (alone, _) = watch::channel(true);
    let (mut held, mut gone, mut shells) = (HashMap::new(), vec![], Shells::new());
    // SAFETY: getuid cannot fail.
    let me = unsafe { libc::getuid() };
    let mut first = true;
    while first || !shells.is_empty() {
        let next = async {
            tokio::select! {
                accepted = listener.accept() => accepted.ok().map(|(stream, _)| stream),
                Some(Ok((id, code))) = shells.join_next(), if !shells.is_empty() => {
                    if let Some(Held { note, ending: false, .. }) = held.remove(&id) {
                        gone.push((note, code));
                    }
                    None
                }
                () = tokio::time::sleep(Duration::from_secs(30)), if first => {
                    first = false;
                    None
                }
            }
        };
        let Some(stream) = next.await else {
            continue;
        };
        if stream.peer_cred().is_ok_and(|peer| peer.uid() == me) {
            first = false;
            alone.send_replace(false);
            let _ = attend(&stream, &mut held, &mut gone, &mut shells, &alone).await;
            alone.send_replace(true);
        }
    }
    std::fs::remove_file(socket)
}
