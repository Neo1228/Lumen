//! Fuzzy ranking of the file index off the UI thread, shared by Quick Open, the `@` popup and the
//! new tab omnibox. Only the newest query counts; the rows of the last finished one stay until its
//! rows arrive, and are marked as not current meanwhile.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lumen_core::jobs::{Job, JobPoll};
use lumen_workspace::quick::{QuickIndex, rank_until};

/// Up to this many paths rank in well under a frame, so the rows are there with the keystroke.
const INLINE_PATHS: usize = 4_000;

/// The ranking itself; a test puts a gate in front of it.
pub(crate) type RankRun = Arc<dyn Fn(&Request, &AtomicBool) -> Option<Vec<String>> + Send + Sync>;

pub(crate) struct Request {
    pub(crate) root: PathBuf,
    pub(crate) index: Arc<QuickIndex>,
    pub(crate) query: String,
    pub(crate) recent: Vec<String>,
    pub(crate) limit: usize,
}

impl Request {
    pub(crate) fn run(&self, stop: &AtomicBool) -> Option<Vec<String>> {
        rank_until(&self.index, &self.query, &self.recent, self.limit, stop)
    }
}

/// A request before anything is copied for it: asked on every frame.
#[derive(Clone, Copy)]
pub(crate) struct Ask<'a> {
    pub(crate) root: &'a Path,
    pub(crate) index: &'a Arc<QuickIndex>,
    pub(crate) query: &'a str,
    pub(crate) recent: &'a [String],
    pub(crate) limit: usize,
}

impl Ask<'_> {
    fn is(&self, request: &Request) -> bool {
        self.query == request.query
            && self.limit == request.limit
            && Arc::ptr_eq(self.index, &request.index)
            && self.root == request.root
            && self.recent == request.recent
    }
}

pub(crate) struct Ranked {
    pub(crate) rows: Vec<String>,
    /// The rows answer what was asked, not an earlier query.
    pub(crate) current: bool,
}

struct RankJob {
    request: Arc<Request>,
    stop: Arc<AtomicBool>,
    job: Job<Option<Vec<String>>>,
}

impl Drop for RankJob {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
struct Slot {
    shown: Option<(Arc<Request>, Vec<String>)>,
    pending: Option<RankJob>,
}

/// One surface's ranked rows. Reading may start the job, so views can ask through `&self`.
pub(crate) struct Ranker {
    slot: RefCell<Slot>,
    pub(crate) run: RankRun,
    pub(crate) inline_paths: usize,
}

impl Default for Ranker {
    fn default() -> Self {
        Self {
            slot: RefCell::default(),
            run: Arc::new(Request::run),
            inline_paths: INLINE_PATHS,
        }
    }
}

impl Ranker {
    pub(crate) fn rows(&self, ask: Ask<'_>) -> Ranked {
        let mut slot = self.slot.borrow_mut();
        // Rows of another workspace are never shown.
        if slot
            .shown
            .as_ref()
            .is_some_and(|(request, _)| request.root != ask.root)
        {
            slot.shown = None;
        }
        if let Some((request, rows)) = &slot.shown
            && ask.is(request)
        {
            let rows = rows.clone();
            slot.pending = None;
            return Ranked {
                rows,
                current: true,
            };
        }
        if !slot
            .pending
            .as_ref()
            .is_some_and(|pending| ask.is(&pending.request))
        {
            let request = Arc::new(Request {
                root: ask.root.to_path_buf(),
                index: Arc::clone(ask.index),
                query: ask.query.to_owned(),
                recent: ask.recent.to_vec(),
                limit: ask.limit,
            });
            let stop = Arc::new(AtomicBool::new(false));
            if ask.index.tracked.len() + ask.index.ignored.len() <= self.inline_paths {
                let rows = (self.run)(&request, &stop).unwrap_or_default();
                slot.shown = Some((request, rows.clone()));
                slot.pending = None;
                return Ranked {
                    rows,
                    current: true,
                };
            }
            let (run, work, flag) = (
                Arc::clone(&self.run),
                Arc::clone(&request),
                Arc::clone(&stop),
            );
            slot.pending = Some(RankJob {
                request,
                stop,
                job: Job::spawn(move || run(&work, &flag)),
            });
        }
        Ranked {
            rows: slot
                .shown
                .as_ref()
                .map(|(_, rows)| rows.clone())
                .unwrap_or_default(),
            current: false,
        }
    }

    /// Take a finished job's rows. True when there are new ones.
    pub(crate) fn poll(&self) -> bool {
        let mut slot = self.slot.borrow_mut();
        let Some(pending) = slot.pending.as_ref() else {
            return false;
        };
        let rows = match pending.job.poll() {
            JobPoll::Pending => return false,
            JobPoll::Done(rows) => rows,
            JobPoll::Lost => Some(Vec::new()),
        };
        let done = slot.pending.take();
        match (done, rows) {
            (Some(done), Some(rows)) => {
                slot.shown = Some((Arc::clone(&done.request), rows));
                true
            }
            _ => false,
        }
    }

    pub(crate) fn busy(&self) -> bool {
        self.slot.borrow().pending.is_some()
    }

    /// The rows on screen are those of a query that is no longer the typed one.
    pub(crate) fn outdated(&self) -> bool {
        let slot = self.slot.borrow();
        slot.pending.as_ref().is_some_and(|pending| {
            slot.shown
                .as_ref()
                .is_none_or(|(shown, _)| shown.query != pending.request.query)
        })
    }
}
