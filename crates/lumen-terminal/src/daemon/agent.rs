//! The app side of the daemon's agent sessions: start or join an agent that speaks over pipes,
//! read its lines, write to it, and end it.
//!
//! Closing the connection ([`AgentControl::close`], or the app going away) leaves the agent
//! running. Its environment travels only over the authenticated socket and is never written to
//! disk.

use std::io::{self, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use super::PersistTarget;
use super::client::{Connected, Failure, connect, ensure};
use super::proto::{
    self, Frame, LineKind, MAX_LINE, PIPE_PROTO_VERSION, PipeInfo, PipeSpec, Request, Response,
    line_chunk,
};
use super::transport::{self, Stream};

/// A daemon that does not take input for this long is treated as gone.
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

/// The program of a new agent session.
pub struct AgentProgram<'a> {
    pub cwd: &'a Path,
    pub program: &'a str,
    pub args: &'a [String],
    /// The whole environment of the agent.
    pub env: &'a [(String, String)],
}

impl std::fmt::Debug for AgentProgram<'_> {
    /// Variable values hold tokens: only their names are printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = self.env.iter().map(|(name, _)| name.as_str()).collect();
        f.debug_struct("AgentProgram")
            .field("program", &self.program)
            .field("env", &names)
            .finish_non_exhaustive()
    }
}

/// One thing an agent session reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentEvent {
    /// A line of the session. `client` marks one an earlier client wrote to the agent; only the
    /// history holds those.
    Line { client: bool, text: String },
    /// A line too long to keep was dropped here.
    Oversized { bytes: usize },
    /// The history ends; what follows is live.
    Live,
    /// The agent ended.
    Exit { code: Option<i32>, stderr: String },
}

/// A joined agent session.
#[derive(Debug)]
pub struct AgentSession {
    /// Process id of the agent.
    pub pid: u32,
    /// What an earlier client asked the daemon to keep.
    pub note: Option<String>,
    /// Older lines are missing from the history.
    pub truncated: bool,
    pub events: AgentEvents,
    pub control: AgentControl,
}

/// The reading half of a session.
pub struct AgentEvents(Stream);

impl std::fmt::Debug for AgentEvents {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentEvents").finish_non_exhaustive()
    }
}

impl AgentEvents {
    /// Block for the next event; `None` once the connection is gone.
    pub fn next_event(&mut self) -> Option<AgentEvent> {
        let mut line = Vec::new();
        loop {
            match proto::read_frame(&mut self.0).ok()? {
                Frame::Line(payload) => {
                    let (kind, last, bytes) = line_chunk(&payload).ok()?;
                    if line.len() + bytes.len() > MAX_LINE {
                        return None;
                    }
                    line.extend_from_slice(bytes);
                    if !last {
                        continue;
                    }
                    let text = String::from_utf8_lossy(&line).into_owned();
                    return Some(match kind {
                        LineKind::Agent => AgentEvent::Line {
                            client: false,
                            text,
                        },
                        LineKind::Client => AgentEvent::Line { client: true, text },
                        LineKind::Oversized => AgentEvent::Oversized {
                            bytes: text.parse().unwrap_or(0),
                        },
                    });
                }
                Frame::Json(body) => match serde_json::from_slice::<Response>(&body) {
                    Ok(Response::PipeLive) => return Some(AgentEvent::Live),
                    Ok(Response::PipeExit { code, stderr }) => {
                        return Some(AgentEvent::Exit { code, stderr });
                    }
                    _ => {}
                },
                Frame::Output(_) | Frame::Input(_) => {}
            }
        }
    }
}

/// The writing half of a session: what is written goes to the agent's standard input, a line at
/// a time.
pub struct AgentControl(Stream);

impl std::fmt::Debug for AgentControl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentControl").finish_non_exhaustive()
    }
}

impl AgentControl {
    /// Keep everything said so far for as long as the session lives.
    pub fn pin(&mut self) {
        let _ = proto::write_json(&mut self.0, &Request::PipePin);
    }

