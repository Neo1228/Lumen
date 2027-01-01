//! What has been coloured, and the workers that are colouring.
//!
//! An entry asked for in this frame or the last stays, however many there are: what is drawn is
//! bounded by the screen, and dropping one of them would parse it again every frame. A worker's
//! entry stays until its result is read. At most [`WORKERS`] run at once; what has to wait is
//! asked for again when one of them finishes, which marks the view dirty.

use super::{Highlighter, Limit, LineColours, Outcome};
use lumen_core::textlines::TextLines;
use lumen_editor::structural::Grammar;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

/// Entries kept beyond those in use.
pub(super) const KEPT: usize = 24;
/// Workers at once.
pub(super) const WORKERS: usize = 2;
/// Largest expected work parsed on the interface thread, and the most it does in one frame.
pub(super) const SYNC_WORK: u64 = 48 * 1024;
pub(super) const FRAME_WORK: u64 = 96 * 1024;
/// The deadline of a parse on the interface thread, and on a worker.
const SYNC_TIME: Duration = Duration::from_millis(20);
const WORKER_TIME: Duration = Duration::from_secs(1);
/// A worker's work limit for a text of `n` expected units: this many times that.
const WORKER_SLACK: u64 = 8;

/// Colours by line; `None` for a line the tokenizer still colours.
pub(in crate::view) type Table = Rc<Vec<Option<LineColours>>>;
/// A [`Table`] before it is shared: what a worker can send.
pub(super) type Lines = Vec<Option<LineColours>>;
/// Colours a whole text: the lines, or `None` when the limit passed, and the work done.
pub(super) type Job = Box<dyn FnOnce(Limit) -> (Option<Lines>, u64) + Send>;

pub(super) enum Key {
    /// A fenced block, by its language and the text last asked for.
    Block(Grammar, String),
    File(Arc<TextLines>),
    /// A diff by its path and patch.
    Diff(String, String),
}

/// What a worker sends back.
struct Done {
    highlighter: Option<Box<Highlighter>>,
    lines: Option<Lines>,
}

struct Entry {
    key: Key,
    /// The frame it was last asked for in.
    used: u64,
    table: Option<Table>,
    highlighter: Option<Box<Highlighter>>,
    job: Option<Receiver<Done>>,
    /// The limit passed or the worker died: the tokenizer colours this one.
    failed: bool,
    /// Expected work of a text that does not grow.
    cost: u64,
    /// It passed the limit on this thread: only a worker tries again.
    overran: bool,
}

impl Entry {
    fn new(key: Key, used: u64) -> Self {
        Self {
            key,
            used,
            table: None,
            highlighter: None,
            job: None,
            failed: false,
            cost: 0,
            overran: false,
        }
    }

    /// Take what the worker sent, if it has; `true` when something arrived.
    fn read(&mut self) -> bool {
        let Some(receiver) = &self.job else {
            return false;
        };
        match receiver.try_recv() {
            Ok(done) => {
                self.job = None;
                self.highlighter = done.highlighter;
                match done.lines {
                    Some(lines) => self.table = Some(Rc::new(lines)),
                    None => self.fail(),
                }
            }
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => {
                self.job = None;
                self.fail();
            }
        }
        true
    }

    fn fail(&mut self) {
        self.failed = true;
        self.table = None;
        self.highlighter = None;
    }
}

#[derive(Default)]
struct Store {
    entries: Vec<Entry>,
    frame: u64,
    /// Work done on this thread in this frame.
    spent: u64,
    #[cfg(test)]
    parses: usize,
}

