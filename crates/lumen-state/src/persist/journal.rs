//! The incremental session journal: a tiny header naming the snapshot it extends, one
//! checkpoint line for standalone recovery, and delta lines written on each save.
//!
//! A normal load reads `sessions.json` (streamed), checks that its snapshot digest matches the
//! journal header, skips the recovery checkpoint and replays only the delta lines. When the
//! snapshot is older than the journal or damaged, the log's checkpoint and deltas recover on
//! their own. Compaction writes a fresh snapshot and replaces the journal with its header,
//! checkpoint and, when small, the delta of the save that triggered it.

use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use lumen_core::session::{combine_fingerprints, session_fingerprint};
use lumen_core::textutil::fnv1a64;
use lumen_core::timeutil::now_secs;
use serde::{Deserialize, Serialize};

use super::log::{Delta, apply_delta};
use super::read::split_store;
use super::store::{PERSIST_VERSION, Persisted, per_session};
use lumen_store::stream::{Blob, RecordPayload};

/// The journal header line: schema marker and snapshot digest it extends.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(super) struct Header {
    pub(super) journal: u32,
    pub(super) base: u64,
}

/// Largest journal line read during normal replay; a larger line is skipped like a torn one.
const MAX_LINE_BYTES: u64 = super::MAX_STORE_BYTES;

/// Snapshot digest shared by the writer and the loader: the settings part plus the session-list
/// fingerprint. It names the exact `sessions.json` bytes a journal extends.
pub(super) fn snapshot_digest(rest_json: &str, list_fingerprint: u64) -> u64 {
    fnv1a64(rest_json.as_bytes()) ^ list_fingerprint.wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

/// Digest of a parsed store: settings without sessions plus the session-list fingerprint.
pub(super) fn persisted_digest(persisted: &mut Persisted) -> Option<u64> {
    let borrowed: Vec<_> = persisted.sessions.iter().collect();
    let list = combine_fingerprints(&per_session(&borrowed, session_fingerprint));
    let sessions = std::mem::take(&mut persisted.sessions);
    let rest = serde_json::to_string(&*persisted).ok();
    persisted.sessions = sessions;
    Some(snapshot_digest(&rest?, list))
}

/// Read the first line of a journal as a header; `None` for a legacy log or a damaged file.
pub(super) fn read_header(path: &Path) -> Option<Header> {
    let file = fs::File::open(path).ok()?;
    let mut reader = BufReader::new(file.take(4096));
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let header: Header = serde_json::from_str(line.trim()).ok()?;
    (header.journal == 1).then_some(header)
}

/// Skip one line without holding it, including a multi-MiB checkpoint.
fn skip_line(reader: &mut impl BufRead) -> std::io::Result<bool> {
    let mut skipped = 0u64;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Ok(skipped > 0);
        }
        if let Some(at) = available.iter().position(|&byte| byte == b'\n') {
            reader.consume(at + 1);
            return Ok(true);
        }
        let len = available.len();
        skipped = skipped.saturating_add(len as u64);
        reader.consume(len);
        if skipped > MAX_LINE_BYTES {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "journal line too long",
            ));
        }
    }
}

#[derive(Deserialize)]
struct Record {
    #[serde(default)]
    delta: Option<Delta>,
}

/// Apply the journal's delta lines to a snapshot whose digest matches the header. Returns
/// `Some(bytes_of_deltas)` when the journal belongs to this snapshot, `None` when there is no
/// journal, it is a legacy log, or its header names another snapshot.
pub(super) fn apply_to_snapshot(
    journal: &Path,
    snapshot_digest: u64,
    persisted: &mut Persisted,
) -> Option<u64> {
    let header = read_header(journal)?;
    if header.base != snapshot_digest {
        return None;
    }
    let file = fs::File::open(journal).ok()?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    // Header, then the recovery checkpoint for this snapshot; deltas follow.
    skip_line(&mut reader).ok()?;
    skip_line(&mut reader).ok()?;
    let mut delta_bytes = 0u64;
    loop {
        let mut line = Vec::new();
        let mut limited = (&mut reader).take(MAX_LINE_BYTES + 1);
        let read = limited.read_until(b'\n', &mut line).ok()?;
        if read == 0 {
            break;
        }
        if line.len() as u64 > MAX_LINE_BYTES {
            // Oversized line: skip the rest of it without allocating.
            if !skip_line(&mut reader).unwrap_or(false) {
                break;
            }
            continue;
        }
        delta_bytes = delta_bytes.saturating_add(read as u64);
        let trimmed = line.trim_ascii();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(record) = serde_json::from_slice::<Record>(trimmed) else {
            // A torn last write or a damaged line: skip it and keep the older good state.
            continue;
        };
        if let Some(delta) = record.delta {
            let _ = apply_delta(persisted, delta);
        }
    }
    Some(delta_bytes)
}

