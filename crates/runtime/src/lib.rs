//! Single-owner local StageText runtime. The caller, host clock and private store
//! are trusted. This SDK is not a sandbox for plugins or for other local processes.
//! A Store owns the interprocess writer lock until dropped. Keep its lifetime short.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
compile_error!("This release requires macOS or Linux file-descriptor semantics.");

mod files;
mod journal;
#[cfg(test)]
mod tests;

use files::Files;
use hearth_core::{
    Fact, Instance, Invalid, Observation, Proposal, Reason, Receipt, State, hex, note,
};
pub use journal::MAX_RUNS;
use rusqlite::Connection;
use serde::Serialize;
use std::{
    io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use thiserror::Error;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum Error {
    #[error(transparent)]
    Invalid(#[from] Invalid),
    #[error("storage I/O failure: {0}")]
    Io(#[from] io::Error),
    #[error("journal operation failed; check the saved state before retrying")]
    Journal(#[from] rusqlite::Error),
    #[error("journal encoding failure")]
    Json(#[from] serde_json::Error),
    #[error("secure randomness unavailable")]
    Random(#[from] getrandom::Error),
    #[error("another owner operation is in progress")]
    Busy,
    #[error("invalid store location, identity, owner or permissions")]
    UnsafeStore,
    #[error("unsupported or inconsistent journal; no automatic repair")]
    Corrupt,
    #[error("unknown run")]
    NotFound,
    #[error("the digest does not match the reviewed proposal")]
    WrongDigest,
    #[error("operation refused in state {0:?}")]
    WrongState(State),
    #[error("store quota reached; use a fresh store, retaining prior evidence")]
    Quota,
    #[error("invalid or regressing host clock")]
    Clock,
    #[error("commit outcome uncertain; inspect the run and recover only a recorded intent")]
    Pending(#[source] Box<Error>),
}

pub type Result<T> = std::result::Result<T, Error>;

fn random_id() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)?;
    Ok(hex(&bytes))
}

fn now() -> Result<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Error::Clock)?
        .as_secs())
}

fn current_time(r: &Receipt) -> Result<u64> {
    let at = now()?;
    if at < r.entries.last().ok_or(Error::Corrupt)?.at {
        return Err(Error::Clock);
    }
    Ok(at)
}

/// This preview contains the original bytes. Use export() for metadata-only evidence.
#[derive(Debug, Serialize)]
pub struct Preview {
    pub run_id: String,
    pub proposal_digest: String,
    pub state: State,
    pub tip: String,
    pub destination: PathBuf,
    pub proposal: Proposal,
    pub content: String,
    pub valid_at_read: bool,
}

/// Minimal discovery data for when a response was lost after commit.
/// This historical state does not replace a fresh clock and content check.
#[derive(Clone, Debug, Serialize)]
pub struct RunSummary {
    pub run_id: String,
    pub state: State,
    pub created_at: u64,
    pub expires_at: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Verified,
    ObservedMatch,
    Refuted,
    Unverified,
}

/// The terminal record is historical. The verdict describes evidence available now.
#[derive(Clone, Debug, Serialize)]
pub struct Verification {
    pub state: State,
    pub verdict: Verdict,
    pub reason: Option<Reason>,
    pub observation: Option<Observation>,
}

/// The database closes before the advisory lock is released. A dead process
/// drops both handles. Contention fails closed rather than waiting indefinitely.
pub struct Store {
    db: Connection,
    instance: Instance,
    files: Files,
}

impl Store {
    /// Make a new store. Refuses to repurpose even an empty existing directory.
    pub fn init(path: impl AsRef<Path>) -> Result<Self> {
        Self::attach(path.as_ref(), true)
    }
    /// Only open a valid, private store of this exact application and schema version.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::attach(path.as_ref(), false)
    }

    fn attach(path: &Path, create: bool) -> Result<Self> {
        let files = Files::attach(path, create)?;
        let (db, instance) = journal::connect(&files, create)?;
        Ok(Self {
            db,
            instance,
            files,
        })
    }

    pub fn instance(&self) -> &Instance {
        &self.instance
    }

    /// Store an immutable snapshot. A proposal is neither permission nor an instruction to run.
    pub fn propose(&mut self, target: &str, bytes: &[u8], ttl: u64) -> Result<Receipt> {
        note(bytes)?;
        if target.len() > 52 {
            return Err(Invalid::Target.into());
        }
        let tx = journal::begin(&mut self.db)?;
        self.files.check_instance(&self.instance)?;
        let p = Proposal::new(
            self.instance.clone(),
            random_id()?,
            target.to_string(),
            bytes,
            now()?,
            ttl,
        )?;
        let r = Receipt::start(p)?;
        journal::insert(&tx, &r, bytes)?;
        tx.commit()?;
        Ok(r)
    }

    /// Newest proposals first. Never projects a payload or target into the list.
    pub fn list(&self) -> Result<Vec<RunSummary>> {
        self.files.check_instance(&self.instance)?;
        let ids = journal::ids(&self.db)?;
        let mut summaries = Vec::with_capacity(ids.len());
        for run_id in ids {
            let (r, _) = journal::load(&self.db, &self.instance, &run_id)?;
            summaries.push(RunSummary {
                run_id,
                state: r.state()?,
                created_at: r.proposal.created_at,
                expires_at: r.proposal.expires_at,
            });
        }
        Ok(summaries)
    }

    pub fn show(&self, id: &str) -> Result<Preview> {
        self.files.check_instance(&self.instance)?;
        let (r, body) = journal::load(&self.db, &self.instance, id)?;
        let valid_at_read = matches!(r.state()?, State::Proposed | State::Approved)
            && current_time(&r)? < r.proposal.expires_at;
        Ok(Preview {
            run_id: r.proposal.run_id.clone(),
            state: r.state()?,
            tip: r.tip().to_string(),
            proposal_digest: r.proposal_digest,
            destination: self.files.destination(&r.proposal),
            proposal: r.proposal,
            content: String::from_utf8(body).map_err(|_| Error::Corrupt)?,
            valid_at_read,
        })
    }

    /// A digest binds a precise review. It is public, not an authentication credential.
    pub fn approve(&mut self, id: &str, digest: &str) -> Result<Receipt> {
        self.decide(id, digest, true)
    }
    /// Withdrawal is permitted up to (but not after) the consumption fence.
    pub fn reject(&mut self, id: &str, digest: &str) -> Result<Receipt> {
        self.decide(id, digest, false)
    }

    fn decide(&mut self, id: &str, digest: &str, approve: bool) -> Result<Receipt> {
        let tx = journal::begin(&mut self.db)?;
        self.files.check_instance(&self.instance)?;
        let (mut r, _) = journal::load(&tx, &self.instance, id)?;
        if digest != r.proposal_digest {
            return Err(Error::WrongDigest);
        }
        let state = r.state()?;
        if !(state == State::Proposed || state == State::Approved && !approve) {
            return Err(Error::WrongState(state));
        }
        // Sample time *after* acquiring the SQLite write lock and loading the snapshot.
        let at = current_time(&r)?;
        let fact = if at >= r.proposal.expires_at {
            Fact::Expired
        } else if approve {
            Fact::Approved {
                digest: digest.into(),
            }
        } else {
            Fact::Rejected {
                digest: digest.into(),
            }
        };
        r.append(at, fact)?;
        journal::save_last(&tx, &r)?;
        tx.commit()?;
        Ok(r)
    }

    fn claim(&mut self, id: &str) -> Result<(Receipt, Vec<u8>)> {
        let tx = journal::begin(&mut self.db)?;
        self.files.check_instance(&self.instance)?;
        let (mut r, body) = journal::load(&tx, &self.instance, id)?;
        if r.state()? != State::Approved {
            return Err(Error::WrongState(r.state()?));
        }
        let at = current_time(&r)?;
        let fact = if at >= r.proposal.expires_at {
            Fact::Expired
        } else {
            Fact::Intent {
                grant_tip: r.tip().to_owned(),
            }
        };
        r.append(at, fact)?;
        journal::save_last(&tx, &r)?;
        tx.commit()
            .map_err(|e| Error::Pending(Box::new(e.into())))?;
        Ok((r, body))
    }

    /// Consumes the grant at most once. A non-successful receipt is a real outcome,
    /// not permission to call apply() again. Inspect its state before reporting success.
    pub fn apply(&mut self, id: &str) -> Result<Receipt> {
        let (r, body) = self.claim(id)?;
        if r.state()? == State::Expired {
            return Ok(r);
        }
        #[cfg(test)]
        tests::checkpoint(&r, "intent");
        let fact = self.create_output(&r, &body);
        self.finish(&r, fact)
            .map_err(|err| Error::Pending(Box::new(err)))
    }

    fn create_output(&self, r: &Receipt, body: &[u8]) -> Fact {
        let p = &r.proposal;
        if self.files.prepare(p, body).is_err() {
            return Fact::Unknown(Reason::Interrupted);
        }
        #[cfg(test)]
        tests::checkpoint(r, "prepared");
        if self.files.check_instance(&p.instance).is_err() {
            return Fact::Unknown(Reason::Namespace);
        }
        // The last pre-publication check. An expiry discovered after a crash never
        // replaces actual observation: this branch knows linkat was not attempted.
        match current_time(r) {
            Ok(at) if at >= p.expires_at => return Fact::Expired,
            Err(_) => return Fact::Unknown(Reason::Interrupted),
            _ => {}
        }
        match self.files.publish(p) {
            Err(Error::Io(e)) if e.kind() == io::ErrorKind::AlreadyExists => return Fact::Conflict,
            Err(_) => return Fact::Unknown(Reason::Inaccessible),
            Ok(()) => {}
        }
        #[cfg(test)]
        tests::checkpoint(r, "published");
        self.observe_result(p, false)
    }

    fn observe_result(&self, p: &Proposal, recovered: bool) -> Fact {
        if self.files.sync_stage().is_err() {
            return Fact::Unknown(Reason::Sync);
        }
        match self.files.observe(p) {
            Ok(o) if recovered => Fact::ObservedMatch(o),
            Ok(o) => Fact::Verified(o),
            Err(reason @ (Reason::Digest | Reason::Metadata)) => Fact::Refuted(reason),
            Err(reason) => Fact::Unknown(reason),
        }
    }

    fn finish(&mut self, expected: &Receipt, fact: Fact) -> Result<Receipt> {
        let tx = journal::begin(&mut self.db)?;
        let (mut r, _) = journal::load(&tx, &self.instance, &expected.proposal.run_id)?;
        if r.state()? != State::Intent || r.tip() != expected.tip() {
            return Err(Error::Corrupt);
        }
        r.append(current_time(&r)?, fact)?;
        journal::save_last(&tx, &r)?;
        tx.commit()?;
        Ok(r)
    }

    /// Observe only. Missing or unrelated destinations never trigger a second write.
    pub fn recover(&mut self, id: &str) -> Result<Receipt> {
        let r = self.export(id)?;
        if r.state()? != State::Intent {
            return Err(Error::WrongState(r.state()?));
        }
        let fact = self.observe_result(&r.proposal, true);
        self.finish(&r, fact)
            .map_err(|err| Error::Pending(Box::new(err)))
    }

    pub fn export(&self, id: &str) -> Result<Receipt> {
        self.files.check_instance(&self.instance)?;
        Ok(journal::load(&self.db, &self.instance, id)?.0)
    }

    /// Re-read both names, inode, permissions and actual bytes. Never infer that
    /// an unrelated file of equal content proves the reviewed operation succeeded.
    pub fn verify(&self, id: &str) -> Result<Verification> {
        let r = self.export(id)?;
        let state = r.state()?;
        let mut v = Verification {
            state,
            verdict: Verdict::Unverified,
            reason: None,
            observation: None,
        };
        let expected = match &r.entries.last().ok_or(Error::Corrupt)?.fact {
            Fact::Verified(o) | Fact::ObservedMatch(o) => o,
            Fact::Refuted(reason) => {
                v.verdict = Verdict::Refuted;
                v.reason = Some(*reason);
                return Ok(v);
            }
            Fact::Unknown(reason) => {
                v.reason = Some(*reason);
                return Ok(v);
            }
            _ => return Ok(v),
        };
        match self.files.observe(&r.proposal) {
            Ok(o) => {
                v.verdict = if &o != expected {
                    v.reason = Some(Reason::Metadata);
                    Verdict::Refuted
                } else if state == State::Verified {
                    Verdict::Verified
                } else {
                    Verdict::ObservedMatch
                };
                v.observation = Some(o);
            }
            Err(reason) => {
                v.reason = Some(reason);
                if matches!(reason, Reason::Digest | Reason::Metadata) {
                    v.verdict = Verdict::Refuted;
                }
            }
        }
        Ok(v)
    }
}
