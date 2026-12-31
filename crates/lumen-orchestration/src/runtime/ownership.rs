//! Who drives a run: taking and leaving the driver lock, ending what an earlier driver left
//! running, finding the work a run owes, and recovery.

use std::collections::HashSet;

use lumen_common::proc::{
    GroupState, ProcessStart, TERM_GRACE, end_group, group_state, live_groups, machine_id,
};
use lumen_workspace::folder_review::{self, Change};

use super::*;
use crate::store::DriverLock;

/// How long a driver waits for the lock, past a probe or a driver that is just leaving.
const DRIVER_WAIT: Duration = Duration::from_secs(3);
/// How long a one-time holder (recover, cancel, an owed gate) waits.
const BORROW_WAIT: Duration = Duration::from_millis(100);

/// A step of the dispatch order: recorded, started, its process recorded, handed to the thread
/// that waits for it.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispatchStep {
    Recorded,
    Spawned,
    PidRecorded,
    HandedOver,
}

/// The process groups recorded for `task` on this computer, of dispatches `wanted` picks and of
/// its gate command.
fn groups_of<'a>(
    task: &'a Task,
    wanted: impl Fn(&Dispatch) -> bool + 'a,
) -> impl Iterator<Item = (u32, Option<&'a ProcessStart>)> {
    let dispatches = task
        .dispatches
        .iter()
        .filter(move |dispatch| wanted(dispatch) && dispatch.host == machine_id())
        .filter_map(|dispatch| Some((dispatch.pid?, dispatch.pid_started.as_ref())));
    let gate = task
        .gate_run
        .iter()
        .filter(|gate| gate.host == machine_id())
        .map(|gate| (gate.pid, gate.pid_started.as_ref()));
    // 0 marks a command about to start.
    dispatches.chain(gate).filter(|(pid, _)| *pid > 1)
}

impl Orchestrator {
    /// Become the driver of `run_id`, or stay it. `false` while another process or engine
    /// drives it. On taking the lock, what closed dispatches left running is ended.
    pub(super) fn hold(&mut self, run_id: &str) -> Result<bool, OrchestrationError> {
        if self.locks.contains_key(run_id) {
            return Ok(true);
        }
        // Quitting: nothing more is driven, and the run waits for a resume.
        if quit::closed(self.store.data_dir()) {
            self.store.mark_left(run_id);
            return Ok(false);
        }
        self.check_run_trust(run_id)?;
        let Some(lock) = self.store.lock_driver(run_id, DRIVER_WAIT)? else {
            return Ok(false);
        };
        self.store.with_lock(|store| store.upgrade(run_id))?;
        self.store.take_quit_mark(run_id)?;
        self.locks.insert(run_id.to_owned(), lock);
        self.end_leftovers(run_id)?;
        Ok(true)
    }

    /// Refuse to start anything in `folder` while its review is open: agent programs run a
    /// folder's hooks and servers without asking. A file of a task's own folder is also
    /// reviewed when it is, byte for byte, a reviewed file of the run's `workspace` at the same
    /// relative path.
    pub(super) fn check_trust(
        &self,
        workspace: &Path,
        folder: &Path,
    ) -> Result<(), OrchestrationError> {
        let data_dir = self.store.data_dir();
        let unreviewed =
            |entry: &folder_review::Entry| matches!(entry.change, Change::New | Change::Changed);
        let mut found = folder_review::review(data_dir, folder);
        found.retain(unreviewed);
        if !found.is_empty() && folder != workspace {
            let mut reviewed = folder_review::review(data_dir, workspace);
            reviewed.retain(|entry| entry.change == Change::Unchanged);
            found.retain(|entry| {
                !reviewed.iter().any(|known| {
                    (known.source, &known.path, &known.hash)
                        == (entry.source, &entry.path, &entry.hash)
                })
            });
        }
        if found.is_empty() {
            Ok(())
        } else {
            Err(OrchestrationError::Untrusted(folder.to_path_buf()))
        }
    }

    fn check_run_trust(&self, run_id: &str) -> Result<(), OrchestrationError> {
        let folder = self
            .store
            .inspect_run(run_id, |run| run.meta.workspace.clone())?;
        if folder.is_empty() {
            return Ok(());
        }
        self.check_trust(Path::new(&folder), Path::new(&folder))
    }

    /// The lock for a short piece of work, when nobody holds it.
    fn borrow_driver(&self, run_id: &str) -> Result<Option<Arc<DriverLock>>, OrchestrationError> {
        let lock = self.store.lock_driver(run_id, BORROW_WAIT)?;
        if lock.is_some() {
            self.store.with_lock(|store| store.upgrade(run_id))?;
        }
        Ok(lock)
    }

