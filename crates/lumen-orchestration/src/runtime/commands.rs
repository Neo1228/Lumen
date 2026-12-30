//! A planning agent's commands wait for a person: the engine runs none of them unseen.

use super::Orchestrator;
use crate::error::OrchestrationError;
use crate::model::{CommandOrigin, Event, GateSpec, OrchestrationConfig, Task, planner_commands};

/// How the hold on a task begins; the commands follow.
pub(super) const HOLD_COMMANDS: &str = "needs you: approve the planning agent's commands: ";

impl Orchestrator {
    /// Treat what is started or added from now on as an agent's: for a surface only agents
    /// and coordinators can reach.
    pub fn on_an_agents_behalf(&mut self) {
        self.author = CommandOrigin::Agent;
    }

    /// Hold the task while its commands wait; whether it does.
    pub(super) fn hold_for_commands(
        &self,
        run_id: &str,
        task: &Task,
    ) -> Result<bool, OrchestrationError> {
        let lines = task.unapproved_commands(&self.store.load_run(run_id)?.meta.config);
        if lines.is_empty() {
            return Ok(false);
        }
        let reason = format!("{HOLD_COMMANDS}{}", lines.join("; "));
        self.hold_back(run_id, &task.id, &reason, |_| {})?;
        Ok(true)
    }

    /// A person's yes for the commands of `tasks`, which are the ones they were shown: a task
    /// added since keeps waiting. Ask who calls before calling.
    pub fn approve_commands(
        &mut self,
        run_id: &str,
        tasks: &[String],
    ) -> Result<(), OrchestrationError> {
        self.decide_commands(run_id, tasks, |_, _| {})
    }

    /// A person's no: the waiting commands of `tasks` are taken out of their gates, and what
    /// is left of the gates applies. The settings' own test command stays.
    pub fn remove_commands(
        &mut self,
        run_id: &str,
        tasks: &[String],
    ) -> Result<(), OrchestrationError> {
        self.decide_commands(run_id, tasks, |task, config| {
            task.gates = without_planner_commands(&task.gates, config);
        })
    }

    fn decide_commands(
        &self,
        run_id: &str,
        tasks: &[String],
        change: impl Fn(&mut Task, &OrchestrationConfig),
    ) -> Result<(), OrchestrationError> {
        self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            let config = run.meta.config.clone();
            for id in tasks {
                let Some(task) = run.task_mut(id) else {
                    continue;
                };
                if task.command_origin != CommandOrigin::Agent {
                    continue;
                }
                change(task, &config);
                task.command_origin = CommandOrigin::Approved;
                if task
                    .blocked
                    .as_ref()
                    .is_some_and(|held| held.reason.starts_with(HOLD_COMMANDS))
                {
                    task.blocked = None;
                }
                store.append_event(run_id, &Event::TaskUpdated { task: task.clone() })?;
            }
            Ok(())
        })
    }
}

/// The gates without the commands a person has to say yes to. A criterion stays and loses its
/// check, so that it is judged; a tests gate goes.
fn without_planner_commands(gates: &[GateSpec], config: &OrchestrationConfig) -> Vec<GateSpec> {
    let waits = |gate: &GateSpec| !planner_commands(std::slice::from_ref(gate), config).is_empty();
    gates
        .iter()
        .filter(|gate| !(matches!(gate, GateSpec::Tests { .. }) && waits(gate)))
        .cloned()
        .map(|mut gate| {
            if waits(&gate)
                && let GateSpec::Spec(spec) = &mut gate
            {
                for criterion in &mut spec.criteria {
                    if criterion.check != config.test_command {
                        criterion.check.clear();
                    }
                }
            }
            gate
        })
        .collect()
}
