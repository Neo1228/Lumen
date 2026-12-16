//! Queue v1. A check reports the historical receipt state, never a live file verdict.
use crate::{Error, LEASE_SECONDS, MAX_ATTEMPTS, Result};
use hearth_core::{Invalid, MAX_RECEIPT_BYTES, Receipt, State, sha256, valid_hex};
use serde::{Deserialize, Serialize};

pub(crate) const MAX_EVENTS: usize = 1 + 2 * MAX_ATTEMPTS as usize;

/// Only the commitment is journalled. Retain the exact bytes and independent pin
/// outside the queue so another worker can check them after a restart.
#[derive(Clone, Copy)]
pub struct Evidence<'a> {
    bytes: &'a [u8],
    pin: &'a str,
}

impl<'a> Evidence<'a> {
    pub fn new(bytes: &'a [u8], pin: &'a str) -> Result<Self> {
        if bytes.is_empty() || bytes.len() > MAX_RECEIPT_BYTES || !valid_hex(pin, 64) {
            return Err(Error::Input);
        }
        Ok(Self { bytes, pin })
    }

    pub fn commitment(self) -> String {
        // Two fixed-width lowercase hex strings, never serialized receipt bytes.
        sha256(format!("HEARTH:check:1\0{}{}", sha256(self.bytes), self.pin).as_bytes())
    }

    pub(crate) fn check(self) -> Outcome {
        match Receipt::check(self.bytes, self.pin).and_then(|r| r.state()) {
            Ok(recorded) => Outcome::Consistent { recorded },
            Err(Invalid::Pin) => Outcome::WrongPin,
            Err(_) => Outcome::InvalidReceipt,
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Outcome {
    Consistent { recorded: State },
    WrongPin,
    InvalidReceipt,
}

/// Lease expiry and receipt validity are independent. Status is as of the
/// last committed event, not a live authorization or a proof of identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Waiting {
        due: u64,
    },
    Checking {
        worker: String,
        epoch: u8,
        until: u64,
    },
    Checked(Outcome),
    Expired,
    Exhausted,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    Scheduled {
        commitment: String,
        due: u64,
        deadline: u64,
    },
    Claimed {
        worker: String,
        epoch: u8,
    },
    LeaseElapsed,
    Checked {
        worker: String,
        epoch: u8,
        outcome: Outcome,
    },
    Expired,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub seq: u8,
    pub at: u64,
    pub previous: String,
    pub event: Event,
    pub hash: String,
}

/// A bounded, versioned run. Replayed against a separate tip for export.
/// The chain includes the queue and job IDs to prevent cross-job substitution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct History {
    pub schema: u8,
    pub queue: String,
    pub job: String,
    pub entries: Vec<Entry>,
}

impl History {
    pub(crate) fn empty(queue: String, job: String) -> Self {
        Self {
            schema: 1,
            queue,
            job,
            entries: Vec::new(),
        }
    }

    pub fn tip(&self) -> &str {
        self.entries.last().map_or("", |e| e.hash.as_str())
    }

    fn link(&self, seq: u8, at: u64, previous: &str, event: &Event) -> Result<String> {
        Ok(sha256(&serde_json::to_vec(&(
            "HEARTH:queue:1",
            &self.queue,
            &self.job,
            seq,
            at,
            previous,
            event,
        ))?))
    }

    pub(crate) fn append(&mut self, at: u64, event: Event) -> Result<()> {
        if self.entries.len() >= MAX_EVENTS {
            return Err(Error::Corrupt);
        }
        let seq = (self.entries.len() + 1) as u8;
        let previous = self.tip().to_owned();
        let hash = self.link(seq, at, &previous, &event)?;
        self.entries.push(Entry {
            seq,
            at,
            previous,
            event,
            hash,
        });
        self.fold()?;
        Ok(())
    }

    /// Rebuild the recorded state without re-running anything. Obtain
    /// expected_tip separately; the hash chain is not a signature.
    pub fn replay(&self, expected_tip: &str) -> Result<Status> {
        let state = self.fold()?;
        if self.tip() != expected_tip {
            return Err(Error::Corrupt);
        }
        Ok(state.status)
    }