/// A delta line ready to append or copy into a compacted journal.
pub(super) struct DeltaPayload {
    pub(super) payload: RecordPayload,
}

impl DeltaPayload {
    pub(super) fn bytes(&self) -> u64 {
        self.payload.bytes() + 1
    }

    pub(super) fn write_to(&self, out: &mut impl Write) -> std::io::Result<u64> {
        let bytes = self.payload.write_to(out)?;
        out.write_all(b"\n")?;
        Ok(bytes + 1)
    }
}

/// Build a delta line from the changed sessions, their patches/full blobs, the order and the
/// settings-only store.
pub(super) fn delta_payload(
    changed: &[(String, u64)],
    patch_of: impl Fn(&str) -> Option<String>,
    mut blob_of: impl FnMut(&str) -> Option<Blob>,
    order: &[&str],
    rest_json: &str,
) -> Option<DeltaPayload> {
    let mut upsert = Vec::new();
    let mut patches = Vec::new();
    for (id, _fingerprint) in changed {
        if let Some(patch) = patch_of(id) {
            patches.push(patch);
        } else {
            upsert.push(blob_of(id)?);
        }
    }
    let ts = now_secs();
    let head = format!("{{\"version\":{PERSIST_VERSION},\"ts\":{ts},\"delta\":{{\"upsert\":");
    let order_json = serde_json::to_string(order).ok()?;
    let joined_patches = patches.join(",");
    let tail =
        format!(",\"patches\":[{joined_patches}],\"order\":{order_json},\"rest\":{rest_json}}}}}");
    Some(DeltaPayload {
        payload: RecordPayload {
            head,
            blobs: upsert,
            tail,
        },
    })
}

/// Build the checkpoint line around a compact store JSON whose sessions array is empty
/// (`{"version":4,"sessions":[],...}`).
pub(super) fn checkpoint_payload(rest_json: &str, blobs: Vec<Blob>) -> Option<RecordPayload> {
    let ts = now_secs();
    const MARKER: &str = "\"sessions\":[]";
    let at = rest_json.find(MARKER)?;
    let before = &rest_json[..at + "\"sessions\":".len()];
    let after = &rest_json[at + MARKER.len()..];
    Some(RecordPayload {
        head: format!("{{\"version\":{PERSIST_VERSION},\"ts\":{ts},\"snapshot\":{before}"),
        blobs,
        tail: format!("{after}}}"),
    })
}

/// The settings of a store on disk plus the newest journal delta's settings, serialized as a
/// compact store with an empty sessions array. Used by the headless session-only writer so it
/// never overwrites settings another process saved.
pub(super) fn disk_rest_json(store: &Path, counter: u64) -> Option<String> {
    let file = fs::File::open(store).ok()?;
    if file.metadata().ok()?.len() > super::MAX_STORE_BYTES {
        return None;
    }
    let rest = split_store(
        file.take(super::MAX_STORE_BYTES + 1),
        256 * 1024,
        0,
        |_enabled| true,
    )
    .ok()?;
    let mut persisted: Persisted = serde_json::from_slice(&rest).ok()?;
    persisted.sessions.clear();
    let journal = store.with_file_name(lumen_core::paths::SESSIONS_LOG_FILE);
    if let Some(latest) = latest_delta_rest(&journal) {
        persisted = latest;
        persisted.sessions.clear();
    }
    persisted.version = PERSIST_VERSION;
    persisted.counter = persisted.counter.max(counter);
    serde_json::to_string(&persisted).ok()
}

#[derive(Deserialize)]
struct RestLine {
    #[serde(default)]
    delta: Option<RestDelta>,
}

#[derive(Deserialize)]
struct RestDelta {
    rest: Persisted,
}

fn latest_delta_rest(journal: &Path) -> Option<Persisted> {
    let file = fs::File::open(journal).ok()?;
    let max_line = usize::try_from(MAX_LINE_BYTES).unwrap_or(usize::MAX);
    let lines = super::log::ReverseLines::new(file, max_line).ok()?;
    for line in lines {
        let Ok(line) = line else {
            continue;
        };
        let Ok(record) = serde_json::from_slice::<RestLine>(&line) else {
            continue;
        };
        if let Some(delta) = record.delta {
            return Some(delta.rest);
        }
    }
    None
}

/// Pretty store splice for the headless writer: `head`, empty sessions array cut, and `tail`.
pub(super) fn pretty_rest_splice(rest_json: &str) -> Option<(String, String)> {
    let persisted: Persisted = serde_json::from_str(rest_json).ok()?;
    let text = serde_json::to_string_pretty(&persisted).ok()?;
    let prefix = format!("{{\n  \"version\": {PERSIST_VERSION},\n  \"sessions\": ");
    let tail = text.strip_prefix(&prefix)?.strip_prefix("[]")?.to_owned();
    Some((prefix, tail))
}

