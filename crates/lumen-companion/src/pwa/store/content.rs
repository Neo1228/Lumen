//! The whole diff of a waiting approval that is too large for the state snapshot. The desktop
//! writes it beside the snapshot and a phone reads it in parts; it may approve only after the
//! last part, which carries the proof of that.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::fsio::{read_capped, write_private_atomic};

const CONTENT_DIR: &str = "approval-content";
/// Most bytes of a diff kept for phones; a larger one is approved on the computer.
pub const MAX_CONTENT_BYTES: usize = 8 * 1024 * 1024;
/// Most bytes of one part sent to a phone.
const PART_BYTES: usize = 32 * 1024;
/// A file nobody retired (the app was killed) is removed after this long.
const STALE_SECS: u64 = 24 * 60 * 60;

fn path(data_dir: &Path, id: u64) -> PathBuf {
    data_dir.join(CONTENT_DIR).join(format!("{id}.diff"))
}

/// Keep `text`, the whole diff of request `id`, for paired phones. Nothing is written for a
/// request already kept, or for a text over [`MAX_CONTENT_BYTES`].
///
/// # Errors
/// The folder or the file could not be written.
pub fn publish_approval_content(data_dir: &Path, id: u64, text: &str) -> Result<(), String> {
    if text.len() > MAX_CONTENT_BYTES {
        return Err("diff too large to send to a phone".to_owned());
    }
    let path = path(data_dir, id);
    if path.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(data_dir.join(CONTENT_DIR)).map_err(|err| err.to_string())?;
    write_private_atomic(&path, text.as_bytes()).map_err(|err| err.to_string())
}

/// Whether the whole diff of request `id` is kept.
#[must_use]
pub fn has_approval_content(data_dir: &Path, id: u64) -> bool {
    path(data_dir, id).exists()
}

/// Remove the diffs of this process's requests (`mine`) that no longer wait, and any left by a
/// process that is long gone.
pub fn retire_approval_content(data_dir: &Path, mine: impl Fn(u64) -> bool, waiting: &[u64]) {
    let Ok(entries) = std::fs::read_dir(data_dir.join(CONTENT_DIR)) else {
        return;
    };
    let waiting: HashSet<u64> = waiting.iter().copied().collect();
    for entry in entries.flatten() {
        let id = entry
            .file_name()
            .to_str()
            .and_then(|name| name.strip_suffix(".diff"))
            .and_then(|id| id.parse::<u64>().ok());
        let stale = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|at| at.elapsed().ok())
            .is_some_and(|age| age.as_secs() > STALE_SECS);
        if stale || id.is_some_and(|id| mine(id) && !waiting.contains(&id)) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The kept diff of request `id`.
pub(crate) fn approval_content(data_dir: &Path, id: u64) -> Option<String> {
    let bytes = read_capped(&path(data_dir, id), MAX_CONTENT_BYTES as u64)?;
    String::from_utf8(bytes).ok()
}

/// The part of `text` that starts at byte `from`, cut after a whole line, and where the next
/// part starts (`None` after the last).
pub(crate) fn part(text: &str, from: usize) -> Option<(&str, Option<usize>)> {
    let rest = text.get(from..)?;
    if rest.len() <= PART_BYTES {
        return Some((rest, None));
    }
    let limit = rest.floor_char_boundary(PART_BYTES);
    let cut = rest[..limit].rfind('\n').map_or(limit, |at| at + 1);
    Some((&rest[..cut], Some(from + cut)))
}

/// What a phone sends back with an approval to show it was given the end of `text`.
pub(crate) fn seen_token(text: &str) -> String {
    format!("{:016x}", lumen_core::textutil::fnv1a64(text.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parts_of_a_long_diff_join_to_the_whole_and_retiring_keeps_what_waits() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-approval-content", "parts");
        let text: String = (0..5_000).map(|n| format!("+line {n} é\n")).collect();
        let (mut from, mut joined, mut parts) = (0, String::new(), 0);
        loop {
            let (piece, next) = part(&text, from).expect("part");
            joined.push_str(piece);
            parts += 1;
            let Some(next) = next else { break };
            from = next;
        }
        assert!(parts > 1);
        assert_eq!(joined, text);

        publish_approval_content(&dir, 16, "a").expect("write");
        publish_approval_content(&dir, 17, "b").expect("write");
        publish_approval_content(&dir, 900, "another window's").expect("write");
        retire_approval_content(&dir, |id| id < 100, &[17]);
        assert!(!has_approval_content(&dir, 16));
        assert!(has_approval_content(&dir, 17) && has_approval_content(&dir, 900));
    }
}
