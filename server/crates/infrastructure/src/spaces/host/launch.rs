//! Finds the host program and starts it apart from the server.

use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use sha2::{Digest, Sha256};

use super::{Host, Inventory};
use crate::process::std_without_tokens;

/// One job per data folder, so that two servers never share a host.
fn label(data: &Path) -> String {
    format!(
        "dev.legos.studio.terminals.{}",
        short_hash(data.as_os_str().as_encoded_bytes())
    )
}

fn short_hash(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

const PROGRAM: &str = "Contents/MacOS/legos-host";

/// Where the host runs, and what starts it.
pub struct Place {
    data: PathBuf,
    /// The bundle inside the Mac app, or a plain program in tests.
    source: PathBuf,
    label: String,
}

impl Place {
    /// `None` when there is no host program, as outside the Mac app. The server then holds its terminals itself.
    pub fn find(data: &Path) -> Option<Self> {
        let source = std::env::var_os("STUDIO_HOST")
            .map(PathBuf::from)
            .or_else(|| {
                let exe = std::env::current_exe().ok()?;
                Some(exe.parent()?.parent()?.join("Helpers/Legos Host.app"))
            })
            .filter(|source| source.exists())?;
        // The system takes about a hundred bytes for the path of a socket.
        if data.as_os_str().len() > 90 {
            return None;
        }
        Some(Self {
            data: data.to_owned(),
            source,
            label: label(data),
        })
    }

    #[cfg(test)]
    pub fn of_test(data: &Path) -> Self {
        Self {
            data: data.to_owned(),
            source: "/usr/bin/false".into(),
            label: String::new(),
        }
    }

    fn socket(&self) -> PathBuf {
        self.data.join("host.sock")
    }

    fn port(&self) -> PathBuf {
        self.data.join("host.port")
    }

    /// Written down, because a host that hangs cannot be asked what it holds.
    pub fn note_port(&self, address: &str) {
        if let Err(error) = std::fs::write(self.port(), address) {
            eprintln!("host: the port could not be noted: {error}");
        }
    }

    pub fn holds_port(&self, address: &str) -> bool {
        std::fs::read_to_string(self.port()).is_ok_and(|held| held == address)
    }

    pub async fn running(&self) -> io::Result<(Arc<Host>, Inventory)> {
        Host::connect(&self.socket()).await
    }

    /// Ends a host that takes a connection and says nothing. It may hold the port of the server.
    pub async fn end_silent(&self) {
        let Ok(stream) = tokio::net::UnixStream::connect(self.socket()).await else {
            return;
        };
        if let Some(pid) = stream.peer_cred().ok().and_then(|peer| peer.pid())
            && pid > 0
        {
            // SAFETY: only a signal to the program at the other end of our own socket.
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
        let _ = tokio::time::timeout(Duration::from_secs(2), stream.readable()).await;
    }

    /// A host for new shells. One that still runs is one that this server lost: it is used again, without
    /// what it holds, because those terminals were shown as ended.
    pub async fn start(&self) -> io::Result<Arc<Host>> {
        if let Ok((host, lost)) = self.running().await {
            lost.running
                .iter()
                .for_each(|shell| host.hang_up(&shell.id));
            // Their turns were shown as failed.
            lost.engines.iter().for_each(|(_, far)| far.hold.let_go());
            return Ok(host);
        }
        if self.source.is_dir() {
            self.start_bundle()?;
        } else {
            let mut command = std_without_tokens(&self.source);
            command.arg(self.socket()).stdin(Stdio::null());
            command.stdout(Stdio::null()).stderr(Stdio::null());
            // SAFETY: setsid may run between fork and exec.
            unsafe {
                command.pre_exec(|| {
                    libc::setsid();
                    Ok(())
                });
            }
            let mut child = command.spawn()?;
            std::thread::spawn(move || child.wait());
        }
        for _ in 0..100 {
            if let Ok((host, _)) = self.running().await {
                return Ok(host);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        Err(io::ErrorKind::TimedOut.into())
    }

    /// Runs a copy outside the app. macOS takes the folder permissions from a program whose app is
    /// replaced, but not from a copy with the same signature.
    fn start_bundle(&self) -> io::Result<()> {
        let run = |program: &str, args: &[&std::ffi::OsStr]| {
            std_without_tokens(program).args(args).output()
        };
        // SAFETY: getuid cannot fail.
        let domain = format!("gui/{}", unsafe { libc::getuid() });
        let service = format!("{domain}/{}", self.label);
        let state = run("/bin/launchctl", &["print".as_ref(), service.as_ref()])?;
        if state.status.success() {
            if String::from_utf8_lossy(&state.stdout).contains("\tstate = running") {
                return Err(io::Error::other("a host runs that does not answer"));
            }
            run("/bin/launchctl", &["bootout".as_ref(), service.as_ref()])?;
        }
        let name = short_hash(&std::fs::read(self.source.join(PROGRAM))?);
        let folder = self.data.join("host");
        let copy = folder.join(&name).join("Legos Host.app");
        if !copy.exists() {
            // No host runs, so nothing uses an older copy.
            let _ = std::fs::remove_dir_all(&folder);
            let new = folder.join("new");
            std::fs::create_dir_all(&new)?;
            let to = new.join("Legos Host.app");
            let copied = run(
                "/bin/cp",
                &["-Rc".as_ref(), self.source.as_ref(), to.as_ref()],
            )?;
            if !copied.status.success() {
                return Err(io::Error::other("could not copy the terminal host"));
            }
            std::fs::rename(new, folder.join(&name))?;
        }
        let xml = |path: &Path| {
            let text = path.display().to_string();
            text.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        };
        let (label, program, socket) = (&self.label, xml(&copy.join(PROGRAM)), xml(&self.socket()));
        let job = folder.join("job.plist");
        std::fs::write(
            &job,
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict><key>Label</key><string>{label}</string>\
<key>ProgramArguments</key><array><string>{program}</string><string>{socket}</string></array>\
<key>AssociatedBundleIdentifiers</key><string>com.legos.studio</string>\
<key>ProcessType</key><string>Interactive</string><key>RunAtLoad</key><true/></dict></plist>\n"
            ),
        )?;
        let started = run(
            "/bin/launchctl",
            &["bootstrap".as_ref(), domain.as_ref(), job.as_ref()],
        )?;
        if !started.status.success() {
            let why = String::from_utf8_lossy(&started.stderr).trim().to_owned();
            return Err(io::Error::other(why));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::net::UnixStream;

    use super::super::fake::in_app;
    use super::super::serve;
    use super::super::wire::{EngineOrder, ToHost, send};
    use super::{Place, label};

    /// The server lost its connection and showed the turn as failed.
    #[tokio::test]
    async fn an_engine_of_a_lost_connection_does_not_work_on_unseen() {
        let folder = tempfile::tempdir().unwrap();
        let place = Place::of_test(folder.path());
        let mark = folder.path().join("pid");
        let server = async {
            let stream = loop {
                if let Ok(stream) = UnixStream::connect(place.socket()).await {
                    break stream;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            };
            let order = EngineOrder {
                id: "eng_1".into(),
                program: "/bin/sh".into(),
                args: vec!["-c".into(), "echo $$ > pid; exec /bin/sleep 300".into()],
                cwd: folder.path().display().to_string(),
                env: vec![],
            };
            let task = ToHost::Say {
                id: "eng_1".into(),
                line: "go".into(),
                answers: None,
                note: Some("msg_1".into()),
            };
            send(&stream, &ToHost::Engine(order), None).await.unwrap();
            send(&stream, &task, None).await.unwrap();
            let pid = loop {
                let text = std::fs::read_to_string(&mark).unwrap_or_default();
                if let Ok(pid) = text.trim().parse::<i32>() {
                    break pid;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            };
            drop(stream);
            let _host = place.start().await.unwrap();
            // SAFETY: signal 0 only asks whether it is there.
            while unsafe { libc::kill(pid, 0) } == 0 {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        let socket = place.socket();
        let both = async {
            tokio::select! {
                ended = serve(&socket) => panic!("the host ended: {ended:?}"),
                () = server => (),
            }
        };
        in_app(tokio::time::timeout(Duration::from_secs(5), both))
            .await
            .expect("the engine works on");
    }

    #[test]
    fn each_data_folder_has_a_job_of_its_own() {
        let label = |data: &str| label(data.as_ref());
        assert_eq!(label("/a/.legos"), label("/a/.legos"));
        assert_ne!(label("/a/.legos"), label("/a/.legos-try"));
    }
}
