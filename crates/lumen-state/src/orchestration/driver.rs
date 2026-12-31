//! The background driver that advances a run off the UI thread.

use super::*;

/// How often a driver steps its run and the app reloads the dashboard.
pub(super) const DRIVE_INTERVAL: Duration = Duration::from_millis(500);

/// A thread that owns one run's scheduler, so agents, worktrees and tests gates never block the
/// UI. Dropping it stops the scheduler; agents already running are left to finish, unless the
/// app is quitting, which ends them ([`State::orchestration_quit`]).
#[derive(Debug)]
pub(super) struct Driver {
    pub(super) stop: Arc<AtomicBool>,
    pub(super) thread: Option<JoinHandle<Result<(), String>>>,
    pub(super) queue: Arc<Mutex<DriverQueue>>,
    /// Only runs the gates a report left owed; it dispatches no worker.
    pub(super) settles: bool,
}

/// Gates the UI recorded a result for and hands to the driver to run.
#[derive(Debug, Default)]
pub(super) struct DriverQueue {
    pub(super) gates: Vec<Continuation>,
    /// The thread has decided to end: a later gate needs a new driver.
    pub(super) closed: bool,
}

impl Drop for Driver {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = &self.thread {
            thread.thread().unpark();
        }
    }
}

/// Step `run_id` until it leaves the running state and nothing of it is alive or queued. A
/// passing fault (a locked store, a full disk) is retried: the engine keeps what it could not
/// apply, and ending the thread would leave the task running with nobody to finish it.
pub(super) fn drive(
    dir: &Path,
    run_id: &str,
    stop: &AtomicBool,
    queue: &Mutex<DriverQueue>,
) -> Result<(), String> {
    let mut engine = lumen_orchestration::Orchestrator::open(dir);
    let mut running = true;
    let ended = loop {
        if stop.load(Ordering::Relaxed) {
            break Ok(());
        }
        for next in std::mem::take(&mut lock_queue(queue).gates) {
            engine.queue(next);
        }
        let step = if running {
            engine.tick(run_id).map(|report| report.run)
        } else {
            engine.poll(run_id)
        };
        match step {
            Ok(run) => {
                running = run.state == RunState::Running;
                if !running && engine.idle(run_id) {
                    let mut queue = lock_queue(queue);
                    if queue.gates.is_empty() {
                        match engine.leave(run_id) {
                            Ok(true) => {
                                queue.closed = true;
                                break Ok(());
                            }
                            // Work was added as the run ended.
                            Ok(false) => running = true,
                            Err(err) if err.is_transient() => {}
                            Err(err) => break Err(err.to_string()),
                        }
                    }
                    continue;
                }
            }
            Err(err) if err.is_transient() => {}
            Err(err) => break Err(err.to_string()),
        }
        // Parked, not asleep: dropping the driver wakes it to stop at once.
        std::thread::park_timeout(DRIVE_INTERVAL);
    };
    lock_queue(queue).closed = true;
    ended
}

pub(super) fn lock_queue(queue: &Mutex<DriverQueue>) -> MutexGuard<'_, DriverQueue> {
    queue.lock().unwrap_or_else(PoisonError::into_inner)
}

impl State {
    /// Advance `run_id` in the background until it finishes. A no-op while it is being driven.
    pub(crate) fn orchestration_drive(&mut self, run_id: &str) {
        if !self.orchestration_driving(run_id) {
            self.orchestration_spawn_driver(run_id, Vec::new());
        }
    }

    /// Hand the gates `next` owes to the run's driver: a tests gate can run for minutes and
    /// must not do so on the UI thread. A run this app does not drive stays as recorded until
    /// it is resumed.
    pub(crate) fn orchestration_resume(&mut self, next: Continuation) {
        let run_id = next.run_id();
        if let Some(driver) = self.fleet.orchestration.drivers.get(run_id) {
            let mut queue = lock_queue(&driver.queue);
            if !queue.closed {
                queue.gates.push(next);
                if let Some(thread) = &driver.thread {
                    thread.thread().unpark();
                }
            }
        }
    }