/// Append one delta line to the journal. The file is opened for append and synced so a crash
/// leaves the complete line or a torn tail that recovery skips.
pub(super) fn append_delta(path: &Path, delta: &DeltaPayload) -> std::io::Result<u64> {
    let mut options = OpenOptions::new();
    options.create(true).read(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    // A crash can leave half a line; the next delta must not be glued onto it.
    let mut last = [0_u8];
    let torn = file.seek(SeekFrom::End(-1)).is_ok()
        && file.read_exact(&mut last).is_ok()
        && last != *b"\n";
    if torn {
        file.write_all(b"\n")?;
    }
    let mut out = std::io::BufWriter::with_capacity(64 * 1024, file);
    let bytes = delta.write_to(&mut out)?;
    out.flush()?;
    file = out
        .into_inner()
        .map_err(std::io::IntoInnerError::into_error)?;
    file.sync_data()?;
    Ok(bytes + u64::from(torn))
}

/// Remove the journal a rotation kept beside `path`. False when one is left.
pub(super) fn remove_previous(path: &Path) -> bool {
    match fs::remove_file(PathBuf::from(format!("{}.1", path.display()))) {
        Err(err) => err.kind() == std::io::ErrorKind::NotFound,
        Ok(()) => true,
    }
}

/// Journals this large do not keep their predecessor: it is a third full copy of the history
/// beside the snapshot and the new journal's own checkpoint.
const KEEP_PREVIOUS_BELOW: u64 = 32 * 1024 * 1024;

/// Replace the journal with a new header, checkpoint and optional small delta. The previous
/// journal is kept as `.1` until the new one is written, and after that too while it is small.
pub(super) fn write_compacted(
    path: &Path,
    base: u64,
    checkpoint: &RecordPayload,
    delta: Option<&DeltaPayload>,
) -> std::io::Result<u64> {
    let rotated = PathBuf::from(format!("{}.1", path.display()));
    if path.exists() {
        let _ = fs::remove_file(&rotated);
        let _ = fs::rename(path, &rotated);
    }
    let header = serde_json::to_string(&Header { journal: 1, base })
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    let mut written = 0u64;
    let result = lumen_core::fsutil::write_private_with(path, |file| {
        let mut out = std::io::BufWriter::with_capacity(256 * 1024, file);
        out.write_all(header.as_bytes())?;
        out.write_all(b"\n")?;
        written += header.len() as u64 + 1;
        written += checkpoint.write_to(&mut out)?;
        out.write_all(b"\n")?;
        written += 1;
        if let Some(delta) = delta {
            written += delta.write_to(&mut out)?;
        }
        out.flush()
    });
    match result {
        Ok(()) => {
            // Dropped only once the new journal is on disk at its full length.
            if written >= KEEP_PREVIOUS_BELOW
                && fs::metadata(path).is_ok_and(|meta| meta.len() == written)
            {
                let _ = fs::remove_file(&rotated);
            }
            Ok(written)
        }
        Err(err) => {
            // The old journal is still in `.1`; keep the name lookup on it working.
            if !path.exists() && rotated.exists() {
                let _ = fs::rename(&rotated, path);
            }
            Err(err)
        }
    }
}

#[cfg(test)]
mod rotation_tests {
    #![allow(clippy::expect_used, reason = "test assertions")]

    use super::*;

    fn checkpoint(bytes: u64) -> RecordPayload {
        RecordPayload {
            head: "x".repeat(usize::try_from(bytes).expect("size")),
            blobs: Vec::new(),
            tail: String::new(),
        }
    }

    #[test]
    fn a_small_journal_keeps_its_predecessor_and_a_large_one_does_not() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-journal", "rotate");
        let path = dir.join("sessions.log.jsonl");
        let previous = dir.join("sessions.log.jsonl.1");
        write_compacted(&path, 1, &checkpoint(10), None).expect("first");
        write_compacted(&path, 2, &checkpoint(10), None).expect("second");
        assert!(previous.exists());
        write_compacted(&path, 3, &checkpoint(KEEP_PREVIOUS_BELOW), None).expect("large");
        assert!(!previous.exists(), "the large journal stands alone");
        assert_eq!(read_header(&path).expect("header").base, 3);
    }
}

#[cfg(test)]
mod torn_tail_tests {
    #![allow(clippy::expect_used, reason = "test assertions")]

    use super::*;

    #[test]
    fn a_delta_after_a_torn_line_starts_on_its_own_line() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-journal", "torn");
        let path = dir.join("sessions.log.jsonl");
        fs::write(&path, "{\"half").expect("torn");
        let delta = delta_payload(&[], |_| None, |_| None, &[], "{}").expect("delta");
        append_delta(&path, &delta).expect("append");
        let text = fs::read_to_string(&path).expect("journal");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(serde_json::from_str::<serde_json::Value>(lines[1]).is_ok());
    }
}
