//! Who wrote each line: the agent, the user, or nobody we can name.
//!
//! Authorship is recorded at the moment of a write (an agent file tool, a hook from an agent
//! command-line tool, a save in the editor) and matched to a diff by content. A line whose writer was
//! not observed stays [`LineAuthor::Unknown`]; it is never assigned to somebody by guessing.
//!
//! # What is stored
//!
//! One small JSON file per tracked file under `<data dir>/authorship/<workspace hash>/`. It holds
//! the relative path, a few recent versions as one 64-bit hash per line plus one author letter per
//! line, and the hashes of removed lines with who removed them. No file contents are stored.
//! Versions make undo, revert, checkpoint restore and branch switches exact: content that was seen
//! before gets the authors it had then. Records, versions and workspaces are all bounded.

mod annotate;
mod hooks;
mod state;

#[cfg(test)]
mod tests;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use lumen_core::timeutil::now_secs;
use serde::{Deserialize, Serialize};

use crate::git::matched_pairs;

pub(crate) use annotate::annotate;
pub(crate) use state::SaveTrace;

const DIR_NAME: &str = "authorship";
const LOCK_FILE: &str = ".lock";
/// Larger files are not tracked.
const MAX_FILE_BYTES: usize = 1024 * 1024;
const MAX_FILE_LINES: usize = 20_000;
/// Versions kept per file, and the lines they may hold together.
const MAX_VERSIONS: usize = 12;
const MAX_RECORD_LINES: usize = 24_000;
/// Removed lines remembered per file.
const MAX_REMOVED: usize = 4_000;
/// Files tracked per workspace; the least recently written go first.
const MAX_RECORDS: usize = 500;
/// Workspaces tracked, and how long an untouched one is kept.
const MAX_WORKSPACES: usize = 32;
const MAX_IDLE: Duration = Duration::from_secs(180 * 24 * 60 * 60);
/// Saves by the user this close together are one step, so typing with auto-save does not push
/// every older version out.
const COALESCE_SECS: u64 = 600;

/// Who wrote a line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineAuthor {
    /// An agent's file tool or a hook from an agent command-line tool.
    Agent,
    /// The user, saving in the editor or replacing across the workspace.
    Human,
    /// Not observed: an external change, or written before tracking began.
    #[default]
    Unknown,
}

impl LineAuthor {
    const fn letter(self) -> char {
        match self {
            Self::Agent => 'a',
            Self::Human => 'h',
            Self::Unknown => 'u',
        }
    }

    const fn from_letter(letter: char) -> Self {
        match letter {
            'a' => Self::Agent,
            'h' => Self::Human,
            _ => Self::Unknown,
        }
    }
}

/// Which changed lines the diff view shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AuthorFilter {
    #[default]
    All,
    Agent,
    Human,
}

impl AuthorFilter {
    /// Whether a changed line by `author` passes the filter.
    #[must_use]
    pub fn admits(self, author: LineAuthor) -> bool {
        match self {
            Self::All => true,
            Self::Agent => author == LineAuthor::Agent,
            Self::Human => author == LineAuthor::Human,
        }
    }
}

/// The hash of one line, ignoring its ending and trailing blanks so that line-ending conversion
/// and whitespace trimming on save keep the author.
pub(crate) fn line_hash(line: &str) -> u64 {
    let hex = lumen_common::hash::sha256_hex(line.trim_end().as_bytes());
    u64::from_str_radix(&hex[..16], 16).unwrap_or_default()
}

/// The line hashes of a text file; `None` for binary or oversized content.
pub(crate) fn line_hashes(bytes: &[u8]) -> Option<Vec<u64>> {
    if bytes.len() > MAX_FILE_BYTES {
        return None;
    }
    let text = lumen_common::text_encoding::decode(bytes)
        .map_or_else(|_| String::from_utf8_lossy(bytes), |(text, _)| text.into());
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    if text.contains('\0') {
        return None;
    }
    let mut lines: Vec<&str> = text.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    (lines.len() <= MAX_FILE_LINES).then(|| lines.into_iter().map(line_hash).collect())
}

/// One observed content of a file.
#[derive(Clone, Debug)]
struct Version {
    lines: Vec<u64>,
    authors: Vec<LineAuthor>,
    /// Who produced this content.
    by: LineAuthor,
    at: u64,
}

