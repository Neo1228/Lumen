//! One-shot background jobs for work that must never block the UI thread
//! (external formatters, language server handshakes, workspace indexing).
//!
//! A job runs its closure on a worker thread and hands the result back through
//! a channel that the UI polls from `State::tick`. Dropping the job detaches the
//! worker: it still finishes, and its result is simply discarded. Values moved
//! into the closure (such as a language server child process) are dropped
//! on the worker thread, so cancelling or quitting never waits for them.

use std::any::Any;
use std::marker::PhantomData;
use std::panic::Location;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
#[cfg(any(test, feature = "test-support"))]
use std::sync::{Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// The two test knobs, per thread: `cargo test` runs a crate's tests side by side in one
/// process, and what one of them sets must not reach the jobs of another. A job takes the
/// knobs of the thread that starts it.
#[cfg(any(test, feature = "test-support"))]
mod knobs {
    use std::cell::Cell;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    thread_local! {
        pub(super) static START_DELAY: Cell<Duration> = const { Cell::new(Duration::ZERO) };
        pub(super) static HELD: Arc<AtomicBool> = Arc::new(AtomicBool::new(false));
    }
}

/// Make every job this thread starts from now on begin `delay` late, as on a machine that is
/// saturated. A tooling and test knob (the determinism tests render each scene with and without
/// it); the app never sets it, so jobs start at once.
#[cfg(any(test, feature = "test-support"))]
pub fn set_worker_start_delay(delay: Duration) {
    knobs::START_DELAY.set(delay);
}

/// Hold back every job this thread starts from now on, or let the held ones go: a test decides
/// what happens before they run.
#[cfg(any(test, feature = "test-support"))]
pub fn hold_workers(hold: bool) {
    knobs::HELD.with(|held| held.store(hold, Ordering::SeqCst));
}

/// Where each job thread of this process that has not ended was started.
#[cfg(any(test, feature = "test-support"))]
static RUNNING: (Mutex<Vec<(u64, &Location<'_>)>>, Condvar) =
    (Mutex::new(Vec::new()), Condvar::new());

/// Counts a job thread while it lives, also one that panics.
#[cfg(any(test, feature = "test-support"))]
struct Running(u64);

#[cfg(any(test, feature = "test-support"))]
impl Running {
    fn new(from: &'static Location<'static>) -> Self {
        let id = STARTED.load(Ordering::Relaxed);
        let mut running = RUNNING.0.lock().unwrap_or_else(PoisonError::into_inner);
        let id = running.last().map_or(id, |(last, _)| id.max(last + 1));
        running.push((id, from));
        Self(id)
    }
}

#[cfg(any(test, feature = "test-support"))]
impl Drop for Running {
    fn drop(&mut self) {
        RUNNING
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(id, _)| *id != self.0);
        RUNNING.1.notify_all();
    }
}

/// Wait, at most `limit`, until no job thread runs; the error names where those that still do
/// were started. Jobs write into data folders and are never joined, so a test waits here before
/// its folder goes.
#[cfg(any(test, feature = "test-support"))]
pub fn wait_idle(limit: Duration) -> Result<(), String> {
    let running = RUNNING.0.lock().unwrap_or_else(PoisonError::into_inner);
    let (running, _) = RUNNING
        .1
        .wait_timeout_while(running, limit, |running| !running.is_empty())
        .unwrap_or_else(PoisonError::into_inner);
    if running.is_empty() {
        return Ok(());
    }
    let from: Vec<String> = running.iter().map(|(_, from)| from.to_string()).collect();
    Err(format!(
        "still running after {limit:?}: {}",
        from.join(", ")
    ))
}

/// `thread::spawn` for a thread that writes into a data folder: a `State` under test waits for
/// it as for a job (see `wait_idle`). The app never waits.
#[track_caller]
pub fn spawn_counted<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> JoinHandle<T> {
    #[cfg(any(test, feature = "test-support"))]
    let running = Running::new(Location::caller());
    thread::spawn(move || {
        #[cfg(any(test, feature = "test-support"))]
        let _running = running;
        work()
    })
}

/// How the window host is woken when a worker has a result waiting.
static COMPLETION_WAKER: OnceLock<fn()> = OnceLock::new();

/// Set by the desktop app so a finished job wakes its event loop at once instead of waiting for
/// the next idle poll. Only the first call counts.
pub fn set_completion_waker(waker: fn()) {
    let _ = COMPLETION_WAKER.set(waker);
}

/// Wake the host after handing a result to a channel it polls. Does nothing without a waker
/// (tests and headless tools, which poll on their own).
pub fn notify_completion() {
    if let Some(waker) = COMPLETION_WAKER.get() {
        waker();
    }
}

/// Jobs started by this process.
static STARTED: AtomicU64 = AtomicU64::new(0);

/// How many jobs have started: a change means fresh work a polling host should look for soon.
pub fn started_count() -> u64 {
    STARTED.load(Ordering::Relaxed)
}

/// How often [`join_within`] checks whether the thread ended.
const JOIN_POLL: Duration = Duration::from_millis(2);

/// Join `handle` if the thread ends within `limit`; otherwise leave it detached.
///
/// Reader threads blocked on a pipe end once their child is gone, but a grandchild that kept the
/// pipe open would make a plain `join` hang the UI thread. `None` means the thread was still
/// running (or panicked); it is never waited for longer than `limit`.
pub fn join_within<T>(handle: JoinHandle<T>, limit: Duration) -> Option<T> {
    let deadline = Instant::now()
        .checked_add(limit)
        .unwrap_or_else(Instant::now);
    while !handle.is_finished() {
        if Instant::now() >= deadline {
            return None;
        }
        thread::sleep(JOIN_POLL);
    }
    handle.join().ok()
}

/// A result on its way from the worker to the thread that polls.
type Payload = Box<dyn Any + Send>;

#[derive(Debug)]
pub struct Job<T> {
    rx: Receiver<Payload>,
    result: PhantomData<fn() -> T>,
}

/// Start the worker thread. Not generic, so the channel and the thread are compiled once: a copy
/// for each result type was about a sixth of the code `lumen-state` handed to LLVM.
fn start(
    work: Box<dyn FnOnce() -> Payload + Send>,
    from: &'static Location<'static>,
) -> Receiver<Payload> {
    let (tx, rx) = mpsc::channel();
    STARTED.fetch_add(1, Ordering::Relaxed);
    #[cfg(any(test, feature = "test-support"))]
    let (delay, held) = (
        knobs::START_DELAY.get(),
        knobs::HELD.with(std::sync::Arc::clone),
    );
    #[cfg(any(test, feature = "test-support"))]
    let running = Running::new(from);
    // Only a build for tests records where a job was started.
    #[cfg(not(any(test, feature = "test-support")))]
    let _ = from;
    thread::spawn(move || {
        #[cfg(any(test, feature = "test-support"))]
        let _running = running;
        #[cfg(any(test, feature = "test-support"))]
        {
            if !delay.is_zero() {
                thread::sleep(delay);
            }
            while held.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(1));
            }
        }
        // A closed receiver means the job was cancelled; the value drops here.
        let _ = tx.send(work());
        notify_completion();
    });
    rx
}

