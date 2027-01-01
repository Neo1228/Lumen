//! One client connection on the daemon side: handshake, one-shot requests, then the stream of
//! an attached session.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use lumen_common::secrets::constant_time_eq;

use super::pipe;
use super::proto::{
    self, AttachInfo, Frame, PIPE_PROTO_VERSION, Request, Response, SessionInfo, SpawnSpec,
};
use super::server::{Hub, MAX_SESSIONS, Session, lock};
use super::transport::{self, Stream};
use crate::terminal::{TerminalConfig, TerminalSession};

/// A client has this long to say hello before the connection is dropped.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
/// A client that does not read for this long is treated as gone.
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
/// How often a stream checks the shell's state and whether it was taken over.
const POLL: Duration = Duration::from_millis(100);
const STATUS_EVERY: Duration = Duration::from_millis(250);
/// Output bytes coalesced into one write.
const BATCH: usize = 256 * 1024;
/// PTY reads queued for a client that is behind, each at most the reader's buffer. Once full the
/// PTY is not read, which pauses the program that prints.
const TAP_CHUNKS: usize = 256;

struct ConnGuard<'a>(&'a Hub);

impl<'a> ConnGuard<'a> {
    fn new(hub: &'a Hub) -> Self {
        hub.connections.fetch_add(1, Ordering::AcqRel);
        Self(hub)
    }
}

impl Drop for ConnGuard<'_> {
    fn drop(&mut self) {
        self.0.connections.fetch_sub(1, Ordering::AcqRel);
    }
}

fn reply(stream: &mut Stream, response: &Response) -> bool {
    proto::write_json(stream, response).is_ok()
}

fn failure(message: impl Into<String>) -> Response {
    Response::Err {
        message: message.into(),
    }
}

fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 128
        && key
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
}

/// Serve one client until it leaves.
pub(super) fn serve(hub: &Hub, mut stream: Stream) {
    let _guard = ConnGuard::new(hub);
    // The listener is non-blocking and macOS hands that flag on to accepted sockets.
    if transport::set_blocking(&stream).is_err() {
        return;
    }
    let _ = stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT));
    let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
    let Ok(Request::Hello { proto, token, .. }) = proto::read_json::<Request>(&mut stream) else {
        return;
    };
    if !constant_time_eq(token.as_bytes(), hub.token.as_bytes()) {
        let _ = reply(&mut stream, &failure("bad token"));
        return;
    }
    // Both sides use the older of the two protocols; a client that only knows the first
    // one accepts no other number.
    let spoken = proto.min(hub.config.protocol);
    let hello = Response::Hello {
        proto: spoken,
        build: env!("CARGO_PKG_VERSION").to_owned(),
        pid: std::process::id(),
        sessions: hub.session_count(),
    };
    if !reply(&mut stream, &hello) {
        return;
    }
    // After the handshake a client may idle between requests.
    let _ = stream.set_read_timeout(None);
    loop {
        let Ok(request) = proto::read_json::<Request>(&mut stream) else {
            return;
        };
        // A daemon of the first protocol cannot read these and hangs up.
        if hub.config.protocol < PIPE_PROTO_VERSION
            && matches!(
                request,
                Request::Pipes | Request::PipeSpawn(_) | Request::PipeAttach { .. }
            )
        {
            return;
        }
        let response = match request {
            Request::List => Response::Sessions {
                sessions: list(hub),
            },
            Request::Kill { key } => {
                kill(hub, &key);
                pipe::kill(hub, &key);
                Response::Ok
            }
            Request::Pipes => Response::Pipes {
                pipes: pipe::list(hub),
            },
            Request::PipeSpawn(spec) => {
                if !valid_key(&spec.key) {
                    failure("invalid session key")
                } else {
                    match pipe::start(hub, &spec) {
                        Ok(session) => {
                            pipe::serve(hub, &spec.key, &session, stream);
                            return;
                        }
                        Err(message) => failure(message),
                    }
                }
            }
            Request::PipeAttach { key } => match pipe::claim(hub, &key) {
                Ok(session) => {
                    pipe::serve(hub, &key, &session, stream);
                    return;
                }
                Err(message) => failure(message),
            },
            Request::Shutdown => {
                let ok = reply(&mut stream, &Response::Ok);
                hub.stop_all();
                let _ = ok;
                return;
            }
            Request::Retire => {
                hub.retiring.store(true, Ordering::Release);
                Response::Ok
            }
            Request::Spawn(spec) => {
                let (rows, cols) = (spec.rows, spec.cols);
                match create(hub, spec) {
                    Ok(session) => {
                        stream_session(hub, &session, rows, cols, stream);
                        return;
                    }
                    Err(message) => failure(message),
                }
            }
            Request::Attach { key, rows, cols } => {
                let found = lock(&hub.sessions).get(&key).cloned();
                match found {
                    Some(session) => {
                        stream_session(hub, &session, rows, cols, stream);
                        return;
                    }
                    None => failure(format!("no session {key}")),
                }
            }
            Request::Hello { .. }
            | Request::Resize { .. }
            | Request::Stop
            | Request::PipePin
            | Request::PipeNote { .. } => failure("unexpected request"),
        };
        if !reply(&mut stream, &response) {
            return;
        }
    }
}