    /// Start ending a recorded group on its own thread. Ending takes seconds when the group
    /// ignores `SIGTERM`, and no caller waits for that. The thread needs no driver lock:
    /// whoever drives later starts nothing beside a process that is still there.
    fn end_later(&mut self, pid: u32, started: Option<&ProcessStart>) {
        self.endings.retain(|_, ending| !ending.is_finished());
        if self.endings.contains_key(&pid) {
            return;
        }
        let started = started.cloned();
        let ending = thread::spawn(move || {
            let _ = end_group(pid, started.as_ref(), TERM_GRACE);
        });
        self.endings.insert(pid, ending);
    }

    /// Wait until every group being ended is.
    pub(super) fn wait_endings(&mut self) {
        for (_, ending) in self.endings.drain() {
            // A thread that panicked has ended all it will.
            let _ = ending.join();
        }
    }

    /// Start ending the processes of closed dispatches that still run, cancelled tasks
    /// included, and the gate commands a dead driver left. Only the driver calls this.
    pub(super) fn end_leftovers(&mut self, run_id: &str) -> Result<(), OrchestrationError> {
        let run = self.store.load_run(run_id)?;
        let groups = live_groups();
        for task in &run.tasks {
            if self.live_task(run_id, &task.id) {
                continue;
            }
            let closed = |dispatch: &Dispatch| dispatch.status != DispatchStatus::Running;
            for (pid, started) in groups_of(task, closed) {
                if groups.as_ref().is_none_or(|groups| groups.contains(&pid)) {
                    self.end_later(pid, started);
                }
            }
        }
        Ok(())
    }

    /// This engine has a process of the task.
    pub(super) fn live_task(&self, run_id: &str, task_id: &str) -> bool {
        self.live
            .values()
            .any(|(run, task)| run == run_id && task == task_id)
    }

    /// Whether a process of a dispatch `wanted` picks, or of the gate, is still there.
    pub(super) fn still_runs(task: &Task, wanted: impl Fn(&Dispatch) -> bool) -> bool {
        groups_of(task, wanted).any(|(pid, started)| group_state(pid, started) != GroupState::Gone)
    }

    /// Whether a new process may start for `task`: every earlier one is gone. One that runs is
    /// being ended; one that cannot be told apart holds the task.
    pub(super) fn clear_to_start(
        &mut self,
        run_id: &str,
        task: &Task,
    ) -> Result<bool, OrchestrationError> {
        let mut clear = true;
        for (pid, started) in groups_of(task, |_| true) {
            match group_state(pid, started) {
                GroupState::Gone => {}
                GroupState::Running => {
                    clear = false;
                    self.end_later(pid, started);
                }
                GroupState::Unknown => {
                    self.hold_back(run_id, &task.id, HOLD_PROCESS, |_| {})?;
                    return Ok(false);
                }
            }
        }
        Ok(clear)
    }

    /// End every recorded process of `task` now. `false` when one could not be ended.
    fn end_now(task: &Task) -> bool {
        groups_of(task, |_| true)
            .all(|(pid, started)| end_group(pid, started, TERM_GRACE) == GroupState::Gone)
    }

    /// Run the gates `next` still owes now. While another process drives the run they are left
    /// to it. With no driver, this engine carries the owed gates and their reviewers to the
    /// end, and starts no worker.
    pub fn resume(&mut self, next: Continuation) -> Result<Run, OrchestrationError> {
        let run_id = next.run_id.clone();
        if self.locks.contains_key(&run_id) {
            self.queue(next);
            self.drain_finished()?;
            return self.refresh_and_persist(&run_id);
        }
        self.check_run_trust(&run_id)?;
        let Some(lock) = self.borrow_driver(&run_id)? else {
            return self.store.load_run(&run_id);
        };
        self.locks.insert(run_id.clone(), lock);
        let settled = self.settle(&run_id);
        self.locks.remove(&run_id);
        settled
    }

    /// Wait for every agent and gate this engine has for `run_id` and apply what they report,
    /// without dispatching new workers.
    pub fn settle(&mut self, run_id: &str) -> Result<Run, OrchestrationError> {
        loop {
            match self
                .drain_finished()
                .and_then(|_| self.queue_owed(run_id))
                .and_then(|()| self.drain_finished())
            {
                Ok(_) if self.idle(run_id) => break,
                Ok(_) => {}
                Err(err) if err.is_transient() => {}
                Err(err) => return Err(err),
            }
            thread::sleep(Duration::from_millis(20));
        }
        // A caller that settles is about to end: nothing may be left half done.
        self.wait_endings();
        self.refresh_and_persist(run_id)
    }

