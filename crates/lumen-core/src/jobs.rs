//! One-shot background jobs for work that must never block the UI thread
//! (external formatters, language server handshakes, workspace indexing).
//!
//! A job runs its closure on a worker thread and hands the result back through
//! a channel that the UI polls from `State::tick`. Dropping the job detaches the
//! worker: it still finishes, and its result is simply discarded. Values moved
//! into the closure (such as a language server child process) are dropped
//! on the worker thread, so cancelling or quitting never waits for them.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Microseconds every job's worker waits before it starts its closure (0 = none).
static WORKER_START_DELAY_MICROS: AtomicU64 = AtomicU64::new(0);

/// Make every job started from now on begin `delay` late, as on a machine that is saturated.
/// A tooling and test knob (the determinism tests render each scene with and without it); the
/// app never sets it, so jobs start at once.
pub fn set_worker_start_delay(delay: Duration) {
    let micros = u64::try_from(delay.as_micros()).unwrap_or(u64::MAX);
    WORKER_START_DELAY_MICROS.store(micros, Ordering::Relaxed);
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

#[derive(Debug)]
pub struct Job<T> {
    rx: Receiver<T>,
}

#[derive(Debug)]
pub enum JobPoll<T> {
    Pending,
    Done(T),
    /// The worker ended without a result (it panicked).
    Lost,
}

impl<T: Send + 'static> Job<T> {
    pub fn spawn(work: impl FnOnce() -> T + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let delay = WORKER_START_DELAY_MICROS.load(Ordering::Relaxed);
            if delay > 0 {
                thread::sleep(Duration::from_micros(delay));
            }
            // A closed receiver means the job was cancelled; the value drops here.
            let _ = tx.send(work());
        });
        Self { rx }
    }

    pub fn poll(&self) -> JobPoll<T> {
        match self.rx.try_recv() {
            Ok(value) => JobPoll::Done(value),
            Err(TryRecvError::Empty) => JobPoll::Pending,
            Err(TryRecvError::Disconnected) => JobPoll::Lost,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let deadline = Instant::now() + Duration::from_secs(60);
        let mut lost = false;
        while Instant::now() < deadline {
            if matches!(job.poll(), JobPoll::Lost) {
                lost = true;
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(lost);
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
