//! What the server and the terminal host say to each other: length, JSON, and sometimes an open terminal.

use std::collections::VecDeque;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

use serde::{Deserialize, Serialize};
use tokio::io::Interest;
use tokio::net::UnixStream;

/// Raise it when an older host would misread the server, or the reverse.
pub const VERSION: u32 = 2;
/// A line of an engine, with every character escaped.
const LARGEST: usize = 64 * 1024 * 1024;

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ToHost {
    Spawn(Spawn),
    Engine(EngineOrder),
    /// A line for an engine. `answers` is the number of the line that asked; it is answered once.
    Say {
        id: String,
        line: String,
        answers: Option<u64>,
        /// The turn that begins with this line.
        note: Option<String>,
    },
    /// The turn of an engine is over.
    Rest {
        id: String,
    },
    /// The server has these lines in its database.
    Saved {
        id: String,
        upto: u64,
    },
    /// Comes with the open port of the server.
    Port {
        address: String,
    },
    /// What the host keeps for the next server, without looking at it.
    Note {
        id: String,
        note: String,
    },
    /// Output that the server had, for the next one. It comes before what the host reads later.
    Keep {
        id: String,
        output: String,
    },
    HangUp {
        id: String,
    },
    /// Hangs up everything.
    End,
    Bye,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct EngineOrder {
    pub id: String,
    pub program: String,
    pub args: Vec<String>,
    pub cwd: String,
    pub env: Vec<(String, String)>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Spawn {
    pub id: String,
    pub shell: String,
    pub cwd: String,
    pub cols: u16,
    pub rows: u16,
    pub env: Vec<(String, String)>,
    pub note: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ToServer {
    Hello {
        version: u32,
    },
    /// Comes with the open terminal.
    Running {
        id: String,
        pid: i32,
        note: String,
        output: String,
    },
    /// Ended while no server was there.
    Gone {
        note: String,
        code: Option<i32>,
    },
    /// An engine that works on a turn.
    Engine {
        id: String,
        note: String,
    },
    /// Comes with the port that the last server had open.
    Port {
        address: String,
    },
    /// All that ran is told. What engines said meanwhile follows.
    Ready,
    Said {
        id: String,
        number: u64,
        line: String,
        answered: bool,
        /// When the host read it, in milliseconds. A host of an earlier version does not say.
        at: Option<i64>,
    },
    /// What an engine wrote to its error output.
    Complained {
        id: String,
        text: String,
    },
    EngineEnded {
        id: String,
        at: Option<i64>,
    },
    /// Comes with the open terminal.
    Spawned {
        id: String,
        pid: i32,
    },
    Refused {
        id: String,
    },
    Exited {
        id: String,
        code: Option<i32>,
    },
    Bye,
}

pub async fn send(
    stream: &UnixStream,
    message: &impl Serialize,
    fd: Option<RawFd>,
) -> io::Result<()> {
    let body = serde_json::to_vec(message)?;
    let mut frame = (body.len() as u32).to_be_bytes().to_vec();
    frame.extend(body);
    let (mut sent, mut fd) = (0, fd);
    while sent < frame.len() {
        stream.writable().await?;
        let written = stream.try_io(Interest::WRITABLE, || {
            send_part(stream.as_raw_fd(), &frame[sent..], fd)
        });
        match written {
            Ok(count) => (sent, fd) = (sent + count, None),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => (),
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Reads whole messages. Open terminals arrive in the order of the messages that name them.
#[derive(Default)]
pub struct Reader {
    bytes: VecDeque<u8>,
    fds: VecDeque<OwnedFd>,
}

impl Reader {
    /// `None` when the other side is gone. Cancel safe: what arrived stays here.
    pub async fn next<M: for<'a> Deserialize<'a>>(
        &mut self,
        stream: &UnixStream,
    ) -> io::Result<Option<M>> {
        loop {
            if self.bytes.len() >= 4 {
                let length: Vec<u8> = self.bytes.range(..4).copied().collect();
                let length =
                    u32::from_be_bytes([length[0], length[1], length[2], length[3]]) as usize;
                if length > LARGEST {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                if self.bytes.len() >= 4 + length {
                    self.bytes.drain(..4);
                    let body: Vec<u8> = self.bytes.drain(..length).collect();
                    return Ok(Some(serde_json::from_slice(&body)?));
                }
            }
            stream.readable().await?;
            let mut part = [0; 64 * 1024];
            match stream.try_io(Interest::READABLE, || {
                receive_part(stream.as_raw_fd(), &mut part)
            }) {
                Ok((0, _)) => return Ok(None),
                Ok((count, fds)) => {
                    self.bytes.extend(&part[..count]);
                    self.fds.extend(fds);
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => (),
                Err(error) if error.kind() == io::ErrorKind::ConnectionReset => return Ok(None),
                Err(error) => return Err(error),
            }
        }
    }

    pub fn terminal(&mut self) -> io::Result<OwnedFd> {
        self.fds
            .pop_front()
            .ok_or_else(|| io::ErrorKind::InvalidData.into())
    }
}

/// Room for a few descriptors, aligned as the system wants it.
type Control = [u64; 16];

fn message(part: &mut libc::iovec, control: &mut Control) -> libc::msghdr {
    // SAFETY: all zeros is a valid empty header.
    let mut header: libc::msghdr = unsafe { std::mem::zeroed() };
    header.msg_iov = part;
    header.msg_iovlen = 1;
    header.msg_control = control.as_mut_ptr().cast();
    header.msg_controllen = std::mem::size_of::<Control>() as _;
    header
}

fn send_part(socket: RawFd, bytes: &[u8], fd: Option<RawFd>) -> io::Result<usize> {
    let mut part = libc::iovec {
        iov_base: bytes.as_ptr().cast_mut().cast(),
        iov_len: bytes.len(),
    };
    let mut control: Control = [0; 16];
    let mut header = message(&mut part, &mut control);
    let size = std::mem::size_of::<RawFd>() as u32;
    // SAFETY: the control buffer is aligned and larger than one descriptor needs, and both buffers outlive the call.
    let sent = unsafe {
        match fd {
            Some(fd) => {
                header.msg_controllen = libc::CMSG_SPACE(size) as _;
                let item = libc::CMSG_FIRSTHDR(&header);
                (*item).cmsg_level = libc::SOL_SOCKET;
                (*item).cmsg_type = libc::SCM_RIGHTS;
                (*item).cmsg_len = libc::CMSG_LEN(size) as _;
                libc::CMSG_DATA(item).cast::<RawFd>().write_unaligned(fd);
            }
            None => (header.msg_control, header.msg_controllen) = (std::ptr::null_mut(), 0),
        }
        libc::sendmsg(socket, &header, 0)
    };
    usize::try_from(sent).map_err(|_| io::Error::last_os_error())
}

fn receive_part(socket: RawFd, bytes: &mut [u8]) -> io::Result<(usize, Vec<OwnedFd>)> {
    let mut part = libc::iovec {
        iov_base: bytes.as_mut_ptr().cast(),
        iov_len: bytes.len(),
    };
    let mut control: Control = [0; 16];
    let mut header = message(&mut part, &mut control);
    // SAFETY: both buffers outlive the call, and the headers are walked with the macros of the system.
    unsafe {
        let count = usize::try_from(libc::recvmsg(socket, &mut header, 0))
            .map_err(|_| io::Error::last_os_error())?;
        let mut fds = vec![];
        let mut item = libc::CMSG_FIRSTHDR(&header);
        while !item.is_null() {
            if (*item).cmsg_level == libc::SOL_SOCKET && (*item).cmsg_type == libc::SCM_RIGHTS {
                let length = (*item).cmsg_len as usize - libc::CMSG_LEN(0) as usize;
                for at in 0..length / std::mem::size_of::<RawFd>() {
                    let fd = libc::CMSG_DATA(item)
                        .cast::<RawFd>()
                        .add(at)
                        .read_unaligned();
                    libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
                    fds.push(OwnedFd::from_raw_fd(fd));
                }
            }
            item = libc::CMSG_NXTHDR(&header, item);
        }
        Ok((count, fds))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host goes on running over an update, and a server over a downgrade.
    #[test]
    fn the_time_of_a_line_is_optional_on_both_sides() {
        for (old, new) in [
            (
                r#"{"op":"said","id":"e","number":1,"line":"x","answered":false}"#,
                r#"{"op":"said","id":"e","number":1,"line":"x","answered":false,"at":7}"#,
            ),
            (
                r#"{"op":"engine_ended","id":"e"}"#,
                r#"{"op":"engine_ended","id":"e","at":7}"#,
            ),
        ] {
            let at = |text| match serde_json::from_str(text).expect("read") {
                ToServer::Said { at, .. } | ToServer::EngineEnded { at, .. } => at,
                other => panic!("{other:?}"),
            };
            assert_eq!((at(old), at(new)), (None, Some(7)));
        }
        // What an earlier server reads of a later host: it does not know `at`.
        #[derive(Deserialize)]
        #[serde(tag = "op", rename_all = "snake_case")]
        enum Earlier {
            EngineEnded { id: String },
        }
        let Earlier::EngineEnded { id } =
            serde_json::from_str(r#"{"op":"engine_ended","id":"e","at":7}"#).expect("read");
        assert_eq!(id, "e");
    }
}