fn list(hub: &Hub) -> Vec<SessionInfo> {
    let mut out: Vec<SessionInfo> = hub
        .held_sessions()
        .into_iter()
        .filter(|(_, session)| !session.stopped.load(Ordering::Acquire))
        .map(|(key, session)| {
            let term = lock(&session.term);
            SessionInfo {
                key,
                pid: term.process_id(),
                rows: term.rows(),
                cols: term.cols(),
                exited: term.exited,
                attached: session.attached.load(Ordering::Acquire),
            }
        })
        .collect();
    out.sort_by(|a, b| a.key.cmp(&b.key));
    out
}

fn kill(hub: &Hub, key: &str) {
    let found = lock(&hub.sessions).get(key).cloned();
    if let Some(session) = found {
        session.stopped.store(true, Ordering::Release);
        lock(&session.term).kill();
    }
}

/// Start the shell of `spec`, replacing a session of the same key nobody is attached to.
fn create(hub: &Hub, spec: SpawnSpec) -> Result<Arc<Session>, String> {
    if hub.retiring.load(Ordering::Acquire) {
        return Err("the daemon is retiring".to_owned());
    }
    if !valid_key(&spec.key) {
        return Err("invalid session key".to_owned());
    }
    // The session under the key when the request was checked: the spawn below runs unlocked.
    let seen;
    {
        let map = lock(&hub.sessions);
        seen = map.get(&spec.key).map(Arc::clone);
        match map.get(&spec.key) {
            Some(existing)
                if !spec.replace
                    && existing.attached.load(Ordering::Acquire)
                    && !existing.stopped.load(Ordering::Acquire) =>
            {
                return Err(format!("session {} is in use", spec.key));
            }
            None if map.len() >= MAX_SESSIONS => return Err("too many sessions".to_owned()),
            _ => {}
        }
    }
    let args: Vec<&str> = spec.args.iter().map(String::as_str).collect();
    let env: Vec<(&str, &str)> = spec
        .env
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    let config = TerminalConfig {
        scrollback: spec.scrollback,
        ..TerminalConfig::default()
    };
    let term = TerminalSession::spawn_inheriting(
        Path::new(&spec.cwd),
        &spec.program,
        &args,
        &spec.raw_env,
        &env,
        spec.rows,
        spec.cols,
        config,
    )?;
    let session = Arc::new(Session::new(term));
    // The old shell goes only now that its successor runs.
    let replaced = {
        let mut map = lock(&hub.sessions);
        let current = map.get(&spec.key);
        let taken = !spec.replace
            && current.is_some_and(|current| {
                !current.stopped.load(Ordering::Acquire)
                    && seen.as_ref().is_none_or(|seen| !Arc::ptr_eq(seen, current))
            });
        if taken || (current.is_none() && map.len() >= MAX_SESSIONS) {
            drop(map);
            lock(&session.term).kill();
            return Err(format!("session {} is in use", spec.key));
        }
        map.insert(spec.key, Arc::clone(&session))
    };
    if let Some(old) = replaced {
        old.stopped.store(true, Ordering::Release);
        lock(&old.term).kill();
    }
    Ok(session)
}

