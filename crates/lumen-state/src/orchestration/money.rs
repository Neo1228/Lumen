//! What a run's agents cost, and adding to a budget that stopped it.

use lumen_orchestration::BUDGET_REACHED;
use lumen_orchestration::model::{Task, TaskState};
use lumen_orchestration::store::Store;

use crate::State;
use crate::status::StatusMessage;

/// What one press adds: five dollars, in millionths.
pub const ORCHESTRATION_BUDGET_STEP: u64 = 5_000_000;

/// Whether `task` does not start because the run's budget is used up.
#[must_use]
pub fn orchestration_out_of_budget(task: &Task) -> bool {
    matches!(task.state, TaskState::Pending | TaskState::Ready)
        && (task.error.as_deref() == Some(BUDGET_REACHED)
            || task
                .blocked
                .as_ref()
                .is_some_and(|blocked| blocked.reason == BUDGET_REACHED))
}

impl State {
    /// Add [`ORCHESTRATION_BUDGET_STEP`] to the shown run's budget and lift the holds money
    /// put on its tasks. A driven run goes on by itself; another offers Resume.
    pub fn orchestration_add_budget(&mut self) {
        let Some(run) = self.orchestration_view_run() else {
            return;
        };
        let id = run.meta.id.clone();
        let held: Vec<String> = run
            .tasks
            .iter()
            .filter(|task| task.blocked.is_some() && orchestration_out_of_budget(task))
            .map(|task| task.id.clone())
            .collect();
        let added = Store::new(self.data_dir()).add_budget(&id, ORCHESTRATION_BUDGET_STEP);
        let lifted = added.and_then(|()| {
            held.iter()
                .try_for_each(|task| self.orchestration_engine().retry(&id, task).map(drop))
        });
        self.status = match lifted {
            Ok(()) => StatusMessage::success(lumen_i18n::tr("orchestration.budget.added")),
            Err(err) => StatusMessage::error(err.to_string()),
        };
        self.orchestration_refresh();
    }
}