    /// For a long-lived caller that dispatches no workers: take up the gates `next` owes if
    /// nobody drives the run. [`Orchestrator::advance`] collects what they start.
    pub fn take_up(&mut self, next: Continuation) -> Result<Run, OrchestrationError> {
        let run_id = next.run_id;
        if !self.locks.contains_key(&run_id) {
            self.check_run_trust(&run_id)?;
            let Some(lock) = self.borrow_driver(&run_id)? else {
                return self.store.load_run(&run_id);
            };
            self.locks.insert(run_id.clone(), lock);
        }
        self.queue_owed(&run_id)?;
        self.drain_finished()?;
        self.refresh_and_persist(&run_id)
    }

    /// Apply what finished in the runs taken up with [`Orchestrator::take_up`], and leave those
    /// with nothing left in this engine.
    pub fn advance(&mut self) -> Result<(), OrchestrationError> {
        let held: Vec<String> = self.locks.keys().cloned().collect();
        self.drain_finished()?;
        for run_id in held {
            self.queue_owed(&run_id)?;
            self.drain_finished()?;
            if self.idle(&run_id) {
                self.refresh_and_persist(&run_id)?;
                self.locks.remove(&run_id);
            }
        }
        Ok(())
    }

    /// The driver's last look: stop driving `run_id` if it has ended and nothing is owed. The
    /// look and the release happen inside the store lock, so a task added at that moment is
    /// either seen here or finds no driver.
    pub fn leave(&mut self, run_id: &str) -> Result<bool, OrchestrationError> {
        if !self.idle(run_id) {
            return Ok(false);
        }
        let locks = &mut self.locks;
        self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            graph::refresh_ready(&mut run);
            if graph::refresh_run_state(&mut run) == RunState::Running {
                return Ok(false);
            }
            locks.remove(run_id);
            Ok(true)
        })
    }

    /// Requeue tasks left active by a previous process (restart recovery from the store). While
    /// the run is driven elsewhere it is live and there is nothing to do. A task whose earlier
    /// process cannot be ended stays as it is.
    pub fn recover(&mut self, run_id: &str) -> Result<Vec<String>, OrchestrationError> {
        let borrowed = if self.locks.contains_key(run_id) {
            None
        } else {
            self.check_run_trust(run_id)?;
            // Longer than a probe: a driver that was just dropped is not a live one.
            match self.borrow_driver(run_id)? {
                Some(lock) => Some(lock),
                None => return Ok(Vec::new()),
            }
        };
        self.end_leftovers(run_id)?;
        self.wait_endings();
        let clear: HashSet<String> = self
            .store
            .load_run(run_id)?
            .tasks
            .iter()
            .filter(|task| {
                task.active_dispatch().is_some()
                    || task.blocked.is_some()
                    || task.not_before.is_some()
                    || task.gate_run.is_some()
            })
            .filter(|task| !self.live_task(run_id, &task.id) && Self::end_now(task))
            .map(|task| task.id.clone())
            .collect();
        let requeued = self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            let now = now_secs();
            let requeued = graph::recover_where(&mut run, now, |task| clear.contains(&task.id));
            if requeued.is_empty() {
                return Ok(requeued);
            }
            for id in &requeued {
                if let Some(task) = run.task(id) {
                    store.append_event(run_id, &Event::TaskUpdated { task: task.clone() })?;
                }
            }
            store.append_event(
                run_id,
                &Event::Recovery {
                    at: now,
                    requeued: requeued.clone(),
                },
            )?;
            graph::refresh_run_state(&mut run);
            store.append_event(
                run_id,
                &Event::RunUpdated {
                    state: run.state,
                    cancelled: run.cancelled,
                    at: now,
                },
            )?;
            Ok(requeued)
        });
        drop(borrowed);
        requeued
    }

    /// End what a cancellation left running when nobody drives the run.
    pub(super) fn end_cancelled(&mut self, run_id: &str) -> Result<(), OrchestrationError> {
        if self.locks.contains_key(run_id) || self.store.driver_held(run_id) {
            return Ok(());
        }
        let Some(_lock) = self.borrow_driver(run_id)? else {
            return Ok(());
        };
        let ended = self.end_leftovers(run_id);
        if !self.background_endings {
            self.wait_endings();
        }
        ended
    }
}