#[derive(Clone, Debug)]
struct Record {
    path: String,
    /// Oldest first; the last one is the content last observed.
    versions: Vec<Version>,
    /// Lines that disappeared in some step, with who took them out.
    removed: Vec<(u64, LineAuthor)>,
}

#[derive(Serialize, Deserialize)]
struct StoredVersion {
    lines: String,
    authors: String,
    by: char,
    at: u64,
}

#[derive(Serialize, Deserialize)]
struct StoredRecord {
    path: String,
    versions: Vec<StoredVersion>,
    removed: String,
    removed_by: String,
}

fn encode_hashes(hashes: impl Iterator<Item = u64>) -> String {
    hashes.map(|hash| format!("{hash:016x}")).collect()
}

fn decode_hashes(text: &str) -> Option<Vec<u64>> {
    text.as_bytes()
        .chunks(16)
        .map(|chunk| u64::from_str_radix(std::str::from_utf8(chunk).ok()?, 16).ok())
        .collect()
}

impl Record {
    fn to_stored(&self) -> StoredRecord {
        StoredRecord {
            path: self.path.clone(),
            versions: self
                .versions
                .iter()
                .map(|v| StoredVersion {
                    lines: encode_hashes(v.lines.iter().copied()),
                    authors: v.authors.iter().map(|a| a.letter()).collect(),
                    by: v.by.letter(),
                    at: v.at,
                })
                .collect(),
            removed: encode_hashes(self.removed.iter().map(|(hash, _)| *hash)),
            removed_by: self.removed.iter().map(|(_, a)| a.letter()).collect(),
        }
    }

    fn from_stored(stored: StoredRecord) -> Option<Self> {
        let mut versions = Vec::with_capacity(stored.versions.len());
        for v in stored.versions {
            let lines = decode_hashes(&v.lines)?;
            let authors: Vec<LineAuthor> = v.authors.chars().map(LineAuthor::from_letter).collect();
            if lines.len() != authors.len() {
                return None;
            }
            versions.push(Version {
                lines,
                authors,
                by: LineAuthor::from_letter(v.by),
                at: v.at,
            });
        }
        if versions.is_empty() {
            return None;
        }
        let removed = decode_hashes(&stored.removed)?
            .into_iter()
            .zip(stored.removed_by.chars().map(LineAuthor::from_letter))
            .collect();
        Some(Self {
            path: stored.path,
            versions,
            removed,
        })
    }

    fn new(path: &str, lines: Vec<u64>) -> Self {
        let authors = vec![LineAuthor::Unknown; lines.len()];
        Self {
            path: path.to_owned(),
            versions: vec![Version {
                lines,
                authors,
                by: LineAuthor::Unknown,
                at: now_secs(),
            }],
            removed: Vec::new(),
        }
    }

    fn current(&self) -> &Version {
        // `from_stored` and `new` never leave a record without a version.
        &self.versions[self.versions.len() - 1]
    }

    /// The content became `new`, written by `by`.
    fn step(&mut self, new: &[u64], by: LineAuthor) {
        let current = self.current();
        if current.lines == new {
            return;
        }
        let (pairs, complete) = matched_pairs(&current.lines, new);
        let mut matched: Vec<Option<usize>> = vec![None; new.len()];
        let mut kept = vec![false; current.lines.len()];
        for (old, at) in pairs {
            matched[at] = Some(old);
            kept[old] = true;
        }
        let known = self.versions.iter().rev().find(|v| v.lines == new);
        // Past the alignment budget a line may only be called new when the old content had no
        // line like it at all.
        let present: std::collections::HashSet<u64> = if complete {
            std::collections::HashSet::new()
        } else {
            current.lines.iter().copied().collect()
        };
        let authors: Vec<LineAuthor> = (0..new.len())
            .map(|i| match (known, matched[i]) {
                // Seen before: undo, revert or restore gets the authors of that time back.
                (Some(v), None) if v.authors[i] == LineAuthor::Unknown => by,
                (Some(v), _) => v.authors[i],
                (None, Some(old)) => current.authors[old],
                (None, None) if present.contains(&new[i]) => LineAuthor::Unknown,
                (None, None) => by,
            })
            .collect();
        let now = now_secs();
        let coalesce = by == LineAuthor::Human
            && current.by == LineAuthor::Human
            && now.saturating_sub(current.at) < COALESCE_SECS
            && self.versions.len() > 1;
        let base: Option<std::collections::HashSet<u64>> = coalesce.then(|| {
            self.versions[self.versions.len() - 2]
                .lines
                .iter()
                .copied()
                .collect()
        });
        let gone: Vec<(u64, LineAuthor)> = current
            .lines
            .iter()
            .zip(&kept)
            .filter(|(hash, kept)| !**kept && base.as_ref().is_none_or(|b| b.contains(*hash)))
            .map(|(hash, _)| (*hash, by))
            .collect();
        self.removed.extend(gone);
        if coalesce {
            self.versions.pop();
        }
        self.versions.retain(|v| v.lines != new);
        self.versions.push(Version {
            lines: new.to_vec(),
            authors,
            by,
            at: now,
        });
        self.trim();
    }

