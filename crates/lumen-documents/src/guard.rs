//! One decode on its own thread, under a time limit.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::time::Duration;

use crate::Error;

/// Deeply nested documents recurse in the parsers; the pages are only reserved, not used.
const STACK_BYTES: usize = 64 * 1024 * 1024;
/// A decode that ran out of time cannot be stopped; only this many may be left running.
const MAX_RUNNING: usize = 4;

static RUNNING: AtomicUsize = AtomicUsize::new(0);

struct Slot;

impl Drop for Slot {
    fn drop(&mut self) {
        RUNNING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// `work` on a thread of its own: its result, or [`Error::Timeout`] after `limit`, or
/// [`Error::Broken`] when a library panicked.
pub(crate) fn guarded<T: Send + 'static>(
    limit: Duration,
    work: impl FnOnce() -> Result<T, Error> + Send + 'static,
) -> Result<T, Error> {
    let free = RUNNING.try_update(Ordering::SeqCst, Ordering::SeqCst, |running| {
        (running < MAX_RUNNING).then_some(running + 1)
    });
    if free.is_err() {
        return Err(Error::Busy);
    }
    let slot = Slot;
    let (send, receive) = sync_channel(1);
    std::thread::Builder::new()
        .name("lumen-document".into())
        .stack_size(STACK_BYTES)
        .spawn(move || {
            let result = catch_unwind(AssertUnwindSafe(work)).unwrap_or(Err(Error::Broken));
            drop(slot);
            // The caller may have given up.
            let _ = send.send(result);
        })
        .map_err(|_unstarted| Error::Busy)?;
    match receive.recv_timeout(limit) {
        Ok(result) => result,
        Err(RecvTimeoutError::Timeout) => Err(Error::Timeout),
        Err(RecvTimeoutError::Disconnected) => Err(Error::Broken),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_work_times_out_and_a_panic_is_an_error() {
        let slow = guarded(Duration::from_millis(20), || {
            std::thread::sleep(Duration::from_millis(200));
            Ok(())
        });
        assert_eq!(slow, Err(Error::Timeout));
        let broken: Result<(), Error> = guarded(Duration::from_secs(10), || {
            std::panic::resume_unwind(Box::new("library bug"))
        });
        assert_eq!(broken, Err(Error::Broken));
    }
}
