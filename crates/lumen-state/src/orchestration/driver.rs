//! The background driver that advances a run off the UI thread.

use super::*;

/// How often a driver steps its run and the app reloads the dashboard.
pub(super) const DRIVE_INTERVAL: Duration = Duration::from_millis(500);

/// A thread that owns one run's scheduler, so agents, worktrees and tests gates never block the
/// UI. Dropping it stops the scheduler; agents already running are left to finish.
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
        let thread = std::thread::spawn(move || drive(&dir, &id, &stopped, &owed));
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
        let thread = std::thread::spawn(move || {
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

    /// True while any orchestration work started by this app is in flight.
    pub(crate) fn orchestration_pending(&self) -> bool {
        !self.fleet.orchestration.drivers.is_empty()
    }

    /// Reload the dashboard while runs advance and report scheduler errors.
    pub(crate) fn poll_orchestration(&mut self) -> bool {
        if self.fleet.orchestration.drivers.is_empty()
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
    }
}
