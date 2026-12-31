//! Loading the gates of a workspace and asking what they cover.

use std::path::Path;
use std::time::Duration;

use lumen_common::trust::{self, Access, Kind};

use super::parse::{declares_gates, parse};
use super::pinned::Pinned;
use super::store::{marked, remember};
use super::{HookGate, PRE_TOOL_EVENT};
use crate::hooks;

impl HookGate {
    /// The gates `cwd`'s hook file declares, when that file is trusted.
    #[must_use]
    pub fn load(data_dir: &Path, cwd: &Path) -> Self {
        let broken = |reason: &str| Self {
            workspace: cwd.to_path_buf(),
            gates: Vec::new(),
            data_dir: data_dir.to_path_buf(),
            broken: Some(format!(
                "the gate hooks of {folder} cannot be applied: {reason}. Every tool call is \
                 refused until the user, with that folder open, reviews .lumen/hooks.json (/hooks \
                 trust) or withdraws the trust (/hooks untrust, or `lumen worktree trust --repo \
                 {folder} --hooks --untrust`)",
                folder = cwd.display()
            )),
        };
        let file = hooks::hooks_file(cwd);
        match trust::read(data_dir, cwd, Kind::Hooks, &[file]) {
            Ok(Access::Trusted(files)) => {
                let text = files.first().map_or("", |(_, text)| text.as_str());
                match parse(text) {
                    Some(mut gates) => {
                        for gate in gates.iter_mut().filter(|g| g.event == PRE_TOOL_EVENT) {
                            gate.pinned = Pinned::of(cwd, &gate.command);
                        }
                        remember(data_dir, cwd, !gates.is_empty());
                        Self {
                            workspace: cwd.to_path_buf(),
                            gates,
                            broken: None,
                            data_dir: data_dir.to_path_buf(),
                        }
                    }
                    None if declares_gates(text) => broken("the hook file is not valid"),
                    None => Self::default(),
                }
            }
            Ok(Access::Pending(_)) if marked(data_dir, cwd) => {
                broken("the hook file changed since it was trusted")
            }
            Ok(Access::NoConfig) if marked(data_dir, cwd) => broken("the hook file was removed"),
            Err(error) if marked(data_dir, cwd) => broken(&error),
            _ => Self::default(),
        }
    }

    /// Keep only the gates that can restrict a call without running anything in its folder: the
    /// ones a linked worktree takes over from the main checkout.
    #[must_use]
    pub fn restrictions_only(mut self) -> Self {
        self.gates.retain(|gate| gate.event == PRE_TOOL_EVENT);
        self
    }

    /// Whether every call has to be screened before it runs.
    #[must_use]
    pub fn screens_calls(&self) -> bool {
        self.broken.is_some() || self.gates.iter().any(|gate| gate.event == PRE_TOOL_EVENT)
    }

    /// Whether `event` has anything to run or refuse.
    #[must_use]
    pub fn has(&self, event: &str) -> bool {
        (self.broken.is_some() && event == PRE_TOOL_EVENT)
            || self.gates.iter().any(|gate| gate.event == event)
    }

    /// Whether there is anything to enforce.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.broken.is_some() || !self.gates.is_empty()
    }

    /// The longest one event may take, for hosts that need to say how long they will wait.
    #[must_use]
    pub fn timeout_of(&self, event: &str) -> Duration {
        self.gates
            .iter()
            .filter(|gate| gate.event == event)
            .map(|gate| gate.timeout)
            .sum()
    }

    /// The gate commands, so the files they run can be protected.
    pub fn commands(&self) -> impl Iterator<Item = &str> {
        self.gates.iter().map(|gate| gate.command.as_str())
    }

    /// The workspace these gates belong to.
    #[must_use]
    pub fn workspace(&self) -> &Path {
        &self.workspace
    }
}