    fn trim(&mut self) {
        let mut lines: usize = self.versions.iter().map(|v| v.lines.len()).sum();
        while self.versions.len() > 1
            && (self.versions.len() > MAX_VERSIONS || lines > MAX_RECORD_LINES)
        {
            lines -= self.versions.remove(0).lines.len();
        }
        if self.removed.len() > MAX_REMOVED {
            let extra = self.removed.len() - MAX_REMOVED;
            self.removed.drain(..extra);
        }
    }
}

/// Canonical form of a path that may not exist yet.
fn canonical(path: &Path) -> PathBuf {
    if let Ok(found) = lumen_common::paths::canonicalize(path) {
        return found;
    }
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => canonical(parent).join(name),
        _ => path.to_path_buf(),
    }
}

/// The workspace a file belongs to and its `/`-separated path there: the nearest folder with a
/// `.git` entry, else `base`. Every event source and the diff view agree on this key.
fn locate(base: &Path, path: &Path) -> Option<(PathBuf, String)> {
    let full = canonical(&base.join(path));
    let root = full
        .ancestors()
        .skip(1)
        .find(|dir| dir.join(".git").exists())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| canonical(base));
    let relative = full.strip_prefix(&root).ok()?;
    if lumen_common::secret_paths::is_secret_path(relative) {
        return None;
    }
    let rel = relative
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/");
    (!rel.is_empty()).then_some((root, rel))
}

fn name_hash(text: &str, len: usize) -> String {
    let mut hex = lumen_common::hash::sha256_hex(text.as_bytes());
    hex.truncate(len);
    hex
}

fn newest_first(dir: &Path) -> Vec<(SystemTime, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|entry| entry.file_name() != LOCK_FILE)
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    found.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    found
}

/// The authorship store of one data directory. Cheap to clone and usable from worker threads.
#[derive(Clone, Debug)]
pub(crate) struct Tracker {
    dir: PathBuf,
}