    pub(super) fn orchestration_spawn_driver(&mut self, run_id: &str, gates: Vec<Continuation>) {
        let dir = self.data_dir().to_path_buf();
        let id = run_id.to_owned();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let queue = Arc::new(Mutex::new(DriverQueue {
            gates,
            closed: false,
        }));
        let owed = Arc::clone(&queue);
        let thread = lumen_core::jobs::spawn_counted(move || drive(&dir, &id, &stopped, &owed));
        self.fleet.orchestration.drivers.insert(
            run_id.to_owned(),
            Driver {
                stop,
                thread: Some(thread),
                queue,
                settles: false,
            },
        );
    }

    /// Carry on after a worker's report. A run this app drives takes the gates over; a run
    /// nobody drives gets them run here, off the UI thread, without resuming its workers.
    pub(crate) fn orchestration_reported(&mut self, next: Continuation) {
        let run_id = next.run_id().to_owned();
        if self.orchestration_driving(&run_id) {
            self.orchestration_resume(next);
            return;
        }
        let dir = self.data_dir().to_path_buf();
        let thread = lumen_core::jobs::spawn_counted(move || {
            lumen_orchestration::Orchestrator::open(&dir)
                .resume(next)
                .map(drop)
                .map_err(|err| err.to_string())
        });
        self.fleet.orchestration.drivers.insert(
            run_id,
            Driver {
                stop: Arc::new(AtomicBool::new(false)),
                thread: Some(thread),
                queue: Arc::default(),
                settles: true,
            },
        );
    }

    /// True while a background scheduler owns `run_id`.
    pub(crate) fn orchestration_driving(&self, run_id: &str) -> bool {
        self.fleet
            .orchestration
            .drivers
            .get(run_id)
            .is_some_and(|driver| {
                !driver.settles
                    && !lock_queue(&driver.queue).closed
                    && driver
                        .thread
                        .as_ref()
                        .is_some_and(|thread| !thread.is_finished())
            })
    }

    /// Recover `run_id` off this thread, then drive it. A no-op while that is under way.
    pub(crate) fn orchestration_start_resume(&mut self, run_id: &str) {
        if self.fleet.orchestration.resumes.contains_key(run_id) {
            return;
        }
        let dir = self.data_dir().to_path_buf();
        let id = run_id.to_owned();
        let thread = lumen_core::jobs::spawn_counted(move || {
            lumen_orchestration::Orchestrator::open(&dir)
                .recover(&id)
                .map_err(|err| err.to_string())
        });
        self.fleet
            .orchestration
            .resumes
            .insert(run_id.to_owned(), thread);
    }

    /// Say what each finished resume did and drive what it left to do.
    fn orchestration_finish_resumes(&mut self) {
        let done: Vec<String> = self
            .fleet
            .orchestration
            .resumes
            .iter()
            .filter(|(_, thread)| thread.is_finished())
            .map(|(id, _)| id.clone())
            .collect();
        for id in done {
            let Some(thread) = self.fleet.orchestration.resumes.remove(&id) else {
                continue;
            };
            // A thread that panicked changed nothing worth reporting beyond its end.
            let Ok(recovered) = thread.join() else {
                continue;
            };
            self.orchestration_resumed(&id, recovered);
        }
    }

