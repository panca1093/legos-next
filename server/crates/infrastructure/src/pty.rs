//! A program on a terminal of its own.

use std::ffi::OsString;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::unix::AsyncFd;
use tokio::process::Child;

use serde::Serialize;

use crate::process;

/// The size of a terminal, in characters.
#[derive(Clone, Copy, Serialize)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

pub struct Pty {
    fd: Mutex<Option<Arc<AsyncFd<OwnedFd>>>>,
    pid: i32,
}

impl Pty {
    pub fn spawn(
        shell: &Path,
        cwd: &Path,
        id: &str,
        size: Size,
        env: Vec<(OsString, OsString)>,
    ) -> io::Result<(Self, Child)> {
        Self::spawn_exec(
            shell.as_os_str(),
            &["-l".into()],
            cwd,
            size,
            env,
            &[("LEGOS_TERMINAL_ID", id.into())],
            false,
        )
    }

    pub fn spawn_exec(
        program: &std::ffi::OsStr,
        args: &[OsString],
        cwd: &Path,
        size: Size,
        env: Vec<(OsString, OsString)>,
        extra_env: &[(&str, OsString)],
        scrub: bool,
    ) -> io::Result<(Self, Child)> {
        let (mut master, mut slave) = (-1, -1);
        // libc takes `*mut winsize` on macOS and `*const winsize` on Linux; a raw pointer fits both.
        let mut win = window(size);
        unsafe {
            checked(libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::addr_of_mut!(win),
            ))?;
        }
        let (master, slave) =
            unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
        for fd in [&master, &slave] {
            unsafe { checked(libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC))? };
        }
        unsafe {
            checked(libc::fcntl(
                master.as_raw_fd(),
                libc::F_SETFL,
                libc::O_NONBLOCK,
            ))?
        };
        // AsyncFd owns a nonblocking master and it remains registered until the last PTY handle drops.
        let fd = unsafe { AsyncFd::register(master)? };
        // The environment is built here from nothing.
        let mut command = process::with_tokens(program);
        command
            .args(args)
            .current_dir(cwd)
            .env_clear()
            .envs(env)
            .env("TERM", "xterm-256color")
            .envs(extra_env.iter().map(|(key, value)| (key, value)))
            .stdin(Stdio::from(slave.try_clone()?))
            .stdout(Stdio::from(slave.try_clone()?))
            .stderr(Stdio::from(slave))
            .kill_on_drop(true);
        if scrub {
            process::scrub(&mut command, &process::gh_disabled());
        }
        // The shell needs its own session and controlling TTY for job control and signals.
        unsafe {
            command.pre_exec(|| {
                checked(libc::setsid())?;
                checked(libc::ioctl(libc::STDIN_FILENO, libc::TIOCSCTTY as _, 0))?;
                Ok(())
            });
        }
        let child = command.spawn()?;
        Ok((
            Self {
                fd: Mutex::new(Some(Arc::new(fd))),
                pid: child.id().unwrap() as i32,
            },
            child,
        ))
    }

    /// A terminal that another process opened, with the shell `pid` on it.
    pub fn adopt(master: OwnedFd, pid: i32) -> io::Result<Self> {
        // SAFETY: as above, the descriptor stays registered until its last handle drops.
        let fd = unsafe { AsyncFd::register(master)? };
        Ok(Self {
            fd: Mutex::new(Some(Arc::new(fd))),
            pid,
        })
    }

    pub fn pid(&self) -> i32 {
        self.pid
    }

    /// The open terminal, to pass on while this is alive.
    pub fn raw(&self) -> io::Result<i32> {
        Ok(self.master()?.as_raw_fd())
    }

    fn master(&self) -> io::Result<Arc<AsyncFd<OwnedFd>>> {
        self.fd
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| io::ErrorKind::BrokenPipe.into())
    }

    pub fn disconnect(&self) {
        self.fd.lock().unwrap().take();
    }

    pub async fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        let fd = self.master()?;
        loop {
            let mut ready = fd.readable().await?;
            if let Ok(result) = ready.try_io(|fd| unsafe {
                count(libc::read(
                    fd.as_raw_fd(),
                    buf.as_mut_ptr().cast(),
                    buf.len(),
                ))
            }) {
                return result;
            }
        }
    }

    pub async fn write(&self, mut bytes: &[u8]) -> io::Result<()> {
        let fd = self.master()?;
        while !bytes.is_empty() {
            let mut ready = fd.writable().await?;
            if let Ok(result) = ready.try_io(|fd| unsafe {
                count(libc::write(
                    fd.as_raw_fd(),
                    bytes.as_ptr().cast(),
                    bytes.len(),
                ))
            }) {
                let n = result?;
                if n == 0 {
                    return Err(io::ErrorKind::WriteZero.into());
                }
                bytes = &bytes[n..];
            }
        }
        Ok(())
    }

    pub fn resize(&self, size: Size) -> io::Result<()> {
        unsafe {
            checked(libc::ioctl(
                self.master()?.as_raw_fd(),
                libc::TIOCSWINSZ as _,
                &mut window(size),
            ))
        }
    }

    /// The process group that has the terminal now.
    pub fn foreground(&self) -> i32 {
        self.master()
            .map_or(-1, |fd| unsafe { libc::tcgetpgrp(fd.as_raw_fd()) })
    }

    /// A shell that edits its own line switches the line mode off while it waits at the prompt.
    pub fn line_mode(&self) -> bool {
        self.master().is_ok_and(|fd| {
            let mut mode = unsafe { std::mem::zeroed::<libc::termios>() };
            let read = unsafe { libc::tcgetattr(fd.as_raw_fd(), &mut mode) };
            read == 0 && mode.c_lflag & libc::ICANON != 0
        })
    }

    pub fn hang_up(&self) -> ProcessGroups {
        let groups = ProcessGroups([self.pid, self.foreground()]);
        groups.signal(libc::SIGHUP);
        groups
    }
}

