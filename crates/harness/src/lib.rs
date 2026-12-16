//! Durable, bounded scheduling of exactly one local operation: checking an
//! exported HEARTH receipt against a separately retained pin. No worker code,
//! callbacks, processes, approval authority or access to the staged files.
//!
//! The trusted host keeps the receipt and pin; only a commitment is queued.
//! All times are Unix seconds. A failed database commit requires inspecting the
//! history before retrying. Cancellation fences recorded results, not CPU work.
//!
//! ```
//! use hearth_core::State;
//! use hearth_harness::{Scheduler, Evidence, Outcome};
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let root = tempfile::tempdir()?;
//! let mut store = hearth_runtime::Store::init(root.path().join("store"))?;
//! let source = store.propose("example.txt", b"read only", 120)?;
//! let pin = source.tip().to_owned(); // Retained before the later export.
//! let id = &source.proposal.run_id;
//! let bytes = serde_json::to_vec(&store.export(id)?)?;
//! let input = Evidence::new(&bytes, &pin)?;
//! let mut queue = Scheduler::init(root.path().join("queue"))?;
//! let start = source.proposal.created_at;
//! queue.schedule(id, input, start, start + 120)?;
//! let lease = queue.claim("11111111111111111111111111111111")?.ok_or("no job")?;
//! let result = queue.check(&lease, input)?;
//! let trusted_tip = result.tip().to_owned();
//! drop(queue);
//! let history = Scheduler::open(root.path().join("queue"))?.history(id)?;
//! assert_eq!(history.verify(&trusted_tip, input)?, Outcome::Consistent { recorded: State::Proposed });
//! assert_eq!(store.export(id)?, source); // It was never approved.
//! assert!(!root.path().join("store/stage/example.txt").exists());
//! # Ok(()) }
//! ```
mod event;
mod journal;
#[cfg(test)]
mod tests;

pub use event::{Entry, Event, Evidence, History, Outcome, Status};
use hearth_core::valid_hex;
use journal::{Snapshot, save_last, snapshot};
use rusqlite::{Connection, TransactionBehavior};
use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use thiserror::Error;

