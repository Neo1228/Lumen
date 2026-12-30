//! What a planned task would run, read by the person before Go: each gate command, whose it
//! is and how risky, and an agent that is not the default.

use lumen_orchestration::model::{
    GateSpec, OrchestrationConfig, TaskSpec, command_lines, planner_commands,
};
use lumen_orchestration::{OrchestrationError, Orchestrator};
use lumen_provider::approval_risk::{ApprovalRisk, classify};

use super::start::Phase;
use crate::State;
use crate::status::StatusMessage;

/// One command a planned task's gates run.
#[derive(Debug)]
pub struct PlanCommand {
    pub line: String,
    /// The planning agent wrote it; it is not the settings' test command.
    pub planner: bool,
    pub risk: Option<ApprovalRisk>,
}

/// What one planned task brings besides its instructions.
#[derive(Debug, Default)]
pub struct PlanTaskReview {
    /// The agent it names, when that is not the default worker.
    pub agent: Option<String>,
    pub commands: Vec<PlanCommand>,
}

pub(super) fn review(tasks: &[TaskSpec], config: &OrchestrationConfig) -> Vec<PlanTaskReview> {
    tasks
        .iter()
        .map(|task| {
            let planner = planner_commands(&task.gates, config);
            let agent = task.agent.trim();
            PlanTaskReview {
                agent: (!agent.is_empty() && agent != config.worker_agent.program)
                    .then(|| agent.to_owned()),
                commands: command_lines(&task.gates)
                    .into_iter()
                    .map(|line| PlanCommand {
                        planner: planner.contains(&line),
                        risk: classify("run_command", &line),
                        line,
                    })
                    .collect(),
            }
        })
        .collect()
}

/// Take out the command `index` counts to, in the order [`command_lines`] lists them: a tests
/// gate goes whole, a criterion keeps its text and then needs an approval.
fn remove_command(gates: &mut Vec<GateSpec>, index: usize) {
    let mut seen = 0;
    let mut hit = |command: &[String]| {
        if command.is_empty() {
            return false;
        }
        seen += 1;
        seen == index + 1
    };
    let mut gone = None;
    for (at, gate) in gates.iter_mut().enumerate() {
        match gate {
            GateSpec::Tests { command } => {
                if hit(command) {
                    gone = Some(at);
                }
            }
            GateSpec::Spec(spec) => {
                for criterion in &mut spec.criteria {
                    if hit(&criterion.check) {
                        criterion.check.clear();
                    }
                }
            }
            GateSpec::Review { .. } => {}
        }
    }
    if let Some(at) = gone {
        gates.remove(at);
    }
}

impl State {
    /// A person's yes for the commands of `tasks` of the shown run, the ones they were shown.
    pub fn orchestration_allow_commands(&mut self, tasks: &[String]) {
        self.orchestration_answer_commands(|engine, run| engine.approve_commands(run, tasks));
    }

    /// Take the waiting commands out of `tasks` of the shown run.
    pub fn orchestration_refuse_commands(&mut self, tasks: &[String]) {
        self.orchestration_answer_commands(|engine, run| engine.remove_commands(run, tasks));
    }

    fn orchestration_answer_commands(
        &mut self,
        answer: impl FnOnce(&mut Orchestrator, &str) -> Result<(), OrchestrationError>,
    ) {
        let Some(id) = self.orchestration_view_run().map(|run| run.meta.id.clone()) else {
            return;
        };
        if let Err(error) = answer(self.orchestration_engine(), &id) {
            self.status = StatusMessage::error(error.to_string());
        }
        self.orchestration_refresh();
    }

    /// Remove one of the planning agent's commands from planned task `task`.
    pub fn orchestration_remove_command(&mut self, task: usize, command: usize) {
        let config = self.orchestration_config();
        let form = &mut self.fleet.orchestration.start;
        let Phase::Review((tasks, _)) = &mut form.phase else {
            return;
        };
        if let Some(spec) = tasks.get_mut(task) {
            remove_command(&mut spec.gates, command);
            form.reviews = review(tasks, &config);
        }
    }
}
