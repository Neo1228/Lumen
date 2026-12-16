//! Closed-world operation set: exactly one non-empty UTF-8 note in a private stage.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// A single note fits in memory, including during verification.
pub const MAX_TEXT_BYTES: usize = 65_536;
/// The host does not allow proposals that remain valid indefinitely.
pub const MAX_TTL_SECONDS: u64 = 3_600;
pub const MAX_RECEIPT_BYTES: usize = 16_384;
pub const POLICY: &str = "single-owner/create-only/v1";

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum Invalid {
    #[error("expected [a-z0-9][a-z0-9_-]{{0,47}}.txt, in the store's stage only")]
    Target,
    #[error("expected 1..=65536 bytes of nonblank UTF-8 without terminal or direction controls")]
    Text,
    #[error("expected a lifetime from 1 to 3600 seconds")]
    Ttl,
    #[error("unknown policy, malformed identifier, or invalid metadata")]
    Metadata,
    #[error("content does not match this reviewed proposal")]
    Content,
    #[error("invalid event sequence, chain, or approval binding")]
    Chain,
    #[error("receipt does not match the independently retained tip")]
    Pin,
    #[error("unrecognized or oversized evidence document")]
    Evidence,
}

pub fn hex(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        s.push(ALPHABET[(byte >> 4) as usize] as char);
        s.push(ALPHABET[(byte & 15) as usize] as char);
    }
    s
}

pub fn sha256(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

pub(crate) fn commitment(domain: &[u8], value: &impl Serialize) -> Result<String, Invalid> {
    let bytes = serde_json::to_vec(value).map_err(|_| Invalid::Evidence)?;
    let mut hash = Sha256::new();
    hash.update(domain);
    hash.update(bytes);
    Ok(hex(&hash.finalize()))
}

pub fn valid_hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn valid_name(s: &str) -> bool {
    let Some(stem) = s.strip_suffix(".txt") else {
        return false;
    };
    let alnum = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    (1..=48).contains(&stem.len())
        && alnum(stem.as_bytes()[0])
        && stem.bytes().all(|b| alnum(b) || b == b'-' || b == b'_')
}

/// The host, not the submitter, defines the structural acceptance contract.
/// This is not a factual or semantic review of the note.
pub fn note(bytes: &[u8]) -> Result<&str, Invalid> {
    if bytes.is_empty() || bytes.len() > MAX_TEXT_BYTES {
        return Err(Invalid::Text);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| Invalid::Text)?;
    if text.trim().is_empty()
        || text.chars().any(|c| {
            (c.is_control() && !matches!(c, '\n' | '\t'))
                || matches!(c, '\u{061c}' | '\u{200b}'..='\u{200f}' |
                     '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
        })
    {
        return Err(Invalid::Text);
    }
    Ok(text)
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Instance {
    pub id: String,
    pub uid: u32,
    pub root_device: u64,
    pub root_inode: u64,
    pub stage_inode: u64,
    pub witness_inode: u64,
    pub location_sha256: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    StageText,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Contract {
    NonblankNoteV1,
}

/// An approval binds every field, including the host-controlled store and expiration.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proposal {
    pub schema: u8,
    pub run_id: String,
    pub instance: Instance,
    pub action: Action,
    pub target: String,
    pub bytes: u64,
    pub content_sha256: String,
    pub policy: String,
    pub contract: Contract,
    pub created_at: u64,
    pub expires_at: u64,
}

impl Proposal {
    pub fn new(
        instance: Instance,
        run_id: String,
        target: String,
        input: &[u8],
        now: u64,
        ttl: u64,
    ) -> Result<Self, Invalid> {
        note(input)?;
        let proposal = Self {
            schema: 1,
            instance,
            run_id,
            target,
            bytes: input.len() as u64,
            content_sha256: sha256(input),
            action: Action::StageText,
            contract: Contract::NonblankNoteV1,
            policy: POLICY.to_owned(),
            created_at: now,
            expires_at: now.checked_add(ttl).ok_or(Invalid::Ttl)?,
        };
        proposal.validate()?;
        Ok(proposal)
    }

    pub fn validate(&self) -> Result<(), Invalid> {
        if !valid_name(&self.target) {
            return Err(Invalid::Target);
        }
        if !(1..=MAX_TTL_SECONDS).contains(&self.expires_at.saturating_sub(self.created_at)) {
            return Err(Invalid::Ttl);
        }
        if self.schema != 1
            || self.policy != POLICY
            || !valid_hex(&self.run_id, 32)
            || !valid_hex(&self.instance.id, 32)
            || !valid_hex(&self.instance.location_sha256, 64)
            || !valid_hex(&self.content_sha256, 64)
            || !(1..=MAX_TEXT_BYTES as u64).contains(&self.bytes)
            || self.instance.stage_inode == self.instance.witness_inode
        {
            return Err(Invalid::Metadata);
        }
        Ok(())
    }

    pub fn digest(&self) -> Result<String, Invalid> {
        self.validate()?;
        commitment(b"HEARTH:proposal:1\0", self)
    }

    /// Re-run policy-independent acceptance before dispatch and after reading the staged artifact.
    pub fn verify_content(&self, input: &[u8]) -> Result<(), Invalid> {
        self.validate()?;
        note(input)?;
        if input.len() as u64 != self.bytes || sha256(input) != self.content_sha256 {
            return Err(Invalid::Content);
        }
        Ok(())
    }
}