    /// Check both the journal and its recorded verdict with the original
    /// input. A consistent receipt may itself record an inconclusive state.
    pub fn verify(&self, expected_tip: &str, evidence: Evidence<'_>) -> Result<Outcome> {
        let Status::Checked(outcome) = self.replay(expected_tip)? else {
            return Err(Error::NotChecked);
        };
        if self.spec()?.0 != evidence.commitment() {
            return Err(Error::Conflict);
        }
        if outcome != evidence.check() {
            return Err(Error::Corrupt);
        }
        Ok(outcome)
    }

    pub(crate) fn spec(&self) -> Result<(&str, u64, u64)> {
        let Some(Event::Scheduled {
            commitment,
            due,
            deadline,
        }) = self.entries.first().map(|e| &e.event)
        else {
            return Err(Error::Corrupt);
        };
        if !valid_hex(commitment, 64) || due >= deadline {
            return Err(Error::Corrupt);
        }
        Ok((commitment, *due, *deadline))
    }

    pub(crate) fn fold(&self) -> Result<Projection> {
        if self.schema != 1
            || !valid_hex(&self.queue, 32)
            || !valid_hex(&self.job, 32)
            || !(1..=MAX_EVENTS).contains(&self.entries.len())
        {
            return Err(Error::Corrupt);
        }
        let (_, due, deadline) = self.spec()?;
        let mut projection = Projection {
            status: Status::Waiting { due },
            attempts: 0,
            deadline,
        };
        let mut previous = "";
        let mut at = 0;
        for (index, entry) in self.entries.iter().enumerate() {
            if index + 1 != entry.seq as usize
                || entry.previous != previous
                || entry.at < at
                || entry.hash != self.link(entry.seq, entry.at, previous, &entry.event)?
            {
                return Err(Error::Corrupt);
            }
            if index == 0 {
                if entry.at >= deadline {
                    return Err(Error::Corrupt);
                }
            } else {
                projection.transition(entry.at, &entry.event)?;
            }
            previous = &entry.hash;
            at = entry.at;
        }
        Ok(projection)
    }
}

pub(crate) struct Projection {
    pub status: Status,
    pub attempts: u8,
    pub deadline: u64,
}

impl Projection {
    pub(crate) fn timeout(&self, at: u64) -> Option<Event> {
        match self.status {
            Status::Checking { .. } | Status::Waiting { .. } if at >= self.deadline => {
                Some(Event::Expired)
            }
            Status::Checking { until, .. } if at >= until => Some(Event::LeaseElapsed),
            _ => None,
        }
    }

    fn transition(&mut self, at: u64, event: &Event) -> Result<()> {
        use Status::*;
        if let Some(required) = self.timeout(at)
            && &required != event
        {
            return Err(Error::Corrupt);
        }
        self.status = match (&self.status, event) {
            (Waiting { .. } | Checking { .. }, Event::Expired) if at >= self.deadline => Expired,
            (Waiting { .. } | Checking { .. }, Event::Cancelled) => Cancelled,
            (Waiting { due }, Event::Claimed { worker, epoch })
                if at >= *due
                    && *epoch == self.attempts + 1
                    && *epoch <= MAX_ATTEMPTS
                    && valid_hex(worker, 32) =>
            {
                self.attempts = *epoch;
                Checking {
                    worker: worker.clone(),
                    epoch: *epoch,
                    until: at.saturating_add(LEASE_SECONDS).min(self.deadline),
                }
            }
            (Checking { until, epoch, .. }, Event::LeaseElapsed) if at >= *until => {
                let due = until.saturating_add(1 << (*epoch - 1));
                if *epoch == MAX_ATTEMPTS || due >= self.deadline {
                    Exhausted
                } else {
                    Waiting { due }
                }
            }
            (
                Checking { worker, epoch, .. },
                Event::Checked {
                    worker: by,
                    epoch: generation,
                    outcome,
                },
            ) if worker == by && epoch == generation => Checked(*outcome),
            _ => return Err(Error::Corrupt),
        };
        Ok(())
    }
}