    /// Hand `note` to the next client of this session.
    pub fn keep_note(&mut self, note: &str) {
        let _ = proto::write_json(
            &mut self.0,
            &Request::PipeNote {
                note: note.to_owned(),
            },
        );
    }

    /// End the agent and forget the session.
    pub fn stop(&mut self) {
        let _ = proto::write_json(&mut self.0, &Request::Stop);
    }

    /// Leave the session; the agent goes on. Ends [`AgentEvents::next_event`] too.
    pub fn close(&mut self) {
        transport::close(&self.0);
    }
}

impl Write for AgentControl {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        proto::write_bytes(&mut self.0, true, buf)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Send `request` and turn the connection into the session it joins.
fn join(mut stream: Stream, request: &Request) -> Result<AgentSession, String> {
    let io = |err: io::Error| format!("daemon connection failed: {err}");
    proto::write_json(&mut stream, request).map_err(io)?;
    match proto::read_json::<Response>(&mut stream).map_err(io)? {
        Response::PipeAttached {
            pid,
            note,
            truncated,
        } => {
            stream.set_read_timeout(None).map_err(io)?;
            stream.set_write_timeout(Some(WRITE_TIMEOUT)).map_err(io)?;
            let writer = stream.try_clone().map_err(io)?;
            Ok(AgentSession {
                pid,
                note,
                truncated,
                events: AgentEvents(stream),
                control: AgentControl(writer),
            })
        }
        Response::Err { message } => Err(message),
        _ => Err("unexpected daemon reply".to_owned()),
    }
}

/// A daemon started before an update keeps its shells but holds no agent.
fn takes_agents(connected: &Connected) -> Result<(), String> {
    if connected.protocol < PIPE_PROTO_VERSION {
        return Err(format!(
            "the running daemon speaks protocol {} and holds no agents",
            connected.protocol
        ));
    }
    Ok(())
}

/// Start `program` as the agent session `target.key`, starting the daemon when none runs. An
/// error means nothing was started: no daemon, one of an unknown protocol or from before
/// agent sessions, or the key is held.
pub fn start(target: &PersistTarget, program: &AgentProgram<'_>) -> Result<AgentSession, String> {
    let connected = ensure(target)?;
    takes_agents(&connected)?;
    let spec = PipeSpec {
        key: target.key.clone(),
        cwd: program.cwd.to_string_lossy().into_owned(),
        program: program.program.to_owned(),
        args: program.args.to_vec(),
        env: program.env.to_vec(),
    };
    join(connected.stream, &Request::PipeSpawn(spec))
}

/// Become the client of the agent session `key`; refused while another client holds it.
pub fn attach(data_dir: &Path, key: &str) -> Result<AgentSession, String> {
    let connected = connect(data_dir).map_err(Failure::message)?;
    takes_agents(&connected)?;
    join(
        connected.stream,
        &Request::PipeAttach {
            key: key.to_owned(),
        },
    )
}

/// [`list`] once no client holds any of `keys`, or as it is after `within`: an app that is
/// quitting lets go of its agents a moment later. Blocks, so call it from a worker.
pub fn list_released(data_dir: &Path, keys: &[String], within: Duration) -> Vec<PipeInfo> {
    let deadline = Instant::now() + within;
    loop {
        let agents = list(data_dir).unwrap_or_default();
        let held = agents.iter().any(|a| a.attached && keys.contains(&a.key));
        if !held || Instant::now() >= deadline {
            return agents;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// End the agent session `key`, whoever holds it.
pub fn end(data_dir: &Path, key: &str) -> Result<(), String> {
    super::kill_session(data_dir, key)
}

/// The agent sessions of the running daemon (it is never started by this call).
pub fn list(data_dir: &Path) -> Result<Vec<PipeInfo>, String> {
    let mut connected = connect(data_dir).map_err(Failure::message)?;
    if connected.protocol < PIPE_PROTO_VERSION {
        return Ok(Vec::new());
    }
    match super::client::call(&mut connected.stream, &Request::Pipes)? {
        Response::Pipes { pipes } => Ok(pipes),
        _ => Err("unexpected daemon reply".to_owned()),
    }
}