#[derive(Debug)]
pub enum JobPoll<T> {
    Pending,
    Done(T),
    /// The worker ended without a result (it panicked).
    Lost,
}

impl<T: Send + 'static> Job<T> {
    #[track_caller]
    pub fn spawn(work: impl FnOnce() -> T + Send + 'static) -> Self {
        Self {
            rx: start(
                Box::new(move || Box::new(work()) as Payload),
                Location::caller(),
            ),
            result: PhantomData,
        }
    }

    pub fn poll(&self) -> JobPoll<T> {
        match self.rx.try_recv() {
            // `spawn` alone fills the channel, so the payload is always a `T`.
            Ok(value) => match value.downcast() {
                Ok(value) => JobPoll::Done(*value),
                Err(_) => JobPoll::Lost,
            },
            Err(TryRecvError::Empty) => JobPoll::Pending,
            Err(TryRecvError::Disconnected) => JobPoll::Lost,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `cargo test` runs every test of a crate in one process, each on its own thread.
    #[test]
    fn a_knob_one_test_sets_does_not_reach_the_jobs_of_another() {
        hold_workers(true);
        let other = thread::spawn(|| wait(&Job::spawn(|| 7)));
        let got = other.join().ok().flatten();
        hold_workers(false);
        assert_eq!(got, Some(7));
    }

    fn wait<T: Send + 'static>(job: &Job<T>) -> Option<T> {
        let deadline = Instant::now() + Duration::from_secs(60);
        while Instant::now() < deadline {
            match job.poll() {
                JobPoll::Done(value) => return Some(value),
                JobPoll::Lost => return None,
                JobPoll::Pending => thread::sleep(Duration::from_millis(5)),
            }
        }
        None
    }

    #[test]
    fn a_finished_job_wakes_the_host_after_its_result_is_readable() {
        static WOKEN: AtomicU64 = AtomicU64::new(0);
        set_completion_waker(|| {
            WOKEN.fetch_add(1, Ordering::SeqCst);
        });
        let job = Job::spawn(|| 3);
        lumen_common::testutil::wait_for("the result", || matches!(job.poll(), JobPoll::Done(3)));
        lumen_common::testutil::wait_for("the waker to run", || WOKEN.load(Ordering::SeqCst) > 0);
    }

    #[test]
    fn join_within_returns_the_result_of_a_finished_thread() {
        let handle = thread::spawn(|| 11);
        assert_eq!(join_within(handle, Duration::from_secs(60)), Some(11));
    }

    #[test]
    fn join_within_gives_up_on_a_thread_that_keeps_running() {
        let (release, hold) = mpsc::channel::<()>();
        let handle = thread::spawn(move || {
            let _ = hold.recv();
        });
        // The thread is parked until released, so `join_within` can only give up.
        assert_eq!(join_within(handle, Duration::from_millis(30)), None);
        let _ = release.send(());
    }

    #[test]
    fn join_within_reports_a_panicked_thread_as_none() {
        let handle = thread::spawn(|| std::panic::panic_any("boom"));
        assert_eq!(join_within::<()>(handle, Duration::from_secs(60)), None);
    }

    #[test]
    fn job_is_pending_until_the_worker_finishes() {
        let job = Job::spawn(|| {
            thread::sleep(Duration::from_millis(80));
            7
        });
        assert!(matches!(job.poll(), JobPoll::Pending));
        assert_eq!(wait(&job), Some(7));
    }

    #[test]
    fn panicking_worker_reports_lost() {
        let job: Job<u8> = Job::spawn(|| std::panic::panic_any("boom"));
        lumen_common::testutil::wait_for("the job to be reported lost", || {
            matches!(job.poll(), JobPoll::Lost)
        });
    }

    #[test]
    fn dropped_job_drops_its_result_on_the_worker() {
        struct Flag(mpsc::Sender<()>);
        impl Drop for Flag {
            fn drop(&mut self) {
                let _ = self.0.send(());
            }
        }
        let (tx, rx) = mpsc::channel();
        let flag = Flag(tx);
        let job = Job::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            flag
        });
        drop(job);
        assert!(rx.recv_timeout(Duration::from_secs(60)).is_ok());
    }
}
