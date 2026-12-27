//! The host: starts shells and engines and holds them, so that they outlive the server.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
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
use super::engines::Engines;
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

/// What goes on without a server, besides the shells.
#[derive(Default)]
struct Rest {
    engines: Engines,
    port: Option<(String, OwnedFd)>,
}

const UNCLAIMED: Duration = Duration::from_secs(600);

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
    Rest { engines, port }: &mut Rest,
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
    for engine in engines.found() {
        send(stream, &engine, None).await?;
    }
    if let Some((address, port)) = port {
        let address = address.clone();
        send(stream, &ToServer::Port { address }, Some(port.as_raw_fd())).await?;
    }
    send(stream, &ToServer::Ready, None).await?;
    for line in engines.unsaved() {
        send(stream, &line, None).await?;
    }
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
            event = engines.next() => {
                let told = event.and_then(|(id, event)| engines.take_in(id, event));
                if let Some(told) = told {
                    send(stream, &told, None).await?;
                }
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
                Some(ToHost::Engine(order)) => engines.start(order),
                Some(ToHost::Say { id, line, answers, note }) => engines.say(&id, line, answers, note),
                Some(ToHost::Rest { id }) => engines.rest(&id),
                Some(ToHost::Saved { id, upto }) => engines.saved(&id, upto),
                Some(ToHost::Port { address }) => *port = Some((address, reader.terminal()?)),
                Some(ToHost::HangUp { id }) => {
                    engines.let_go(&id);
                    if let Some(shell) = held.get_mut(&id) {
                        shell.end();
                    }
                }
                Some(ToHost::End) => {
                    held.values_mut().for_each(Held::end);
                    engines.let_all_go();
                    *port = None;
                }
                Some(ToHost::Bye) => return send(stream, &ToServer::Bye, None).await,
            },
        }
    }
}

/// Runs until nothing is left to hold and no server is there.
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
    let mut rest = Rest::default();
    let mut first = true;
    while first || !shells.is_empty() || !rest.engines.is_empty() {
        let idle = shells.is_empty() && !rest.engines.work();
        let next = async {
            tokio::select! {
                accepted = listener.accept() => accepted.ok().map(|(stream, _)| stream),
                Some(Ok((id, code))) = shells.join_next(), if !shells.is_empty() => {
                    if let Some(Held { note, ending: false, .. }) = held.remove(&id) {
                        gone.push((note, code));
                    }
                    None
                }
                event = rest.engines.next() => {
                    if let Some((id, event)) = event {
                        rest.engines.take_in(id, event);
                    }
                    None
                }
                // Turns that ended, but no server came for them.
                () = tokio::time::sleep(UNCLAIMED), if idle && !first => {
                    rest.engines.let_all_go();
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
            let _ = attend(
                &stream,
                &mut held,
                &mut gone,
                &mut shells,
                &alone,
                &mut rest,
            )
            .await;
            rest.engines.left_alone();
            alone.send_replace(true);
        }
    }
    std::fs::remove_file(socket)
}