/// Queue v1 bounds: retained jobs, concurrent leases, tries, lease duration.
pub const MAX_JOBS: usize = 128;
pub const MAX_ACTIVE: usize = 4;
pub const MAX_ATTEMPTS: u8 = 3;
pub const LEASE_SECONDS: u64 = 30;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum Error {
    #[error("expected bounded evidence, hexadecimal identifiers and a valid time window")]
    Input,
    #[error("identifier already bound to different evidence or timing")]
    Conflict,
    #[error("queue is full; retain it and start another queue")]
    Full,
    #[error("unknown job")]
    NotFound,
    #[error("job is already terminal")]
    Terminal,
    #[error("no checked outcome to verify")]
    NotChecked,
    #[error("lease lost, elapsed or issued for another run")]
    Stale,
    #[error("invalid or regressing host clock")]
    Clock,
    #[error("invalid queue path, owner or permissions")]
    UnsafeStore,
    #[error("unsupported or inconsistent queue")]
    Corrupt,
    #[error("journal operation failed; inspect the queue before retrying")]
    Journal(#[from] rusqlite::Error),
    #[error("queue I/O failure")]
    Io(#[from] std::io::Error),
    #[error("queue encoding failure")]
    Json(#[from] serde_json::Error),
    #[error("secure randomness unavailable")]
    Random(#[from] getrandom::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

/// A run-local fence, not a credential. Reusing the same worker label after
/// a restart does not extend or renew an old lease.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lease {
    job: String,
    claim_tip: String,
    commitment: String,
    until: u64,
}

impl Lease {
    pub fn job(&self) -> &str {
        &self.job
    }
    pub fn commitment(&self) -> &str {
        &self.commitment
    }
    pub fn until(&self) -> u64 {
        self.until
    }
}

enum Change {
    Append(History, Event),
    Same(Option<History>),
}

/// A single-owner queue. Multiple trusted callers may open separate handles.
/// All writes take the SQLite writer lock before sampling the clock.
pub struct Scheduler {
    db: Connection,
    now: fn() -> Result<u64>,
}

fn now() -> Result<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Error::Clock)?
        .as_secs())
}

impl Scheduler {
    /// Create a new private directory. Never reuse a StageText store.
    pub fn init(path: impl AsRef<Path>) -> Result<Self> {
        Ok(Self {
            db: journal::connect(path.as_ref(), true)?,
            now,
        })
    }

    /// Validate journal identity, format and history. No automatic migration.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Ok(Self {
            db: journal::connect(path.as_ref(), false)?,
            now,
        })
    }

    /// An as-recorded snapshot. This does not advance deadlines or extend leases.
    pub fn history(&mut self, id: &str) -> Result<History> {
        let tx = self.db.transaction()?;
        let state = snapshot(&tx)?;
        tx.commit()?;
        Ok(state.find(id)?.history.clone())
    }

    /// Use a unique opaque 32-character lowercase hexadecimal job ID.
    /// Repeating the exact input and window returns the existing history,
    /// even after the deadline. A job ID cannot be repurposed.
    pub fn schedule(
        &mut self,
        id: &str,
        evidence: Evidence<'_>,
        due: u64,
        deadline: u64,
    ) -> Result<History> {
        if !valid_hex(id, 32) || due >= deadline {
            return Err(Error::Input);
        }
        let commitment = evidence.commitment();
        self.update(|queue, at| {
            if let Some(job) = queue.jobs.iter().find(|j| j.history.job == id) {
                if job.history.spec()? != (commitment.as_str(), due, deadline) {
                    return Err(Error::Conflict);
                }
                return Ok(Change::Same(Some(job.history.clone())));
            }
            if deadline <= at {
                return Err(Error::Input);
            }
            if queue.jobs.len() == MAX_JOBS {
                return Err(Error::Full);
            }
            Ok(Change::Append(
                History::empty(queue.id.clone(), id.to_owned()),
                Event::Scheduled {
                    commitment,
                    due,
                    deadline,
                },
            ))
        })?
        .ok_or(Error::Corrupt)
    }

    /// Sweep elapsed leases and deadlines, then claim one due job in
    /// (due, deadline, job ID) order. No background timers or callbacks.
    pub fn claim(&mut self, worker: &str) -> Result<Option<Lease>> {
        if !valid_hex(worker, 32) {
            return Err(Error::Input);
        }
        let next = self.update(|queue, at| {
            if queue
                .jobs
                .iter()
                .filter(|j| matches!(j.projection.status, Status::Checking { .. }))
                .count()
                >= MAX_ACTIVE
            {
                return Ok(Change::Same(None));
            }
            let candidate = queue
                .jobs
                .iter()
                .filter_map(|j| match j.projection.status {
                    Status::Waiting { due } if due <= at => {
                        Some(((due, j.projection.deadline, &j.history.job), j))
                    }
                    _ => None,
                })
                .min_by_key(|(key, _)| *key);
            let Some((_, job)) = candidate else {
                return Ok(Change::Same(None));
            };
            Ok(Change::Append(
                job.history.clone(),
                Event::Claimed {
                    worker: worker.into(),
                    epoch: job.projection.attempts + 1,
                },
            ))
        })?;
        next.map(|h| {
            let Status::Checking { until, .. } = h.fold()?.status else {
                return Err(Error::Corrupt);
            };
            Ok(Lease {
                until,
                claim_tip: h.tip().into(),
                commitment: h.spec()?.0.into(),
                job: h.job,
            })
        })
        .transpose()
    }

    /// Compute the only permitted check outside the write transaction. The
    /// host records the result only for the exact current, nonexpired claim.
    /// A wrong pin or malformed receipt is a recorded negative outcome.
    pub fn check(&mut self, lease: &Lease, evidence: Evidence<'_>) -> Result<History> {
        if evidence.commitment() != lease.commitment {
            return Err(Error::Conflict);
        }
        let outcome = evidence.check();
        self.update(|queue, _| {
            let job = queue.find(&lease.job)?;
            let Status::Checking { worker, epoch, .. } = &job.projection.status else {
                return Err(Error::Stale);
            };
            if job.history.tip() != lease.claim_tip {
                return Err(Error::Stale);
            }
            Ok(Change::Append(
                job.history.clone(),
                Event::Checked {
                    worker: worker.clone(),
                    epoch: *epoch,
                    outcome,
                },
            ))
        })?
        .ok_or(Error::Corrupt)
    }

    /// Cancel pending or claimed work. A committed verdict cannot be erased.
    pub fn cancel(&mut self, id: &str) -> Result<History> {
        self.update(|queue, _| {
            let job = queue.find(id)?;
            match job.projection.status {
                Status::Waiting { .. } | Status::Checking { .. } => {
                    Ok(Change::Append(job.history.clone(), Event::Cancelled))
                }
                Status::Cancelled => Ok(Change::Same(Some(job.history.clone()))),
                _ => Err(Error::Terminal),
            }
        })?
        .ok_or(Error::Corrupt)
    }

    fn update(
        &mut self,
        decide: impl FnOnce(&Snapshot, u64) -> Result<Change>,
    ) -> Result<Option<History>> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut state = snapshot(&tx)?;
        let at = (self.now)()?;
        if at < state.watermark || at > i64::MAX as u64 {
            return Err(Error::Clock);
        }
        if at != state.watermark
            && tx.execute(
                "UPDATE queue SET watermark=?1 WHERE singleton=1",
                [at as i64],
            )? != 1
        {
            return Err(Error::Corrupt);
        }
        for job in &mut state.jobs {
            if let Some(event) = job.projection.timeout(at) {
                job.history.append(at, event)?;
                job.projection = job.history.fold()?;
                save_last(&tx, &job.history)?;
            }
        }
        let result = match decide(&state, at) {
            Ok(Change::Append(mut history, event)) => {
                history.append(at, event)?;
                save_last(&tx, &history)?;
                Ok(Some(history))
            }
            Ok(Change::Same(history)) => Ok(history),
            // A rejected command must not resurrect an elapsed claim by
            // rolling back the timeout or the clock watermark.
            Err(e) => Err(e),
        };
        tx.commit()?;
        result
    }
}

impl Snapshot {
    fn find(&self, id: &str) -> Result<&journal::Job> {
        self.jobs
            .iter()
            .find(|j| j.history.job == id)
            .ok_or(Error::NotFound)
    }
}
