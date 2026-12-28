//! An agent held by a host that outlives the app, so its turn goes on while the app is closed.
//!
//! The provider only speaks the protocol; the app supplies the host (the terminal daemon) through
//! [`AgentHost`] and hands it to a turn in its [`AgentSession`](crate::AgentSession). The host
//! is a pipe: it keeps the lines both sides wrote and never answers the agent itself.

use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

/// What to start in the host.
#[derive(Clone, PartialEq, Eq)]
pub struct AgentLaunch {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    /// The whole environment of the agent. It may hold API keys: a host must keep it off disk.
    pub env: Vec<(String, String)>,
}

impl std::fmt::Debug for AgentLaunch {
    /// Only the names of the variables are printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = self.env.iter().map(|(name, _)| name.as_str()).collect();
        f.debug_struct("AgentLaunch")
            .field("program", &self.program)
            .field("env", &names)
            .finish_non_exhaustive()
    }
}

/// One thing a hosted agent reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostedEvent {
    /// A line the agent wrote.
    Agent(String),
    /// A line an earlier run of the app wrote to the agent; only the history holds those.
    Client(String),
    /// A line too long to keep was dropped.
    Oversized { bytes: usize },
    /// The history ends; what follows is live.
    Live,
    /// The agent ended.
    Exit { code: Option<i32>, stderr: String },
}

/// The writing side of a hosted agent: what is written goes to its standard input.
pub trait HostedControl: Write + Send {
    /// Keep everything said so far for as long as the session lives.
    fn pin(&mut self);
    /// Keep `note` for the client that joins next.
    fn keep_note(&mut self, note: &str);
    /// End the agent and forget the session.
    fn stop(&mut self);
    /// Leave the agent running. The reading side ends too.
    fn close(&mut self);
}

/// A joined hosted agent.
pub struct HostedAgent {
    /// What [`HostedControl::keep_note`] left.
    pub note: Option<String>,
    /// Older lines are missing from the history.
    pub truncated: bool,
    /// Block for the next event; `None` once the host is gone.
    pub events: Box<dyn FnMut() -> Option<HostedEvent> + Send>,
    pub control: Box<dyn HostedControl>,
}

impl std::fmt::Debug for HostedAgent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostedAgent")
            .field("truncated", &self.truncated)
            .finish_non_exhaustive()
    }
}

/// Where agents can be held beyond the app's life.
pub trait AgentHost: Send + Sync {
    /// Start an agent under `key`. An error means nothing was started, and the turn runs in the
    /// app instead.
    fn start(&self, key: &str, launch: &AgentLaunch) -> Result<HostedAgent, String>;
    /// Join the agent under `key`; refused while another client holds it.
    fn attach(&self, key: &str) -> Result<HostedAgent, String>;
    /// End the agent under `key`, held or not.
    fn stop(&self, key: &str);
}

/// The host of one turn.
#[derive(Clone)]
pub struct HostLink {
    pub host: Arc<dyn AgentHost>,
    pub key: String,
    /// The agent already runs this turn: join it instead of starting one.
    pub reattach: bool,
}

impl std::fmt::Debug for HostLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostLink")
            .field("key", &self.key)
            .field("reattach", &self.reattach)
            .finish_non_exhaustive()
    }
}
