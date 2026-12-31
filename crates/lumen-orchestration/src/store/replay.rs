//! Rebuilding a run from its log, reading only what was appended since the last read.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::SystemTime;

use serde::de::IgnoredAny;

use super::MAX_READ_BYTES;
use crate::error::OrchestrationError;
use crate::model::{Event, OrchestrationConfig, RUN_FORMAT, Run, RunMeta, apply_event};

/// Bytes before the read position checked again, to tell an appended log from a rewritten one.
const TAIL_CHECK: usize = 64;

/// What tells one version of a log file from another without reading it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
    /// The file's identity (inode): compaction replaces the file.
    file: u64,
}

impl Stamp {
    pub(super) fn of(meta: &fs::Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt as _;
        #[cfg(unix)]
        let file = meta.ino();
        #[cfg(not(unix))]
        let file = 0;
        Self {
            len: meta.len(),
            modified: meta.modified().ok(),
            file,
        }
    }
}

/// A replayed log and how far into it the replay got.
pub(super) struct Replay {
    pub(super) stamp: Stamp,
    /// End of the last complete line applied.
    offset: u64,
    tail: Vec<u8>,
    pub(super) created: bool,
    pub(super) run: Run,
    /// A record only a newer Lumen understands was met.
    newer: bool,
    /// When it was last read, in reads of this process.
    pub(super) used: u64,
}

pub(super) static CACHE: LazyLock<Mutex<HashMap<PathBuf, Replay>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[cfg(test)]
thread_local! {
    /// Logs this thread replayed from the start.
    pub(super) static FULL_REPLAYS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Replay {
    pub(super) fn full(
        path: &Path,
        run_id: &str,
        stamp: Stamp,
    ) -> Result<Self, OrchestrationError> {
        #[cfg(test)]
        FULL_REPLAYS.with(|count| count.set(count.get() + 1));
        let bytes = fs::read(path).map_err(|err| {
            OrchestrationError::io(format!("cannot read {}", path.display()), err)
        })?;
        let mut replay = Self {
            stamp,
            offset: 0,
            tail: Vec::new(),
            created: false,
            newer: false,
            used: 0,
            run: Run::new(RunMeta {
                id: run_id.to_owned(),
                goal: String::new(),
                repo: None,
                base_branch: None,
                workspace: String::new(),
                created_at: 0,
                depth: 0,
                config: OrchestrationConfig::default(),
                format: RUN_FORMAT,
                parent: None,
                base_commit: None,
            }),
        };
        replay.apply(&bytes);
        Ok(replay)
    }

    /// Apply what was appended. `None` when the file was rewritten and needs a full replay.
    pub(super) fn extend(mut self, path: &Path, stamp: Stamp) -> Option<Self> {
        if stamp.file != self.stamp.file || stamp.len < self.offset || stamp.len == self.stamp.len {
            return None;
        }
        let mut file = File::open(path).ok()?;
        file.seek(SeekFrom::Start(self.offset - self.tail.len() as u64))
            .ok()?;
        let mut bytes = Vec::new();
        file.take(MAX_READ_BYTES).read_to_end(&mut bytes).ok()?;
        if !bytes.starts_with(&self.tail) {
            return None;
        }
        let known = self.tail.len();
        self.apply(&bytes[known..]);
        self.stamp = stamp;
        Some(self)
    }

    /// Apply the complete lines of `bytes`, which start at `offset`.
    fn apply(&mut self, bytes: &[u8]) {
        let complete = bytes
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(0, |end| end + 1);
        for line in bytes[..complete].split(|byte| *byte == b'\n') {
            let Ok(event) = serde_json::from_slice::<Event>(line) else {
                // A record cut short is never whole JSON. Whole JSON that means nothing here
                // was written by a newer Lumen.
                self.newer |= serde_json::from_slice::<IgnoredAny>(line).is_ok();
                continue;
            };
            if matches!(event, Event::RunCreated { .. }) {
                self.created = true;
            }
            apply_event(&mut self.run, event);
        }
        self.run.read_only = self.newer || self.run.meta.format > RUN_FORMAT;
        self.offset += complete as u64;
        let mut seen = std::mem::take(&mut self.tail);
        seen.extend_from_slice(&bytes[..complete]);
        self.tail = seen.split_off(seen.len().saturating_sub(TAIL_CHECK));
    }
}
