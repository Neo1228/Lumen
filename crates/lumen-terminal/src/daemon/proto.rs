//! Wire format of the terminal daemon socket.
//!
//! Every message is one frame: `u32` big-endian payload length, one tag byte, the payload. Terminal
//! bytes travel raw (`OUTPUT`, `INPUT`); everything else is a JSON [`Request`] or [`Response`].

// Only the daemon's client and server speak the protocol.
#![cfg_attr(
    not(any(unix, windows)),
    allow(dead_code, reason = "only the daemon client and server use these")
)]

use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize};

/// Version of this protocol. It is part of the socket file name, so daemons of different
/// protocol versions never talk to each other's clients.
pub(crate) const PROTO_VERSION: u32 = 1;
/// Largest accepted payload; a bigger frame means a corrupt or hostile peer.
const MAX_FRAME: usize = 4 << 20;
/// Terminal bytes per `OUTPUT` / `INPUT` frame.
pub(crate) const CHUNK: usize = 64 * 1024;

const TAG_JSON: u8 = 1;
const TAG_OUTPUT: u8 = 2;
const TAG_INPUT: u8 = 3;

/// What to run in a new session.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SpawnSpec {
    pub(crate) key: String,
    pub(crate) cwd: String,
    pub(crate) program: String,
    pub(crate) args: Vec<String>,
    pub(crate) env: Vec<(String, String)>,
    pub(crate) rows: u16,
    pub(crate) cols: u16,
    pub(crate) scrollback: Option<usize>,
    /// Take the place of a session of the same key even while a client is attached to it.
    #[serde(default)]
    pub(crate) replace: bool,
}

impl std::fmt::Debug for SpawnSpec {
    /// Variable values hold tokens: only their names are printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = self.env.iter().map(|(name, _)| name.as_str()).collect();
        f.debug_struct("SpawnSpec")
            .field("key", &self.key)
            .field("program", &self.program)
            .field("env", &names)
            .finish_non_exhaustive()
    }
}

/// One session as `List` reports it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub key: String,
    pub pid: Option<u32>,
    pub rows: u16,
    pub cols: u16,
    pub exited: bool,
    pub attached: bool,
}

/// What an attach tells the client about the session it joined.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct AttachInfo {
    pub(crate) pid: u32,
    pub(crate) rows: u16,
    pub(crate) cols: u16,
    pub(crate) title: Option<String>,
    pub(crate) cwd: Option<String>,
}

/// Client to daemon. Before a session is joined each request gets one [`Response`]; after
/// `Spawn` / `Attach` the connection carries `OUTPUT`, `INPUT` and the stream messages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub(crate) enum Request {
    Hello {
        proto: u32,
        build: String,
        token: String,
    },
    Spawn(SpawnSpec),
    Attach {
        key: String,
        rows: u16,
        cols: u16,
    },
    List,
    Kill {
        key: String,
    },
    /// Stop every session and exit.
    Shutdown,
    /// Refuse new sessions and exit once none is left.
    Retire,
    /// Stream: resize the session.
    Resize {
        rows: u16,
        cols: u16,
    },
    /// Stream: end the session (the explicit close of a tab).
    Stop,
}

/// Daemon to client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub(crate) enum Response {
    Hello {
        proto: u32,
        build: String,
        pid: u32,
        sessions: usize,
    },
    Ok,
    Err {
        message: String,
    },
    Attached(AttachInfo),
    Sessions {
        sessions: Vec<SessionInfo>,
    },
    /// Stream: whether a foreground job other than the shell owns the terminal.
    Busy {
        busy: bool,
    },
    /// Stream: the shell ended. Sent after its last output.
    Exit {
        code: u32,
        signal: Option<String>,
    },
    /// Stream: another client took the session over.
    Detached,
}

/// One decoded frame.
#[derive(Debug)]
pub(crate) enum Frame {
    Json(Vec<u8>),
    Output(Vec<u8>),
    Input(Vec<u8>),
}

fn write_frame(out: &mut (impl Write + ?Sized), tag: u8, payload: &[u8]) -> io::Result<()> {
    let len = u32::try_from(payload.len())
        .ok()
        .filter(|len| usize::try_from(*len).is_ok_and(|len| len <= MAX_FRAME))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "frame too large"))?;
    let mut head = [0u8; 5];
    head[..4].copy_from_slice(&len.to_be_bytes());
    head[4] = tag;
    out.write_all(&head)?;
    out.write_all(payload)?;
    out.flush()
}

pub(crate) fn write_json(
    out: &mut (impl Write + ?Sized),
    message: &impl Serialize,
) -> io::Result<()> {
    let body = serde_json::to_vec(message)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    write_frame(out, TAG_JSON, &body)
}

/// Send terminal bytes from the daemon (`input` false) or to it (`input` true), split into
/// frames of at most [`CHUNK`].
pub(crate) fn write_bytes(
    out: &mut (impl Write + ?Sized),
    input: bool,
    bytes: &[u8],
) -> io::Result<()> {
    let tag = if input { TAG_INPUT } else { TAG_OUTPUT };
    for chunk in bytes.chunks(CHUNK) {
        write_frame(out, tag, chunk)?;
    }
    Ok(())
}

pub(crate) fn read_frame(input: &mut impl Read) -> io::Result<Frame> {
    let mut head = [0u8; 5];
    input.read_exact(&mut head)?;
    let len = usize::try_from(u32::from_be_bytes([head[0], head[1], head[2], head[3]]))
        .unwrap_or(usize::MAX);
    if len > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "frame too large",
        ));
    }
    let mut payload = vec![0u8; len];
    input.read_exact(&mut payload)?;
    match head[4] {
        TAG_JSON => Ok(Frame::Json(payload)),
        TAG_OUTPUT => Ok(Frame::Output(payload)),
        TAG_INPUT => Ok(Frame::Input(payload)),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unknown frame tag",
        )),
    }
}

/// Read the next frame and decode it as a JSON message.
pub(crate) fn read_json<T: for<'de> Deserialize<'de>>(input: &mut impl Read) -> io::Result<T> {
    match read_frame(input)? {
        Frame::Json(body) => serde_json::from_slice(&body)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err)),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "expected a control message",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip_and_reject_oversize_and_unknown_tags() {
        let mut wire = Vec::new();
        assert!(write_json(&mut wire, &Request::List).is_ok());
        assert!(write_bytes(&mut wire, false, b"abc").is_ok());
        let mut reader = wire.as_slice();
        assert_eq!(read_json::<Request>(&mut reader).ok(), Some(Request::List));
        assert!(matches!(read_frame(&mut reader), Ok(Frame::Output(bytes)) if bytes == b"abc"));

        let mut huge = Vec::new();
        huge.extend_from_slice(&u32::MAX.to_be_bytes());
        huge.push(TAG_OUTPUT);
        assert!(read_frame(&mut huge.as_slice()).is_err());
        assert!(read_frame(&mut [0, 0, 0, 0, 9].as_slice()).is_err());
    }
}