impl Store {
    /// Make room, sparing what this frame and the last one asked for and what a worker holds.
    fn trim(&mut self, room: usize) {
        while self.entries.len() + room > KEPT {
            let oldest = self
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| e.job.is_none() && e.used + 1 < self.frame)
                .min_by_key(|(_, e)| e.used)
                .map(|(at, _)| at);
            let Some(at) = oldest else {
                return;
            };
            self.entries.remove(at);
        }
    }

    /// Whether work expected to take `cost` units may run on this thread now.
    fn fits(&self, cost: u64) -> bool {
        cost <= SYNC_WORK && self.spent + cost <= FRAME_WORK
    }

    /// The entry of the block that now holds `text`, made when there is none.
    fn block_entry(&mut self, grammar: Grammar, text: &str) -> usize {
        let frame = self.frame;
        let known = |e: &Entry| match &e.key {
            Key::Block(g, known) if *g == grammar => Some(known.len()),
            _ => None,
        };
        let exact = self
            .entries
            .iter()
            .position(|e| matches!(&e.key, Key::Block(g, k) if *g == grammar && k == text));
        // A block that grew: the longest start of it that no other block of this frame holds.
        let at = exact.or_else(|| {
            self.entries
                .iter()
                .enumerate()
                .filter(|(_, e)| {
                    e.used < frame
                        && matches!(&e.key, Key::Block(g, k)
                            if *g == grammar && text.starts_with(k.as_str()))
                })
                .max_by_key(|(_, e)| known(e))
                .map(|(at, _)| at)
        });
        at.unwrap_or_else(|| {
            self.trim(1);
            let key = Key::Block(grammar, String::new());
            self.entries.push(Entry::new(key, frame));
            self.entries.len() - 1
        })
    }

    /// The limit of a parse on this thread: what is left of the frame.
    fn sync_limit(&self) -> Limit {
        Limit {
            work: FRAME_WORK.saturating_sub(self.spent),
            time: SYNC_TIME,
        }
    }

    fn count(&mut self) {
        #[cfg(test)]
        {
            self.parses += 1;
        }
    }
}

/// What the workers of one interface thread share with it.
#[derive(Default)]
struct Shared {
    running: Arc<AtomicUsize>,
    arrived: Arc<AtomicBool>,
}

thread_local! {
    static STORE: RefCell<Store> = RefCell::new(Store::default());
    static SHARED: Shared = Shared::default();
}

/// Counts a worker while it lives, also one that panics, and then asks for a redraw.
struct Running {
    running: Arc<AtomicUsize>,
    arrived: Arc<AtomicBool>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.running.fetch_sub(1, Ordering::SeqCst);
        self.arrived.store(true, Ordering::SeqCst);
        lumen_framework::wake();
    }
}

/// What tests read of this thread's store.
#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub(in crate::view) struct Seen {
    /// Parses started since the thread began.
    pub parses: usize,
    /// Work done on this thread in the current frame.
    pub spent: u64,
    pub entries: usize,
    pub running: usize,
}

#[cfg(test)]
pub(in crate::view) fn seen() -> Seen {
    let running = SHARED.with(|shared| shared.running.load(Ordering::SeqCst));
    STORE.with_borrow(|store| Seen {
        parses: store.parses,
        spent: store.spent,
        entries: store.entries.len(),
        running,
    })
}

