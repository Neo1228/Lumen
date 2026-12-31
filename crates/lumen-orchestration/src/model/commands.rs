//! Who wrote the commands a task's gates run. A planning agent's run only after a person has
//! seen them: they are programs started on this computer.

use serde::{Deserialize, Serialize};

use super::{GateSpec, OrchestrationConfig, Run, Task};
use crate::check::command_line;

/// Where a task's gate commands and agent name came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandOrigin {
    /// A person's settings, plan file or command line. Runs written before the mark are too.
    #[default]
    Person,
    /// A planning or working agent; its commands wait for a person.
    Agent,
    /// An agent's, and a person has said yes.
    Approved,
}

impl CommandOrigin {
    #[must_use]
    pub const fn is_person(&self) -> bool {
        matches!(self, Self::Person)
    }
}

/// Every command the gates would run, each as one line.
#[must_use]
pub fn command_lines(gates: &[GateSpec]) -> Vec<String> {
    gates
        .iter()
        .flat_map(|gate| match gate {
            GateSpec::Tests { command } => vec![command.as_slice()],
            GateSpec::Spec(spec) => spec
                .criteria
                .iter()
                .map(|criterion| criterion.check.as_slice())
                .collect(),
            GateSpec::Review { .. } => Vec::new(),
        })
        .filter(|command| !command.is_empty())
        .map(command_line)
        .collect()
}

/// The commands of an agent's plan that are not the settings' own test command.
#[must_use]
pub fn planner_commands(gates: &[GateSpec], config: &OrchestrationConfig) -> Vec<String> {
    let own = command_line(&config.test_command);
    let mut lines = command_lines(gates);
    lines.retain(|line| *line != own);
    lines
}

impl Task {
    /// The commands that wait for a person's yes.
    #[must_use]
    pub fn unapproved_commands(&self, config: &OrchestrationConfig) -> Vec<String> {
        if self.command_origin != CommandOrigin::Agent {
            return Vec::new();
        }
        planner_commands(&self.gates, config)
    }
}

impl Run {
    /// The commands of unfinished tasks that wait for a person's yes, by task id.
    #[must_use]
    pub fn unapproved_commands(&self) -> Vec<(String, String)> {
        self.tasks
            .iter()
            .filter(|task| !task.state.is_terminal())
            .flat_map(|task| {
                task.unapproved_commands(&self.meta.config)
                    .into_iter()
                    .map(|line| (task.id.clone(), line))
            })
            .collect()
    }
}
