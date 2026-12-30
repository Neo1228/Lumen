//! Slow work the view asks for (image decodes) without blocking a frame.
//!
//! The view keeps a [`LoadCache`]; a miss starts a worker and shows the fallback. `tick` sees the
//! finished flag and redraws, and the loop keeps polling while a worker runs. Tools and tests that
//! render one picture never call `enable`, so their loads stay synchronous.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

static ENABLED: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicUsize = AtomicUsize::new(0);
static FINISHED: AtomicBool = AtomicBool::new(false);

/// The app redraws on its own, so loads may run on workers (desktop startup).
pub(crate) fn enable() {
    ENABLED.store(true, Ordering::Relaxed);
}

/// A worker is still running or its result has not been shown yet.
pub(crate) fn pending() -> bool {
    RUNNING.load(Ordering::Acquire) > 0 || FINISHED.load(Ordering::Acquire)
}

/// True once after a load finished: the view must rebuild.
pub(crate) fn take_finished() -> bool {
    FINISHED.swap(false, Ordering::AcqRel)
}

#[derive(Debug)]
enum Slot<V> {
    Loading(Receiver<V>),
    Ready(V),
}

/// A small oldest-first cache of values loaded off the UI thread.
#[derive(Debug)]
pub struct LoadCache<K, V> {
    entries: Vec<(K, Slot<V>)>,
    cap: usize,
}

impl<K: PartialEq, V: Clone + Default + Send + 'static> LoadCache<K, V> {
    #[must_use]
    pub const fn new(cap: usize) -> Self {
        Self {
            entries: Vec::new(),
            cap,
        }
    }

    /// The value for `key`, or `V::default()` while `load` runs.
    pub fn get(&mut self, key: K, load: impl FnOnce() -> V + Send + 'static) -> V {
        if let Some((_, slot)) = self.entries.iter_mut().find(|(known, _)| *known == key) {
            if let Slot::Loading(receiver) = slot {
                match receiver.try_recv() {
                    Ok(value) => *slot = Slot::Ready(value),
                    Err(TryRecvError::Empty) => return V::default(),
                    Err(TryRecvError::Disconnected) => *slot = Slot::Ready(V::default()),
                }
            }
            return match slot {
                Slot::Ready(value) => value.clone(),
                Slot::Loading(_) => V::default(),
            };
        }
        let (slot, value) = if ENABLED.load(Ordering::Relaxed) {
            (Slot::Loading(start(load)), V::default())
        } else {
            let value = load();
            (Slot::Ready(value.clone()), value)
        };
        self.entries.push((key, slot));
        while self.entries.len() > self.cap {
            self.entries.remove(0);
        }
        value
    }
}

/// Counts the worker down even when the load unwinds.
struct Running;

impl Drop for Running {
    fn drop(&mut self) {
        FINISHED.store(true, Ordering::Release);
        RUNNING.fetch_sub(1, Ordering::AcqRel);
    }
}

fn start<V: Send + 'static>(load: impl FnOnce() -> V + Send + 'static) -> Receiver<V> {
    // Unbounded: one value per load.
    let (sender, receiver) = channel();
    RUNNING.fetch_add(1, Ordering::AcqRel);
    std::thread::spawn(lumen_i18n::inherit(move || {
        let _running = Running;
        // The cache entry may be gone already; the value is then dropped.
        let _ = sender.send(load());
    }));
    receiver
}
