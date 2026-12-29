//! An agent CLI whose executable changed since it was last allowed is held back until the user
//! looks at the change (`lumen_agents::pins`).

use std::path::{Path, PathBuf};

use lumen_agents::pins::{self, Change, Check};

use crate::State;
use crate::i18n::Arg;
use crate::status::StatusMessage;

/// A held launch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentChange {
    pub agent_id: &'static str,
    pub name: &'static str,
    pub change: Change,
}

/// The file `program` names, looked up on `PATH` when it is a bare name.
fn located(program: &str) -> Option<PathBuf> {
    let path = Path::new(program);
    if path.components().count() > 1 {
        return path.is_file().then(|| path.to_path_buf());
    }
    lumen_common::proc::find_on_path(program, &lumen_common::proc::login_env::var_os("PATH")?)
}

impl State {
    /// The launch waiting for the user to allow a changed executable.
    pub fn agent_change(&self) -> Option<&AgentChange> {
        self.fleet.agent_launch.changed.as_ref()
    }

    /// True when `program` must not be started now: it changed, or the pins cannot be read.
    pub(crate) fn hold_changed_agent(
        &mut self,
        agent_id: &'static str,
        name: &'static str,
        program: &str,
    ) -> bool {
        // A missing program is the launch's own error.
        let Some(path) = located(program) else {
            return false;
        };
        let path = std::path::absolute(&path).unwrap_or(path);
        match pins::check(&self.host.data_dir, &path) {
            Ok(Check::Pinned | Check::Unchanged) => false,
            Ok(Check::Changed(change)) => {
                self.fleet.agent_launch.changed = Some(AgentChange {
                    agent_id,
                    name,
                    change: *change,
                });
                true
            }
            Err(why) => {
                self.status = StatusMessage::error(why);
                true
            }
        }
    }

    /// Scene seed: a held launch, without touching any program.
    pub(crate) fn scene_agent_changed(&mut self) {
        let binary = |digit: &str, version: &str| pins::Binary {
            sha256: digit.repeat(32),
            version: Some(version.to_owned()),
            resolved: PathBuf::from("/usr/local/lib/agents/versions").join(version),
        };
        self.fleet.agent_launch.changed = Some(AgentChange {
            agent_id: "claude",
            name: "Claude",
            change: Change {
                path: PathBuf::from("/usr/local/bin/claude"),
                old: binary("1f", "2.1.0"),
                new: binary("9c", "2.1.3"),
            },
        });
    }

    /// Allow the changed executable and, when the held launch can be repeated, start it.
    pub fn allow_agent_change(&mut self) {
        let Some(held) = self.fleet.agent_launch.changed.take() else {
            return;
        };
        if let Err(why) = pins::approve(&self.host.data_dir, &held.change) {
            self.status = StatusMessage::error(why);
            return;
        }
        if !self.repeat_held_launch(held.agent_id) {
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "agents.changed.allowed",
                &[("name", Arg::Str(held.name))],
            ));
        }
    }

    pub fn dismiss_agent_change(&mut self) {
        self.fleet.agent_launch.changed = None;
    }
}
