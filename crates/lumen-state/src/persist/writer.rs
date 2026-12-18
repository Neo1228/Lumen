//! The store writer: `sessions.json` is written on a worker thread, not on the UI thread.
//!
//! The UI thread encodes what to write (cheap: unchanged sessions are cached) and hands it over
//! together with the cross-process store lock; the worker checks that no other process wrote in
//! between, writes (temp file, fsync, rename), releases the lock and reports back. One write is in
//! flight at a time, so requests that arrive meanwhile coalesce into the next one (last write
//! wins). A failure is kept and surfaced ([`SaveStatus::Failed`]) and retried with backoff.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, SystemTime};

use lumen_core::fsutil::{FileLock, write_private};

use super::stream::MainPayload;

/// What the UI shows about persistence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveStatus {
    /// Nothing waits to be written.
    Idle,
    /// Another Lumen process holds the store lock; retrying.
    Waiting,
    /// A write is in flight.
    Saving,
    /// The last write failed (the reason); a retry is scheduled.
    Failed(String),
}

/// The stamp of the store file other processes change: (modified, length).
pub(super) type Stamp = Option<(SystemTime, u64)>;

/// One write handed to the worker.
pub(super) struct WriteJob {
    pub(super) store: PathBuf,
    /// What to write as `sessions.json` and the digest to record once written.
    pub(super) main: Option<(MainPayload, u64)>,
    pub(super) companion: Option<(PathBuf, String, u64)>,
    /// The store stamp this process last merged; the write is refused when the file moved on.
    pub(super) expect: Stamp,
    /// Held until the write is done (never read: dropping it releases the lock).
    #[allow(
        dead_code,
        reason = "held for its Drop: it releases the store lock when the job ends"
    )]
    pub(super) lock: Option<FileLock>,
}

/// How a write ended.
#[derive(Debug)]
pub(super) enum WriteDone {
    Written {
        main: Option<(u64, u64)>,
        companion: Option<u64>,
    },
    /// Another process wrote the store after our last merge: merge first, then save again.
    Stale,
    Failed(String),
}

pub(super) struct SaveWorker {
    tx: Sender<WriteJob>,
    rx: Receiver<WriteDone>,
    pub(super) in_flight: bool,
}

pub(super) fn stamp_of(path: &std::path::Path) -> Stamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

fn run(job: WriteJob) -> WriteDone {
    if stamp_of(&job.store) != job.expect {
        return WriteDone::Stale;
    }
    let mut main = None;
    if let Some((payload, digest)) = &job.main {
        match payload.write_private(&job.store) {
            Ok(bytes) => main = Some((*digest, bytes)),
            Err(err) => return WriteDone::Failed(format!("{}: {err}", job.store.display())),
        }
    }
    let mut companion = None;
    if let Some((path, text, digest)) = &job.companion
        && write_private(path, text).is_ok()
    {
        companion = Some(*digest);
    }
    WriteDone::Written { main, companion }
}

impl SaveWorker {
    pub(super) fn spawn() -> Self {
        let (tx, jobs) = mpsc::channel::<WriteJob>();
        let (done_tx, rx) = mpsc::channel::<WriteDone>();
        std::thread::spawn(move || {
            while let Ok(job) = jobs.recv() {
                let outcome = run(job);
                if done_tx.send(outcome).is_err() {
                    break;
                }
            }
        });
        Self {
            tx,
            rx,
            in_flight: false,
        }
    }

    /// Hand a write over. False when the worker is gone.
    pub(super) fn submit(&mut self, job: WriteJob) -> bool {
        if self.tx.send(job).is_err() {
            return false;
        }
        self.in_flight = true;
        true
    }

    /// The finished write, if any.
    pub(super) fn poll(&mut self) -> Option<WriteDone> {
        match self.rx.try_recv() {
            Ok(done) => {
                self.in_flight = false;
                Some(done)
            }
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.in_flight = false;
                Some(WriteDone::Failed("the save worker stopped".into()))
            }
        }
    }

    /// Wait up to `limit` for the write in flight (exit).
    pub(super) fn wait(&mut self, limit: Duration) -> Option<WriteDone> {
        if !self.in_flight {
            return None;
        }
        match self.rx.recv_timeout(limit) {
            Ok(done) => {
                self.in_flight = false;
                Some(done)
            }
            Err(_) => None,
        }
    }
}
