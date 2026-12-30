//! The agents that may run at once on this computer: numbered lock files, and dated waiters so
//! that no run is passed over. A lock goes with the process that holds it, so nothing leaks.

use std::fs::{self, File};
use std::path::PathBuf;
use std::time::Duration;

use super::Store;
use super::locks::{lock_named, sweep};
use crate::error::OrchestrationError;

/// The longest the queue is waited for: it is held for milliseconds.
const QUEUE_WAIT: Duration = Duration::from_secs(2);

/// One agent's place; dropping it frees it.
#[derive(Debug)]
pub(crate) struct Slot {
    _file: File,
}

/// A run's place in the queue: live while its file stays locked.
#[derive(Debug)]
pub(crate) struct Waiter {
    _file: File,
    path: PathBuf,
    /// Reviewers (0) go before workers (1), then by arrival.
    order: (u8, u64),
}

/// `path` locked without waiting, if it is free.
fn try_take(path: &std::path::Path) -> Option<File> {
    lock_named(path, Duration::ZERO).ok()
}

fn order_of(name: &str) -> Option<(u8, u64)> {
    let (class, seq) = name.strip_prefix("wait-")?.split_once('-')?;
    Some((class.parse().ok()?, seq.parse().ok()?))
}

impl Store {
    fn slots_dir(&self) -> PathBuf {
        self.data_dir().join("orchestration/slots")
    }

    /// Take one of `capacity` slots if fewer live waiters are ahead than slots are free; else
    /// leave a waiter in `waiter`. One waiter buys one slot.
    pub(crate) fn take_slot(
        &self,
        capacity: u32,
        class: u8,
        waiter: &mut Option<Waiter>,
    ) -> Result<Option<Slot>, OrchestrationError> {
        let dir = self.slots_dir();
        let failed = |err: std::io::Error| OrchestrationError::from(format!("agent slots: {err}"));
        // Every look at the waiters, and every change of them, is made under this lock.
        let _queue =
            lumen_common::fslock::lock_file(&dir.join("queue.lock"), QUEUE_WAIT).map_err(failed)?;
        // Loans and folder locks are named after dispatches and folders that are gone.
        sweep(&dir, |name| name.starts_with("lend-"));
        sweep(&self.data_dir().join("orchestration/folders"), |_| true);
        let mut free: Vec<File> = (0..capacity)
            .filter_map(|number| try_take(&dir.join(format!("{number}.lock"))))
            .collect();
        let mine = waiter
            .as_ref()
            .map_or((class, u64::MAX), |waiter| waiter.order);
        let ahead = self.waiters_ahead(mine, waiter.as_ref()).map_err(failed)?;
        // The lowest number first, so that a smaller capacity finds its slots taken.
        if ahead < free.len() {
            let file = free.swap_remove(0);
            if let Some(waiter) = waiter.take() {
                let _ = fs::remove_file(&waiter.path);
            }
            return Ok(Some(Slot { _file: file }));
        }
        if waiter.is_none() {
            let counter = dir.join("seq");
            // lossy-read: a sequence number.
            let seq = fs::read_to_string(&counter)
                .ok()
                .and_then(|text| text.trim().parse::<u64>().ok())
                .map_or(0, |last| last.saturating_add(1));
            fs::write(&counter, seq.to_string()).map_err(failed)?;
            let path = dir.join(format!("wait-{class}-{seq}"));
            let file = lumen_common::fslock::lock_file(&path, Duration::ZERO).map_err(failed)?;
            *waiter = Some(Waiter {
                _file: file,
                path,
                order: (class, seq),
            });
        }
        Ok(None)
    }

    /// Live waiters before `order`, removing those whose process is gone. Under the queue lock.
    fn waiters_ahead(&self, order: (u8, u64), mine: Option<&Waiter>) -> std::io::Result<usize> {
        let mut ahead = 0;
        for entry in fs::read_dir(self.slots_dir())? {
            let path = entry?.path();
            let Some(theirs) = path.file_name().and_then(|name| order_of(name.to_str()?)) else {
                continue;
            };
            if mine.is_some_and(|waiter| waiter.path == path) {
                continue;
            }
            if let Some(stale) = try_take(&path) {
                drop(stale);
                let _ = fs::remove_file(&path);
            } else if theirs < order {
                ahead += 1;
            }
        }
        Ok(ahead)
    }

    /// The loan of a parent dispatch's slot to the runs nested under it, one agent at a time.
    /// It skips the queue: a parent waiting there for its own child would never end.
    pub(crate) fn borrow_slot(&self, parent_dispatch: &str) -> Option<Slot> {
        let path = self
            .slots_dir()
            .join(format!("lend-{parent_dispatch}.lock"));
        try_take(&path).map(|file| Slot { _file: file })
    }
}

#[cfg(test)]
mod tests {
    use lumen_common::testutil::TestDir;

    use super::*;

    fn take(store: &Store, capacity: u32, waiter: &mut Option<Waiter>) -> Option<Slot> {
        store.take_slot(capacity, 1, waiter).expect("slots")
    }

    #[test]
    fn an_older_waiter_does_not_hold_back_slots_it_cannot_use() {
        let dir = TestDir::new("slots-head");
        let store = Store::new(&dir);
        let (mut none, mut blocked, mut late) = (None, None, None);
        let _long = take(&store, 6, &mut none).expect("first");
        // Its own limit is one slot, which is taken: it waits.
        assert!(take(&store, 1, &mut blocked).is_none());
        assert!(take(&store, 6, &mut late).is_some(), "five slots stay free");
    }

    #[test]
    fn a_waiter_goes_first_and_is_dated_again_for_its_next_slot() {
        let dir = TestDir::new("slots-order");
        let store = Store::new(&dir);
        let (mut a, mut b) = (None, None);
        let first = take(&store, 1, &mut a).expect("a");
        assert!(take(&store, 1, &mut b).is_none());
        assert!(take(&store, 1, &mut a).is_none());
        drop(first);
        assert!(take(&store, 1, &mut a).is_none(), "b waited longer");
        let second = take(&store, 1, &mut b).expect("b");
        drop(second);
        assert!(take(&store, 1, &mut a).is_some(), "then a");
    }

    #[test]
    fn a_waiter_whose_owner_is_gone_is_cleared_and_reviewers_go_before_workers() {
        let dir = TestDir::new("slots-gone");
        let store = Store::new(&dir);
        let (mut holder, mut gone, mut worker, mut reviewer) = (None, None, None, None);
        let held = take(&store, 1, &mut holder).expect("holder");
        assert!(take(&store, 1, &mut gone).is_none());
        drop(gone);
        assert!(take(&store, 1, &mut worker).is_none());
        assert!(
            store
                .take_slot(1, 0, &mut reviewer)
                .expect("slots")
                .is_none()
        );
        drop(held);
        assert!(take(&store, 1, &mut worker).is_none(), "the reviewer first");
        assert!(
            store
                .take_slot(1, 0, &mut reviewer)
                .expect("slots")
                .is_some()
        );
    }

    #[test]
    fn a_borrowed_slot_skips_the_queue_and_is_lent_once() {
        let dir = TestDir::new("slots-borrow");
        let store = Store::new(&dir);
        let (mut parent, mut other) = (None, None);
        let _held = take(&store, 1, &mut parent).expect("parent");
        assert!(take(&store, 1, &mut other).is_none());
        let loan = store.borrow_slot("d-1").expect("loan");
        assert!(store.borrow_slot("d-1").is_none());
        drop(loan);
        assert!(store.borrow_slot("d-1").is_some());
    }
}