/// Join `session` and pump its output to the client until either side ends.
fn stream_session(hub: &Hub, session: &Arc<Session>, rows: u16, cols: u16, stream: Stream) {
    let mut out = stream;
    let (tap, output) = mpsc::sync_channel::<Vec<u8>>(TAP_CHUNKS);
    let (generation, info, replay, busy) = {
        // One lock for all of it: of two clients attaching at once, one owns both the number
        // and the tap.
        let mut term = lock(&session.term);
        let generation = session.generation.fetch_add(1, Ordering::AcqRel) + 1;
        let previous = std::mem::replace(&mut *lock(&session.client), out.try_clone().ok());
        // A client that stopped reading holds the PTY reader in its full queue: end its
        // connection, so that its stream drops the queue now.
        if let Some(previous) = previous {
            transport::close(&previous);
        }
        if rows > 0 && cols > 0 {
            term.resize(rows, cols);
        }
        let replay = term.attach_tap(tap);
        let info = AttachInfo {
            pid: term.process_id().unwrap_or(0),
            rows: term.rows(),
            cols: term.cols(),
            title: term.title(),
            cwd: term.reported_cwd(),
        };
        (generation, info, replay, term.foreground_busy())
    };
    session.attached.store(true, Ordering::Release);
    *lock(&session.detached_since) = None;
    let _ = out.set_write_timeout(Some(hub.config.write_timeout));
    let ready = proto::write_json(&mut out, &Response::Attached(info)).is_ok()
        && proto::write_bytes(&mut out, false, &replay).is_ok()
        && proto::write_json(&mut out, &Response::Busy { busy }).is_ok();
    let closed = Arc::new(AtomicBool::new(!ready));
    if ready && let Ok(read_half) = out.try_clone() {
        let session = Arc::clone(session);
        let worker_closed = Arc::clone(&closed);
        let spawned = thread::Builder::new()
            .name("lumen-ptyd-input".into())
            .spawn(move || read_client(&session, read_half, &worker_closed));
        if spawned.is_err() {
            closed.store(true, Ordering::Release);
        }
    } else {
        closed.store(true, Ordering::Release);
    }
    pump(hub, session, generation, &output, &mut out, &closed, busy);
    // Before any lock: a reader waiting on a full queue goes on as soon as this is gone.
    drop(output);
    if session.generation.load(Ordering::Acquire) == generation {
        lock(&session.term).detach_tap();
        lock(&session.client).take();
        session.attached.store(false, Ordering::Release);
        *lock(&session.detached_since) = Some(Instant::now());
    }
    transport::close(&out);
}

/// Apply what the client sends: input, resizes and the stop request.
fn read_client(session: &Session, mut stream: Stream, closed: &AtomicBool) {
    loop {
        match proto::read_frame(&mut stream) {
            Ok(Frame::Input(bytes)) => lock(&session.term).send(&bytes),
            Ok(Frame::Json(body)) => match serde_json::from_slice::<Request>(&body) {
                Ok(Request::Resize { rows, cols }) => lock(&session.term).resize(rows, cols),
                Ok(Request::Stop) => {
                    session.stopped.store(true, Ordering::Release);
                    lock(&session.term).kill();
                }
                _ => {}
            },
            Ok(Frame::Output(_) | Frame::Line(_)) => {}
            Err(_) => break,
        }
    }
    closed.store(true, Ordering::Release);
}

/// Send output frames, the busy flag and the exit report; end when the client left, the
/// session was taken over or ended, or the daemon stops.
fn pump(
    hub: &Hub,
    session: &Session,
    generation: u64,
    output: &Receiver<Vec<u8>>,
    out: &mut Stream,
    closed: &AtomicBool,
    mut busy: bool,
) {
    let mut last_status = Instant::now();
    loop {
        if closed.load(Ordering::Acquire) || hub.shutdown.load(Ordering::Acquire) {
            return;
        }
        if session.generation.load(Ordering::Acquire) != generation {
            let _ = proto::write_json(out, &Response::Detached);
            return;
        }
        // An explicit close: the client waits for this before it reuses the key.
        if session.stopped.load(Ordering::Acquire) {
            let _ = proto::write_json(
                out,
                &Response::Exit {
                    code: 0,
                    signal: None,
                },
            );
            return;
        }
        match output.recv_timeout(POLL) {
            Ok(mut bytes) => {
                while bytes.len() < BATCH {
                    match output.try_recv() {
                        Ok(more) => bytes.extend_from_slice(&more),
                        Err(_) => break,
                    }
                }
                if proto::write_bytes(out, false, &bytes).is_err() {
                    return;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if last_status.elapsed() < STATUS_EVERY {
            continue;
        }
        last_status = Instant::now();
        let (now_busy, exit) = {
            let term = lock(&session.term);
            let exit = term.exited.then(|| term.exit_info().cloned()).flatten();
            (term.foreground_busy(), exit)
        };
        if now_busy != busy {
            busy = now_busy;
            if proto::write_json(out, &Response::Busy { busy }).is_err() {
                return;
            }
        }
        if let Some(exit) = exit {
            drain(session, output, out);
            let _ = proto::write_json(
                out,
                &Response::Exit {
                    code: exit.code,
                    signal: exit.signal,
                },
            );
            return;
        }
    }
}

/// Send what the program printed before it exited. The exit can be known while its last bytes
/// still wait in the kernel behind a paused reader, so go on until end of file. A job the shell
/// left behind holds the PTY open: then stop at a quiet moment, or after [`WRITE_TIMEOUT`].
fn drain(session: &Session, output: &Receiver<Vec<u8>>, out: &mut Stream) {
    let deadline = Instant::now() + WRITE_TIMEOUT;
    while Instant::now() < deadline {
        // Read before the queue: the reader reports end of file after its last send.
        let ended = lock(&session.term).output_ended();
        let next = if ended {
            output.try_recv().ok()
        } else {
            output.recv_timeout(POLL).ok()
        };
        let Some(bytes) = next else {
            return;
        };
        if proto::write_bytes(out, false, &bytes).is_err() {
            return;
        }
    }
}