impl Tracker {
    pub(crate) fn new(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join(DIR_NAME),
        }
    }

    fn workspace_dir(&self, root: &Path) -> PathBuf {
        self.dir.join(name_hash(&root.to_string_lossy(), 16))
    }

    fn record_path(dir: &Path, rel: &str) -> PathBuf {
        dir.join(format!("{}.json", name_hash(rel, 32)))
    }

    fn read(path: &Path) -> Option<Record> {
        let bytes = fs::read(path).ok()?;
        Record::from_stored(serde_json::from_slice(&bytes).ok()?)
    }

    /// Records of `dir` whose file is gone from `root`: the sources a move can have come from.
    fn vanished(root: &Path, dir: &Path) -> Vec<Record> {
        newest_first(dir)
            .into_iter()
            .filter_map(|(_, path)| Self::read(&path))
            .filter(|record| !root.join(&record.path).exists())
            .collect()
    }

    /// The record of a file that moved to `rel`, judged by content: one of its versions is
    /// exactly `content`, or (for a move with edits) at least half of `content` comes from the
    /// content it held last.
    fn moved_from(candidates: &[Record], content: &[u64]) -> Option<(usize, usize)> {
        if content.is_empty() {
            return None;
        }
        for (index, record) in candidates.iter().enumerate() {
            if let Some(v) = record.versions.iter().rposition(|v| v.lines == content) {
                return Some((index, v));
            }
        }
        let wanted: std::collections::HashSet<u64> = content.iter().copied().collect();
        candidates.iter().enumerate().find_map(|(index, record)| {
            let v = record.versions.iter().rposition(|v| !v.lines.is_empty())?;
            let shared = matched_pairs(&record.versions[v].lines, content).0.len();
            (content.len() >= 4 && shared * 2 >= content.len() && wanted.len() >= 4)
                .then_some((index, v))
        })
    }

    /// `path` (under or absolute to `base`) changed from `before` to `after`, written by `by`.
    /// `None` content means the file does not exist. Binary and oversized files are skipped.
    pub(crate) fn record(
        &self,
        base: &Path,
        path: &Path,
        before: Option<&[u8]>,
        after: Option<&[u8]>,
        by: LineAuthor,
    ) {
        self.record_steps(base, path, before, &[(after, by)]);
    }

    /// Like [`Self::record`] for a change that happened in several steps.
    pub(crate) fn record_steps(
        &self,
        base: &Path,
        path: &Path,
        before: Option<&[u8]>,
        steps: &[(Option<&[u8]>, LineAuthor)],
    ) {
        let Some((root, rel)) = locate(base, path) else {
            return;
        };
        let hashes = |content: Option<&[u8]>| match content {
            Some(bytes) => line_hashes(bytes),
            None => Some(Vec::new()),
        };
        let Some(old) = hashes(before) else {
            return;
        };
        let Some(new) = steps
            .iter()
            .map(|(content, by)| Some((hashes(*content)?, *by)))
            .collect::<Option<Vec<_>>>()
        else {
            return;
        };
        let Some(last) = new.last().map(|(lines, _)| lines) else {
            return;
        };
        if old == *last {
            return;
        }
        let dir = self.workspace_dir(&root);
        let created = !dir.is_dir();
        if lumen_core::fsutil::ensure_private_dir(&dir).is_err() {
            return;
        }
        if created {
            self.prune_workspaces();
        }
        let _lock =
            lumen_core::fsutil::FileLock::acquire(&dir.join(LOCK_FILE), Duration::from_secs(2));
        let file = Self::record_path(&dir, &rel);
        let known = Self::read(&file).filter(|record| record.path == rel);
        let fresh = known.is_none();
        let mut record = match known {
            // Already recorded, for example by both a tool event and a hook.
            Some(record) if record.current().lines == *last => return,
            Some(mut record) => {
                // Whatever differs from what was last observed happened outside our view.
                record.step(&old, LineAuthor::Unknown);
                record
            }
            None => {
                let mut candidates = Self::vanished(&root, &dir);
                let content = if old.is_empty() { last } else { &old };
                match Self::moved_from(&candidates, content) {
                    Some((index, version)) => {
                        let mut record = candidates.swap_remove(index);
                        let _ = fs::remove_file(Self::record_path(&dir, &record.path));
                        let source = record.versions.remove(version);
                        let present: std::collections::HashSet<u64> =
                            source.lines.iter().copied().collect();
                        record.removed.retain(|(hash, _)| !present.contains(hash));
                        record.versions.retain(|v| !v.lines.is_empty());
                        record.versions.push(source);
                        record.path.clone_from(&rel);
                        if !old.is_empty() {
                            record.step(&old, LineAuthor::Unknown);
                        }
                        record
                    }
                    None => Record::new(&rel, old),
                }
            }
        };
        for (lines, by) in &new {
            record.step(lines, *by);
        }
        if let Ok(json) = serde_json::to_vec(&record.to_stored())
            && lumen_core::fsutil::write_private(&file, json).is_ok()
            && fresh
        {
            for (_, old) in newest_first(&dir).into_iter().skip(MAX_RECORDS) {
                let _ = fs::remove_file(old);
            }
        }
    }

    fn prune_workspaces(&self) {
        let now = SystemTime::now();
        for (index, (modified, dir)) in newest_first(&self.dir).into_iter().enumerate() {
            let idle = now.duration_since(modified).unwrap_or_default();
            if index >= MAX_WORKSPACES || idle > MAX_IDLE {
                let _ = fs::remove_dir_all(dir);
            }
        }
    }
}
