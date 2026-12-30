//! The store writer: `sessions.json` is written on a worker thread, not on the UI thread.
//!
//! The UI thread encodes what to write (cheap: unchanged sessions are cached) and hands it over
//! together with the cross-process store lock; the worker checks that no other process wrote in
//! between, writes (temp file, fsync, rename), releases the lock and reports back. One write is in
//! flight at a time, so requests that arrive meanwhile coalesce into the next one (last write
//! wins). A failure is kept and surfaced ([`SaveStatus::Failed`]) and retried with backoff.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, SystemTime};

use lumen_core::fsutil::FileLock;

use super::StoreStamp;
use super::journal::{self, DeltaPayload};
use lumen_companion::snapshot_share::CompanionShare;
use lumen_store::scrub;
use lumen_store::stream::{MainPayload, RecordPayload};

/// A delta this small is carried into a new journal, and kept when the snapshot write fails.
const SMALL_DELTA_BYTES: u64 = 64 * 1024;
/// Longest a store write waits for the writes it depends on.
const AFTER_WAIT: Duration = Duration::from_secs(30);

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

/// A checkpoint replacing the journal on compaction.
pub(super) struct CompactJournal {
    pub(super) checkpoint: RecordPayload,
    /// Include the save's delta after the checkpoint when it is small (keeps recovery logs useful
    /// and replay idempotent); large deltas are already in the checkpoint.
    pub(super) keep_delta: bool,
    /// Purged sessions: the journal this one replaces goes, and every copy of the store loses
    /// their records.
    pub(super) purge: Vec<String>,
}

/// Stats of one journal write.
#[derive(Debug, Default)]
pub(super) struct JournalDone {
    /// Delta line appended before the snapshot/journal when it had to be durable first.
    pub(super) appended: Option<u64>,
    /// Bytes of a replaced journal (header, checkpoint and optional delta).
    pub(super) compacted: Option<u64>,
    /// Bytes of the delta carried inside the compacted journal.
    pub(super) carried: u64,
}

/// One write handed to the worker.
pub(super) struct WriteJob {
    pub(super) store: PathBuf,
    pub(super) log: PathBuf,
    /// What to write as `sessions.json` and the digest to record once written.
    pub(super) main: Option<(MainPayload, u64)>,
    pub(super) companion: Option<(Arc<CompanionShare>, String, u64)>,
    /// Journal delta for this save. With a compaction it is appended to the old journal first,
    /// so a crash between snapshot and journal replacement still recovers the new state.
    pub(super) delta: Option<DeltaPayload>,
    pub(super) compact: Option<CompactJournal>,
    /// The snapshot digest the journal header should name when no main payload is written.
    pub(super) base_digest: u64,
    /// The store stamps this process last merged; the write is refused when either moved on.
    pub(super) expect: StoreStamp,
    /// Held until the write is done (never read: dropping it releases the lock).
    #[allow(
        dead_code,
        reason = "held for its Drop: it releases the store lock when the job ends"
    )]
    pub(super) lock: Option<FileLock>,
    /// Writes that must be durable before this one starts: closed by their writer.
    pub(super) after: Option<Receiver<()>>,
}

