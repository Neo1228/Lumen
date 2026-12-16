use crate::{Invalid, MAX_RECEIPT_BYTES, Proposal, policy::commitment};
use serde::{Deserialize, Serialize};

const MAX_EVENTS: usize = 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Proposed,
    Approved,
    Rejected,
    Expired,
    Intent,
    Verified,
    ObservedMatch,
    Conflict,
    Unknown,
    Refuted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Missing,
    Inaccessible,
    Namespace,
    Metadata,
    Digest,
    Sync,
    Interrupted,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub device: u64,
    pub inode: u64,
    pub uid: u32,
    pub links: u64,
    pub mode: u32,
    pub bytes: u64,
    pub sha256: String,
}

impl Observation {
    pub fn matches(&self, proposal: &Proposal) -> bool {
        self.device == proposal.instance.root_device
            && self.uid == proposal.instance.uid
            && self.links == 2
            && self.mode == 0o600
            && self.bytes == proposal.bytes
            && self.sha256 == proposal.content_sha256
    }
}

/// One Intent is both authorization consumption and the execution fence.
/// ObservedMatch means a later observer saw matching bytes and witness, not producer attribution.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Fact {
    Proposed,
    Approved { digest: String },
    Rejected { digest: String },
    Expired,
    Intent { grant_tip: String },
    Verified(Observation),
    ObservedMatch(Observation),
    Conflict,
    Unknown(Reason),
    Refuted(Reason),
}

impl Fact {
    pub fn state(&self) -> State {
        match self {
            Self::Proposed => State::Proposed,
            Self::Approved { .. } => State::Approved,
            Self::Rejected { .. } => State::Rejected,
            Self::Expired => State::Expired,
            Self::Intent { .. } => State::Intent,
            Self::Verified(_) => State::Verified,
            Self::ObservedMatch(_) => State::ObservedMatch,
            Self::Conflict => State::Conflict,
            Self::Unknown(_) => State::Unknown,
            Self::Refuted(_) => State::Refuted,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub seq: u8,
    pub at: u64,
    pub previous: String,
    pub fact: Fact,
    pub hash: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub proposal: Proposal,
    pub proposal_digest: String,
    pub entries: Vec<Entry>,
}

impl Receipt {
    pub fn start(proposal: Proposal) -> Result<Self, Invalid> {
        let at = proposal.created_at;
        let mut receipt = Self {
            proposal_digest: proposal.digest()?,
            proposal,
            entries: Vec::new(),
        };
        receipt.append(at, Fact::Proposed)?;
        Ok(receipt)
    }

    pub fn tip(&self) -> &str {
        self.entries
            .last()
            .map_or(self.proposal_digest.as_str(), |e| e.hash.as_str())
    }

    pub fn state(&self) -> Result<State, Invalid> {
        self.entries
            .last()
            .map(|e| e.fact.state())
            .ok_or(Invalid::Chain)
    }

    pub fn append(&mut self, at: u64, fact: Fact) -> Result<(), Invalid> {
        if self.entries.len() >= MAX_EVENTS {
            return Err(Invalid::Chain);
        }
        let previous = self.tip().to_owned();
        let seq = (self.entries.len() + 1) as u8;
        let hash = commitment(b"HEARTH:entry:1\0", &(seq, at, &previous, &fact))?;
        self.entries.push(Entry {
            seq,
            at,
            previous,
            fact,
            hash,
        });
        if let Err(error) = self.audit() {
            self.entries.pop();
            return Err(error);
        }
        Ok(())
    }

    /// Check shape, causal links, state transitions, timestamps, policy and terminal observations.
    /// With no external tip this establishes internal consistency only.
    pub fn audit(&self) -> Result<(), Invalid> {
        if self.proposal.digest()? != self.proposal_digest
            || !(1..=MAX_EVENTS).contains(&self.entries.len())
        {
            return Err(Invalid::Chain);
        }
        let mut previous = &self.proposal_digest;
        let mut last = self.proposal.created_at;
        let mut state = None;
        for (index, e) in self.entries.iter().enumerate() {
            if e.seq as usize != index + 1
                || e.at < last
                || &e.previous != previous
                || e.hash != commitment(b"HEARTH:entry:1\0", &(e.seq, e.at, previous, &e.fact))?
            {
                return Err(Invalid::Chain);
            }
            let current = e.at < self.proposal.expires_at;
            let valid = match (state, &e.fact) {
                (None, Fact::Proposed) => e.at == self.proposal.created_at,
                (Some(State::Proposed), Fact::Approved { digest }) => {
                    current && digest == &self.proposal_digest
                }
                (Some(State::Proposed | State::Approved), Fact::Rejected { digest }) => {
                    current && digest == &self.proposal_digest
                }
                (Some(State::Approved), Fact::Intent { grant_tip }) => {
                    current && grant_tip == previous
                }
                (Some(State::Proposed | State::Approved | State::Intent), Fact::Expired) => {
                    !current
                }
                (Some(State::Intent), Fact::Verified(o) | Fact::ObservedMatch(o)) => {
                    o.matches(&self.proposal)
                }
                (Some(State::Intent), Fact::Conflict | Fact::Unknown(_)) => true,
                (Some(State::Intent), Fact::Refuted(Reason::Digest | Reason::Metadata)) => true,
                _ => false,
            };
            if !valid {
                return Err(Invalid::Chain);
            }
            previous = &e.hash;
            state = Some(e.fact.state());
            last = e.at;
        }
        Ok(())
    }

    /// Offline audit relative to a trusted tip obtained on a separate channel.
    pub fn check(bytes: &[u8], expected_tip: &str) -> Result<Self, Invalid> {
        if bytes.len() > MAX_RECEIPT_BYTES {
            return Err(Invalid::Evidence);
        }
        let receipt: Self = serde_json::from_slice(bytes).map_err(|_| Invalid::Evidence)?;
        receipt.audit()?;
        if receipt.tip() != expected_tip {
            return Err(Invalid::Pin);
        }
        Ok(receipt)
    }
}
