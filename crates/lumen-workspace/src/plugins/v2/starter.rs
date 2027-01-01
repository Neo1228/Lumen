//! The thread that starts plugins. `bwrap --die-with-parent` dies with the thread that started it,
//! and a plugin outlives the call or the job that needed it first, so this thread never ends.

use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use lumen_core::proc::{kill_tree, spawn_group};

type Job = Box<dyn FnOnce() + Send>;

/// How often a caller looks whether it was cancelled.
const POLL: Duration = Duration::from_millis(50);

static STARTER: Starter = Starter::new();

/// Start `command`, waiting at most `limit`, less when `cancel` is set.
pub(super) fn start(
    mut command: Command,
    limit: Duration,
    cancel: &AtomicBool,
) -> std::io::Result<Child> {
    let late = |started: std::io::Result<Child>| {
        // Nobody waits any more: do not leave it running.
        if let Ok(mut child) = started {
            kill_tree(&mut child);
        }
    };
    STARTER.run(
        move || spawn_group(&mut command),
        late,
        (limit, cancel),
        thread,
    )?
}

/// Run `jobs` one after the other on a thread of their own, which stays when no more can come: the
/// plugins it started would end with it.
fn thread(jobs: Receiver<Job>) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("lumen-plugin-start".to_owned())
        .spawn(move || {
            jobs.into_iter().for_each(|job| job());
            loop {
                std::thread::park();
            }
        })
        .map(drop)
}

struct Starter {
    /// `None` until a thread could be made, and after one was given up.
    jobs: Mutex<Option<Sender<Job>>>,
}

impl Starter {
    const fn new() -> Self {
        Self {
            jobs: Mutex::new(None),
        }
    }

    /// Have `work` done by the thread, which `make` starts when there is none. A result that comes
    /// when nobody waits any more goes to `late`.
    fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
        late: impl FnOnce(T) + Send + 'static,
        (limit, cancel): (Duration, &AtomicBool),
        make: impl FnOnce(Receiver<Job>) -> std::io::Result<()>,
    ) -> std::io::Result<T> {
        // Handed over in person: what nobody takes comes back to the thread.
        let (done, result) = mpsc::sync_channel(0);
        let job: Job = Box::new(move || {
            if let Err(mpsc::SendError(unwanted)) = done.send(work()) {
                late(unwanted);
            }
        });
        {
            let mut jobs = self.jobs.lock().unwrap_or_else(PoisonError::into_inner);
            let queue = if let Some(queue) = jobs.take() {
                queue
            } else {
                let (queue, waiting) = mpsc::channel();
                make(waiting)?;
                queue
            };
            queue
                .send(job)
                .map_err(|_unsent| std::io::Error::other("the thread that starts plugins ended"))?;
            *jobs = Some(queue);
        }
        let until = Instant::now() + limit;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match result.recv_timeout(left.min(POLL)) {
                Ok(result) => return Ok(result),
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(std::io::Error::other(
                        "the thread that starts plugins ended",
                    ));
                }
                Err(RecvTimeoutError::Timeout) if cancel.load(Ordering::SeqCst) => {
                    return Err(std::io::ErrorKind::Interrupted.into());
                }
                Err(RecvTimeoutError::Timeout) if left <= POLL => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
        // The system does not get on with it. The next start gets another thread.
        *self.jobs.lock().unwrap_or_else(PoisonError::into_inner) = None;
        let message = format!("the system did not start it in {} s", limit.as_secs());
        Err(std::io::Error::new(std::io::ErrorKind::TimedOut, message))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: Duration = Duration::from_secs(20);

    fn run(starter: &Starter, work: impl FnOnce() -> u8 + Send + 'static) -> std::io::Result<u8> {
        starter.run(work, drop, (LONG, &AtomicBool::new(false)), thread)
    }

    #[test]
    fn a_thread_that_cannot_be_made_is_an_error_and_tried_again() {
        let starter = Starter::new();
        let none = |_| Err(std::io::ErrorKind::WouldBlock.into());
        let failed = starter.run(|| 1, drop, (LONG, &AtomicBool::new(false)), none);
        let kind = failed.map_err(|err| err.kind());
        assert_eq!(kind, Err(std::io::ErrorKind::WouldBlock));
        assert_eq!(run(&starter, || 2).ok(), Some(2));
        // So is one that ended.
        assert!(run(&starter, || std::panic::resume_unwind(Box::new(()))).is_err());
        let again = (0..50).any(|_| {
            std::thread::sleep(Duration::from_millis(20));
            run(&starter, || 3).is_ok()
        });
        assert!(again);
    }

    #[test]
    fn a_start_that_hangs_is_given_up_and_holds_up_no_other() {
        let starter = Starter::new();
        let (go, gate) = mpsc::channel::<()>();
        let (tell, told) = mpsc::channel();
        let began = Instant::now();
        let hung = starter.run(
            move || gate.recv().is_ok(),
            move |result| assert!(tell.send(result).is_ok()),
            (Duration::from_millis(200), &AtomicBool::new(false)),
            thread,
        );
        let kind = hung.map_err(|err| err.kind());
        assert_eq!(kind, Err(std::io::ErrorKind::TimedOut));
        assert_eq!(run(&starter, || 2).ok(), Some(2));
        assert!(began.elapsed() < LONG);
        // What came of it later is cleared away.
        assert!(go.send(()).is_ok());
        assert_eq!(told.recv_timeout(LONG), Ok(true));
    }

    #[test]
    fn a_cancelled_turn_does_not_wait_for_a_start() {
        let (go, gate) = mpsc::channel::<()>();
        let cancelled = (LONG, &AtomicBool::new(true));
        let work = move || gate.recv().is_ok();
        let stopped = Starter::new().run(work, drop, cancelled, thread);
        let kind = stopped.map_err(|err| err.kind());
        assert_eq!(kind, Err(std::io::ErrorKind::Interrupted));
        drop(go);
    }
}
