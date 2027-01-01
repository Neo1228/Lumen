//! Making a task's worktree off the driver thread: a checkout of a large repository takes
//! minutes, and the other tasks go on meanwhile.

use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};

use lumen_workspace::plugins::v2::standalone;
use lumen_workspace::worktree_scan;

use super::Orchestrator;
use super::results::{Start, StartProblem, kept_worktree, new_worktree};
use crate::error::OrchestrationError;
use crate::model::{Event, Run, Task, TaskState};
use crate::quit::{self, Ticket};
use crate::store::Store;

/// What a task that waits for its checkout says.
const CREATING: &str = "creating the worktree";

#[derive(Debug)]
struct Creation {
    thread: JoinHandle<()>,
    /// Sent only when the worktree could not be made: a made one is recorded on its task.
    failed: Receiver<StartProblem>,
}

/// The worktrees being made, by run and task.
#[derive(Debug, Default)]
pub(super) struct Creations(
    HashMap<(String, String), Creation>,
    /// Held while git adds a worktree: two adds in one repository can trip over each other.
    Arc<Mutex<()>>,
);

impl Creations {
    /// Whether a worktree of the run is still being made.
    pub(super) fn any_of(&self, run_id: &str) -> bool {
        self.0
            .iter()
            .any(|((run, _), creation)| run == run_id && !creation.thread.is_finished())
    }
}

impl Orchestrator {
    /// The task's worktree once it exists; `None` while a thread makes it, and when none is
    /// started any more because this process quits. The driver never waits for git here. A
    /// cancel of the run or the task stops the checkout, and so does a quit; a stopped checkout
    /// leaves nothing behind.
    pub(super) fn worktree_for(
        &mut self,
        run: &Run,
        task: &Task,
    ) -> Option<Result<Start, StartProblem>> {
        let Some(repo) = run.meta.repo.clone() else {
            return Some(Ok(Start {
                dir: self.task_cwd(run, task),
                branch: String::new(),
                commit: None,
                conflicts: Vec::new(),
            }));
        };
        let key = (run.meta.id.clone(), task.id.clone());
        if let Some(creation) = self.creations.0.get(&key) {
            if !creation.thread.is_finished() {
                return None;
            }
            let failed = self.creations.0.remove(&key)?.failed.try_recv();
            if let Ok(problem) = failed {
                return Some(Err(problem));
            }
        }
        if let Some(start) = kept_worktree(Path::new(&repo), run, task) {
            return Some(Ok(start));
        }
        // Listed, so that a quit ends git instead of leaving it to write a folder nobody
        // records, beside which a resume would make a second one.
        let ticket = quit::enter_beside(self.store.data_dir())?;
        match self.spawn_creation(repo, run.clone(), task.clone(), ticket) {
            Ok(creation) => {
                self.creations.0.insert(key, creation);
                None
            }
            Err(error) => Some(Err(StartProblem::Other(error.to_string()))),
        }
    }

    fn spawn_creation(
        &self,
        repo: String,
        run: Run,
        task: Task,
        ticket: Ticket,
    ) -> Result<Creation, std::io::Error> {
        let (tx, rx) = mpsc::channel();
        // The thread that runs git ends it: there is no process of its own to list.
        ticket.waiting();
        let ticket = Arc::new(ticket);
        let store = self.store.clone();
        let lock = self.locks.get(&run.meta.id).cloned();
        let one_at_a_time = Arc::clone(&self.creations.1);
        let thread = thread::Builder::new()
            .name("orchestrate-worktree".to_owned())
            .spawn(move || {
                // The run stays this driver's while git writes for it.
                let _lock = lock;
                let (run_id, task_id) = (run.meta.id.clone(), task.id.clone());
                let watched = store.clone();
                let adding = one_at_a_time.lock().unwrap_or_else(PoisonError::into_inner);
                // Quitting while it waited for its turn: nothing was made, nothing is said.
                if ticket.stops() {
                    return;
                }
                let asked = Arc::clone(&ticket);
                let made = worktree_scan::cancellable(
                    move || asked.stops() || watched.cancel_requested(&run_id, &task_id),
                    || new_worktree(Path::new(&repo), &run, &task),
                );
                drop(adding);
                // Cut off by the quit: what git had made is taken back, and that is no failure
                // of the task.
                if made.is_err() && ticket.ended() {
                    return;
                }
                let problem = match made {
                    Ok(start) => {
                        let recorded = record(&store, &run.meta.id, &task.id, &start);
                        // Nothing is left that a quit has to wait for or end.
                        let quits = ticket.stops();
                        drop(ticket);
                        if !quits {
                            // The task starts once they know; what they report is in their log.
                            let _ = standalone::worktree_created(
                                store.data_dir(),
                                Path::new(&repo),
                                &start.dir,
                                &start.branch,
                            );
                        }
                        recorded
                            .err()
                            .map(|error| StartProblem::Other(error.to_string()))
                    }
                    Err(problem) => Some(problem),
                };
                if let Some(problem) = problem {
                    let _ = tx.send(problem);
                }
            })?;
        Ok(Creation { thread, failed: rx })
    }

    /// Say on a ready task that its worktree is being made.
    pub(super) fn wait_for_worktree(
        &self,
        run_id: &str,
        task_id: &str,
    ) -> Result<(), OrchestrationError> {
        self.note_waiting(run_id, task_id, CREATING)
    }

    /// Wait until no worktree of the run is being made; whether there was one. For a caller
    /// that ticks once and ends, and would otherwise start nothing.
    pub fn await_worktrees(&mut self, run_id: &str) -> bool {
        let waited = self.creations.any_of(run_id);
        while self.creations.any_of(run_id) {
            thread::sleep(std::time::Duration::from_millis(20));
        }
        waited
    }
}

/// Record a made worktree on its task, so that whoever drives the run next starts in it.
fn record(
    store: &Store,
    run_id: &str,
    task_id: &str,
    start: &Start,
) -> Result<(), OrchestrationError> {
    store.with_lock(|store| {
        let mut run = store.load_run(run_id)?;
        let Some(task) = run.task_mut(task_id) else {
            return Ok(());
        };
        if task.state != TaskState::Ready {
            return Ok(());
        }
        task.worktree = start.dir.to_string_lossy().into_owned();
        task.branch.clone_from(&start.branch);
        task.start_commit.clone_from(&start.commit);
        task.conflicts.clone_from(&start.conflicts);
        store.append_event(run_id, &Event::TaskUpdated { task: task.clone() })
    })
}