pub struct ProcessGroups([i32; 2]);

impl ProcessGroups {
    fn signal(&self, signal: i32) -> bool {
        let [shell, foreground] = self.0;
        let signal_group = |group: i32| unsafe { libc::kill(-group, signal) == 0 };
        let shell_alive = shell > 0 && signal_group(shell);
        let foreground_alive = foreground > 0 && foreground != shell && signal_group(foreground);
        shell_alive || foreground_alive
    }

    pub async fn wait_or_kill(mut self, child: &mut Child, pty: &Pty) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        if tokio::time::timeout_at(deadline, child.wait())
            .await
            .is_ok()
        {
            if self.0[1] == self.0[0] {
                self.0[1] = 0;
            }
            self.0[0] = 0;
            while self.signal(0) && tokio::time::Instant::now() < deadline {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            if self.signal(0) {
                self.signal(libc::SIGKILL);
            }
            self.0 = [0, 0];
            pty.disconnect();
            return;
        }
        self.signal(libc::SIGKILL);
        self.0 = [0, 0];
        // macOS may defer reaping the session leader until the PTY master closes.
        pty.disconnect();
        let _ = child.wait().await;
    }
}

impl Drop for ProcessGroups {
    fn drop(&mut self) {
        self.signal(libc::SIGKILL);
    }
}

/// The environment of this process, as far as a shell may see it.
pub fn own_env() -> Vec<(OsString, OsString)> {
    std::env::vars_os()
        .filter(|(key, _)| shell_env(key))
        .collect()
}

fn shell_env(key: &OsString) -> bool {
    let key = key.to_string_lossy();
    !((key.starts_with("LEGOS_") || key.starts_with("MCP_") || key.starts_with("STUDIO_"))
        && ["TOKEN", "SECRET", "PASSWORD", "KEY"]
            .iter()
            .any(|part| key.contains(part)))
}

fn window(size: Size) -> libc::winsize {
    libc::winsize {
        ws_col: size.cols,
        ws_row: size.rows,
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

fn checked(result: i32) -> io::Result<()> {
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn count(result: isize) -> io::Result<usize> {
    usize::try_from(result).map_err(|_| io::Error::last_os_error())
}