#[cfg(test)]
thread_local! {
    /// The next worker dies instead of working.
    static DOOM_NEXT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(in crate::view) fn doom_next_worker() {
    DOOM_NEXT.set(true);
}

/// A free worker, reserved until it is dropped.
fn reserve() -> Option<Running> {
    SHARED.with(|shared| {
        (shared.running.load(Ordering::SeqCst) < WORKERS).then(|| {
            shared.running.fetch_add(1, Ordering::SeqCst);
            Running {
                running: Arc::clone(&shared.running),
                arrived: Arc::clone(&shared.arrived),
            }
        })
    })
}

fn spawn(worker: Running, work: impl FnOnce() -> Done + Send + 'static) -> Receiver<Done> {
    let (sender, receiver) = mpsc::channel();
    #[cfg(test)]
    let doomed = DOOM_NEXT.replace(false);
    lumen_core::jobs::spawn_counted(move || {
        // Dropped after the result is sent, so a woken reader finds it.
        let _worker = worker;
        #[cfg(test)]
        assert!(!doomed, "this worker was told to die");
        // The receiver goes away with its entry; the result is then not wanted.
        let _ = sender.send(work());
    });
    receiver
}

/// The limit of a worker's parse of `cost` expected units.
fn worker_limit(cost: u64) -> Limit {
    Limit {
        work: cost.saturating_mul(WORKER_SLACK).max(FRAME_WORK),
        time: WORKER_TIME,
    }
}

/// A view is about to be built: results are read and the frame's budget starts over.
pub(in crate::view) fn begin_frame() {
    STORE.with_borrow_mut(|store| {
        store.frame += 1;
        store.spent = 0;
        // A result read now is as fresh as a request: it lasts until it is asked for.
        let frame = store.frame;
        for entry in &mut store.entries {
            if entry.read() {
                entry.used = frame;
            }
        }
        store.trim(0);
    });
}

/// Whether a worker finished since the last call: the view is then out of date.
pub(in crate::view) fn arrived() -> bool {
    SHARED.with(|shared| shared.arrived.swap(false, Ordering::SeqCst))
}

/// The colours of a block that may still grow.
pub(super) fn stream(grammar: Grammar, text: &str, live: bool) -> Option<Table> {
    STORE.with_borrow_mut(|store| {
        let at = store.block_entry(grammar, text);
        let frame = store.frame;
        let (spent, limit) = (store.spent, store.sync_limit());
        let entry = store.entries.get_mut(at)?;
        entry.used = frame;
        let here = |cost| (cost <= SYNC_WORK && spent + cost <= FRAME_WORK).then_some(limit);
        let (work, parsed) = advance(entry, grammar, text, live, here);
        let table = entry.table.clone();
        store.spent += work;
        if parsed {
            store.count();
        }
        table
    })
}

/// Bring a block's entry up to `text`. `here` gives the limit when a cost may be parsed on this
/// thread. Returns the work done here and whether a parse was started.
fn advance(
    entry: &mut Entry,
    grammar: Grammar,
    text: &str,
    live: bool,
    here: impl FnOnce(u64) -> Option<Limit>,
) -> (u64, bool) {
    if let Key::Block(_, known) = &mut entry.key
        && known != text
    {
        text.clone_into(known);
    }
    if entry.failed || entry.job.is_some() {
        return (0, false);
    }
    if entry.highlighter.is_none() {
        entry.highlighter = Highlighter::new(grammar).map(Box::new);
    }
    let Some(highlighter) = &mut entry.highlighter else {
        return (0, false);
    };
    if !highlighter.needs_parse(text, live) {
        return (0, false);
    }
    let cost = highlighter.expected_work(text);
    let mut spent = 0;
    if let Some(limit) = here(cost) {
        let before = highlighter.work();
        let outcome = highlighter.update(text, live, limit);
        spent = highlighter.work() - before;
        if outcome != Outcome::Overrun {
            entry.table = Some(Rc::new(highlighter.table()));
            return (spent, true);
        }
        // More than expected: a worker has longer. The last colours stay meanwhile.
    }
    let Some(worker) = reserve() else {
        return (spent, false);
    };
    let Some(mut highlighter) = entry.highlighter.take() else {
        return (spent, false);
    };
    let text = text.to_owned();
    entry.job = Some(spawn(worker, move || {
        let outcome = highlighter.update(&text, live, worker_limit(cost));
        let lines = (outcome != Outcome::Overrun).then(|| highlighter.table());
        Done {
            highlighter: Some(highlighter),
            lines,
        }
    }));
    (spent, true)
}

/// The colours of a text that does not grow. `is` finds its entry; `key`, `cost` (the work
/// expected) and `job` describe it the first time.
pub(super) fn whole(
    is: impl Fn(&Key) -> bool,
    key: impl FnOnce() -> Key,
    cost: impl FnOnce() -> u64,
    job: impl Fn() -> Job,
) -> Option<Table> {
    STORE.with_borrow_mut(|store| {
        let frame = store.frame;
        let at = match store.entries.iter().position(|e| is(&e.key)) {
            Some(at) => {
                let entry = store.entries.get_mut(at)?;
                // One that waits for a worker is tried once a frame, not once a row.
                if std::mem::replace(&mut entry.used, frame) == frame {
                    return entry.table.clone();
                }
                at
            }
            None => {
                store.trim(1);
                let mut entry = Entry::new(key(), frame);
                entry.cost = cost();
                store.entries.push(entry);
                store.entries.len() - 1
            }
        };
        let entry = store.entries.get(at)?;
        if entry.failed || entry.table.is_some() || entry.job.is_some() {
            return entry.table.clone();
        }
        let cost = entry.cost;
        if !entry.overran && store.fits(cost) {
            let (lines, work) = job()(store.sync_limit());
            store.spent += work;
            store.count();
            let entry = store.entries.get_mut(at)?;
            entry.overran = lines.is_none();
            entry.table = lines.map(Rc::new);
            if !entry.overran {
                return entry.table.clone();
            }
        }
        let worker = reserve()?;
        let job = job();
        let receiver = spawn(worker, move || Done {
            highlighter: None,
            lines: job(worker_limit(cost)).0,
        });
        store.count();
        store.entries.get_mut(at)?.job = Some(receiver);
        None
    })
}
