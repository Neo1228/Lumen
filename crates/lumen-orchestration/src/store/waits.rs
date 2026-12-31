//! What each unfinished run waits on a person for, without replaying unchanged logs.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, PoisonError};

use super::Store;
use super::replay::Stamp;
use crate::error::OrchestrationError;
use crate::model::{Run, RunState, Task, TaskState};

/// The tasks of one run that stand still until a person acts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonWait {
    pub run_id: String,
    pub repo: Option<String>,
    pub tasks: Vec<String>,
    /// One of them waits for the budget to be raised.
    pub budget: bool,
    /// The driver quit: they go on once somebody resumes the run.
    pub resume: bool,
}

type Waits = HashMap<PathBuf, (Stamp, Option<PersonWait>)>;

static WAITS: LazyLock<Mutex<Waits>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// A review of a person's, a held result others wait for, a conflict or the budget.
fn waits_for_person(run: &Run, task: &Task) -> bool {
    let held = task.state == TaskState::Passed
        && task
            .result
            .as_ref()
            .is_some_and(|result| result.holds().is_some())
        && run
            .tasks
            .iter()
            .any(|other| other.state == TaskState::Pending && other.deps.contains(&task.id));
    let conflict = task.blocked.is_some() && !task.conflicts.is_empty();
    task.waits_for_person() || held || conflict || task.waits_for_budget()
}

fn wait_of(run: &Run) -> Option<PersonWait> {
    if run.state != RunState::Running {
        return None;
    }
    let waiting: Vec<&Task> = run
        .tasks
        .iter()
        .filter(|task| waits_for_person(run, task))
        .collect();
    (!waiting.is_empty()).then(|| PersonWait {
        run_id: run.meta.id.clone(),
        repo: run.meta.repo.clone(),
        budget: waiting.iter().any(|task| task.waits_for_budget()),
        resume: false,
        tasks: waiting.iter().map(|task| task.id.clone()).collect(),
    })
}

/// The tasks a resume would carry on: cut off, or ready for a driver that is not there.
fn resume_of(run: &Run) -> Option<PersonWait> {
    if run.state != RunState::Running || run.read_only {
        return None;
    }
    let left: Vec<String> = run
        .tasks
        .iter()
        .filter(|task| {
            !task.state.is_terminal()
                && (task.active_dispatch().is_some()
                    || task.gate_run.is_some()
                    || (task.state != TaskState::Pending
                        && task.blocked.is_none()
                        && !waits_for_person(run, task)))
        })
        .map(|task| task.id.clone())
        .collect();
    (!left.is_empty()).then(|| PersonWait {
        run_id: run.meta.id.clone(),
        repo: run.meta.repo.clone(),
        budget: false,
        resume: true,
        tasks: left,
    })
}

impl Store {
    /// Whether the driver of the run quit on purpose and nobody has driven it since. Asked on
    /// every look: neither changes the log.
    fn left_by_a_quit(&self, run_id: &str) -> bool {
        self.quit_marked(run_id) && !self.driver_held(run_id)
    }

    /// The unfinished runs that wait for a person, newest first: for an answer, or to be
    /// resumed after their driver quit. Cheap to ask often.
    #[must_use]
    pub fn person_waits(&self) -> Vec<PersonWait> {
        let Ok(ids) = self.list_run_ids() else {
            return Vec::new();
        };
        let mut known = WAITS.lock().unwrap_or_else(PoisonError::into_inner);
        let mut found = Vec::new();
        for id in ids {
            let Ok(path) = self.events_path(&id) else {
                continue;
            };
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            let stamp = Stamp::of(&meta);
            if known.get(&path).is_none_or(|(seen, _)| *seen != stamp) {
                // What a resume would carry on is kept too: whether one is due is asked below.
                let both = |run: &Run| wait_of(run).or_else(|| resume_of(run));
                let wait = match self.inspect_run(&id, both) {
                    Ok(wait) => wait,
                    // Unusable until it changes.
                    Err(OrchestrationError::Corrupt(_) | OrchestrationError::Full(_)) => None,
                    Err(_) => continue,
                };
                known.insert(path.clone(), (stamp, wait));
            }
            let wait = known.get(&path).and_then(|(_, wait)| wait.as_ref());
            found.extend(
                wait.filter(|wait| !wait.resume || self.left_by_a_quit(&id))
                    .cloned(),
            );
        }
        found
    }
}