    fn orchestration_resumed(&mut self, id: &str, recovered: Result<Vec<String>, String>) {
        match recovered {
            Ok(recovered) => {
                self.fleet.orchestration.recovered = recovered;
                if !self.fleet.orchestration.recovered.is_empty() {
                    self.status = StatusMessage::success(lumen_i18n::tr_args(
                        "fixup.orchestration.recover_done",
                        &[(
                            "n",
                            lumen_i18n::Arg::Usize(self.fleet.orchestration.recovered.len()),
                        )],
                    ));
                    self.orchestration_drive(id);
                } else if Store::new(self.data_dir()).driver_held(id) {
                    self.status =
                        StatusMessage::info(lumen_i18n::tr("fixup.orchestration.recover_live"));
                } else {
                    self.status =
                        StatusMessage::info(lumen_i18n::tr("fixup.orchestration.recover_nothing"));
                    // Recorded answers and ready tasks may still be owed.
                    self.orchestration_drive(id);
                }
            }
            Err(err) => self.status = StatusMessage::error(err),
        }
    }

    /// The app is closing on purpose: end the agents, reviewers, gate commands and planner it
    /// started, so that none works on unseen. Returns at once;
    /// [`State::orchestration_quit_done`] waits for them.
    pub(crate) fn orchestration_quit(&mut self) {
        let ui = &self.fleet.orchestration;
        let idle = ui.drivers.is_empty()
            && !ui.start.busy()
            && lumen_orchestration::quit::running(self.data_dir()) == 0;
        if ui.quit.is_none() && !idle {
            self.fleet.orchestration.quit = Some(lumen_orchestration::quit::begin(self.data_dir()));
        }
    }

    /// Wait until what [`State::orchestration_quit`] ends is gone: a few seconds at most.
    pub(crate) fn orchestration_quit_done(&mut self) {
        if let Some(quit) = self.fleet.orchestration.quit.take() {
            quit.wait();
        }
    }

    /// The line of the quit question about orchestration agents still at work.
    pub(crate) fn orchestration_quit_warning(&self) -> Option<String> {
        let n = lumen_orchestration::quit::running(self.data_dir());
        (n > 0).then(|| {
            lumen_i18n::tr_args(
                "orchestration.quit.body",
                &[("n", lumen_i18n::Arg::Usize(n))],
            )
        })
    }

    /// True while any orchestration work started by this app is in flight.
    pub(crate) fn orchestration_pending(&self) -> bool {
        !self.fleet.orchestration.drivers.is_empty()
            || !self.fleet.orchestration.resumes.is_empty()
            || self.orchestration_results_busy()
    }

    /// Reload the dashboard while runs advance and report scheduler errors.
    pub(crate) fn poll_orchestration(&mut self) -> bool {
        if !self.orchestration_pending()
            || self
                .fleet
                .orchestration
                .driven_at
                .is_some_and(|at| at.elapsed() < DRIVE_INTERVAL)
        {
            return false;
        }
        self.fleet.orchestration.driven_at = Some(Instant::now());
        let mut errors = Vec::new();
        self.fleet.orchestration.drivers.retain(|_, driver| {
            if driver
                .thread
                .as_ref()
                .is_some_and(|thread| !thread.is_finished())
            {
                return true;
            }
            if let Some(Ok(Err(err))) = driver.thread.take().map(JoinHandle::join) {
                errors.push(err);
            }
            false
        });
        if let Some(err) = errors.pop() {
            self.status = StatusMessage::error(err);
        }
        self.orchestration_finish_resumes();
        self.orchestration_finish_results();
        self.orchestration_refresh();
        true
    }

    /// Reload the dashboard snapshot from the JSONL store.
    pub fn orchestration_refresh(&mut self) {
        let store = Store::new(self.data_dir());
        self.fleet.orchestration.runs = store.list_runs().unwrap_or_default();
        let shown = self
            .fleet
            .orchestration
            .selected
            .clone()
            .filter(|id| {
                self.fleet
                    .orchestration
                    .runs
                    .iter()
                    .any(|run| run.id == *id)
            })
            .or_else(|| {
                self.fleet
                    .orchestration
                    .runs
                    .first()
                    .map(|run| run.id.clone())
            });
        self.fleet.orchestration.run = shown.and_then(|id| store.load_run(&id).ok());
        self.orchestration_note_run();
    }
}