/// How a write ended.
#[derive(Debug)]
pub(super) enum WriteDone {
    Written {
        main: Option<(u64, u64)>,
        companion: Option<u64>,
        journal: JournalDone,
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

pub(super) fn stamp_of(path: &std::path::Path) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

fn store_stamp(store: &std::path::Path, log: &std::path::Path) -> StoreStamp {
    StoreStamp {
        store: stamp_of(store),
        log: stamp_of(log),
    }
}

/// Run one job on the calling thread (synchronous saves and the worker thread).
pub(super) fn run(job: WriteJob) -> WriteDone {
    // Nothing is ever sent: the channel closes when the writer it waits for drops its end. One
    // that never does fails this write, which is retried, instead of wedging the writer thread.
    if let Some(after) = &job.after
        && after.recv_timeout(AFTER_WAIT) == Err(mpsc::RecvTimeoutError::Timeout)
    {
        return WriteDone::Failed(std::io::Error::from(std::io::ErrorKind::TimedOut).to_string());
    }
    if store_stamp(&job.store, &job.log) != job.expect {
        return WriteDone::Stale;
    }
    let mut journal_done = JournalDone::default();
    let append_before = job.compact.is_some() && job.log.exists();
    let log_len_before = if append_before {
        std::fs::metadata(&job.log).ok().map(|meta| meta.len())
    } else {
        None
    };
    if let Some(delta) = &job.delta
        && (job.compact.is_none() || append_before)
    {
        if job.compact.is_none() && !job.log.exists() {
            return WriteDone::Failed(format!("{}: journal missing", job.log.display()));
        }
        match journal::append_delta(&job.log, delta) {
            Ok(bytes) => journal_done.appended = Some(bytes),
            Err(err) => {
                return WriteDone::Failed(format!("{}: {err}", job.log.display()));
            }
        }
    }
    let mut main = None;
    let mut main_digest = job.base_digest;
    if let Some((payload, digest)) = &job.main {
        match payload.write_private(&job.store) {
            Ok((bytes, _file_digest)) => {
                main = Some((*digest, bytes));
                main_digest = *digest;
            }
            Err(err) => {
                // A small delta stays: the journal still names the old snapshot, so it is
                // replayed, and it may be the only copy of the newest turns. A large one is
                // taken back, or every retry would grow the journal by the whole history.
                if let Some(len) = log_len_before
                    && job
                        .delta
                        .as_ref()
                        .is_some_and(|delta| delta.bytes() > SMALL_DELTA_BYTES)
                    && let Ok(file) = std::fs::OpenOptions::new().write(true).open(&job.log)
                {
                    let _ = file.set_len(len);
                }
                return WriteDone::Failed(format!("{}: {err}", job.store.display()));
            }
        }
    }
    if let Some(compact) = &job.compact {
        let carried = job
            .delta
            .as_ref()
            .filter(|_delta| compact.keep_delta)
            .filter(|delta| delta.bytes() <= SMALL_DELTA_BYTES);
        match journal::write_compacted(&job.log, main_digest, &compact.checkpoint, carried) {
            Ok(_)
                if !compact.purge.is_empty()
                    && !(journal::remove_previous(&job.log)
                        && scrub::copies(
                            &job.store,
                            &job.log,
                            &compact.purge,
                            job.lock.is_some(),
                        )) =>
            {
                return WriteDone::Failed(lumen_i18n::tr(
                    "korean.msg.the_data_folder_is_not_writable",
                ));
            }
            Ok(bytes) => {
                journal_done.compacted = Some(bytes);
                journal_done.carried = carried.map_or(0, DeltaPayload::bytes);
            }
            Err(err) => return WriteDone::Failed(format!("{}: {err}", job.log.display())),
        }
    }
    let mut companion = None;
    if let Some((share, text, digest)) = &job.companion
        && share.publish(text).is_ok()
    {
        companion = Some(*digest);
    }
    WriteDone::Written {
        main,
        companion,
        journal: journal_done,
    }
}

impl SaveWorker {
    pub(super) fn spawn() -> Self {
        // Unbounded: one write in flight at a time, on both queues.
        let (tx, jobs) = mpsc::channel::<WriteJob>();
        let (done_tx, rx) = mpsc::channel::<WriteDone>();
        std::thread::spawn(lumen_i18n::inherit(move || {
            while let Ok(job) = jobs.recv() {
                let outcome = run(job);
                if done_tx.send(outcome).is_err() {
                    break;
                }
                lumen_core::jobs::notify_completion();
            }
        }));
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
                Some(WriteDone::Failed(lumen_i18n::tr(
                    "korean.msg.the_save_worker_stopped",
                )))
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A disk too full for the snapshot may still have taken the small delta: it is the only
    /// copy of the newest turns once the app quits.
    #[test]
    fn a_failed_snapshot_write_keeps_the_small_delta() {
        let dir = lumen_common::testutil::TestDir::new("writer-delta");
        // A folder in the way of the store: the snapshot cannot be written.
        let (store, log) = (dir.join("sessions.json"), dir.join("sessions.log.jsonl"));
        std::fs::create_dir_all(store.join("in-the-way")).expect("dir");
        std::fs::write(&log, "{\"journal\":1,\"base\":7}\n").expect("journal");
        let delta = journal::delta_payload(&[], |_| None, |_| None, &[], "{}").expect("delta");
        let job = WriteJob {
            expect: store_stamp(&store, &log),
            store,
            log: log.clone(),
            main: Some((
                MainPayload::Stream {
                    splice: lumen_store::stream::Splice::from_parts(String::new(), String::new()),
                    blobs: Vec::new(),
                },
                1,
            )),
            companion: None,
            delta: Some(delta),
            compact: Some(CompactJournal {
                checkpoint: RecordPayload {
                    head: String::new(),
                    blobs: Vec::new(),
                    tail: String::new(),
                },
                keep_delta: true,
                purge: Vec::new(),
            }),
            base_digest: 0,
            lock: None,
            after: None,
        };
        assert!(matches!(run(job), WriteDone::Failed(_)));
        let journal = std::fs::read_to_string(&log).expect("journal");
        assert_eq!(journal.lines().count(), 2, "{journal}");
    }

    #[test]
    fn a_store_write_starts_only_after_the_writes_it_depends_on() {
        let dir = lumen_common::testutil::TestDir::new("writer-after");
        let (store, log) = (dir.join("sessions.json"), dir.join("sessions.log"));
        let (done, after) = mpsc::channel::<()>();
        let job = WriteJob {
            expect: store_stamp(&store, &log),
            store,
            log,
            main: None,
            companion: None,
            delta: None,
            compact: None,
            base_digest: 0,
            lock: None,
            after: Some(after),
        };
        let writing = std::thread::spawn(move || matches!(run(job), WriteDone::Written { .. }));
        std::thread::sleep(Duration::from_millis(50));
        assert!(!writing.is_finished());
        drop(done);
        assert!(writing.join().is_ok_and(|written| written));
    }
}
