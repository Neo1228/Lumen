//! A save split into a snapshot that can run on a worker thread and a receipt applied back to
//! the buffer. The write is atomic and, unless forced, only happens while the file on disk still
//! matches the bytes the buffer was read from.

use std::path::PathBuf;
use std::time::SystemTime;

use super::{
    EditorState, READ_ONLY, decode, hash_bytes, hash_file, modified, replace, resolve_path,
    safety::Kept,
};

/// Everything a save needs, detached from the live buffer.
#[derive(Debug)]
pub struct SaveRequest {
    target: PathBuf,
    bytes: Vec<u8>,
    snapshot: String,
    /// Hash the file on disk must still have; `None` overwrites without looking (forced save).
    expect_hash: Option<String>,
    /// Which buffer the old bytes are kept for; `None` when the user accepted none.
    keep: Option<Kept>,
}

/// What a finished save left on disk.
#[derive(Debug)]
pub struct SaveReceipt {
    snapshot: String,
    hash: String,
    mtime: Option<SystemTime>,
    mixed_eols: Option<Vec<bool>>,
}

impl SaveReceipt {
    /// The text that was written.
    pub fn saved_text(&self) -> &str {
        &self.snapshot
    }
}

/// The error text of a save that found the file changed on disk.
pub const DISK_CHANGED: &str = "disk changed";

impl EditorState {
    /// Snapshot the buffer for a save under `cwd`; `force` skips the disk precondition.
    pub fn save_request(&self, cwd: &std::path::Path, force: bool) -> Result<SaveRequest, String> {
        let (target, _) = resolve_path(cwd, &self.path)?;
        Ok(SaveRequest {
            target,
            bytes: self.encoded(),
            snapshot: self.text.clone(),
            expect_hash: (!force).then(|| self.original_hash.clone()),
            keep: Some(Kept {
                root: cwd.to_path_buf(),
                path: self.path.clone(),
            }),
        })
    }

    /// Record a finished save. Text typed since the snapshot stays dirty.
    pub fn apply_save(&mut self, receipt: SaveReceipt) {
        self.mixed_eols = receipt.mixed_eols;
        self.original_hash = receipt.hash;
        self.disk_mtime = receipt.mtime;
        self.dirty = self.text != receipt.snapshot;
        if let Some(base) = &self.notebook
            && let Some(json) = crate::notebook::from_percent(&receipt.snapshot, base)
        {
            self.notebook = Some(json);
        }
        self.original_text = receipt.snapshot;
        self.conflict = false;
    }

    /// Mark the buffer as conflicting with the file on disk.
    pub fn mark_conflict(&mut self) {
        self.conflict = true;
    }
}

impl SaveRequest {
    /// Write without keeping the old bytes first.
    #[must_use]
    pub fn without_copy(mut self) -> Self {
        self.keep = None;
        self
    }

    /// Check the disk precondition and write. Safe to call off the UI thread.
    pub fn run(self) -> Result<SaveReceipt, String> {
        if let Some(expected) = &self.expect_hash {
            match hash_file(&self.target) {
                Ok(hash) if hash == *expected => {}
                // A buffer that was never saved, for a file that is still not there.
                Err(_) if expected.is_empty() && !self.target.exists() => {}
                _ => return Err(DISK_CHANGED.to_owned()),
            }
        }
        match (
            replace::is_read_only(&self.target),
            self.expect_hash.is_none(),
        ) {
            (false, _) => replace::write(&self.target, &self.bytes, self.keep.as_ref())?,
            (true, true) => {
                replace::write_read_only(&self.target, &self.bytes, self.keep.as_ref())?
            }
            (true, false) => return Err(READ_ONLY.to_owned()),
        }
        Ok(SaveReceipt {
            mixed_eols: decode(&self.bytes).ok().and_then(|doc| doc.mixed),
            hash: hash_bytes(&self.bytes),
            mtime: modified(&self.target),
            snapshot: self.snapshot,
        })
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_link_that_took_the_files_place_is_not_written_through() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-save", "link");
        let outside = dir.join("outside");
        let target = dir.join("target");
        assert!(std::fs::write(&outside, "keep").is_ok());
        assert!(std::os::unix::fs::symlink(&outside, &target).is_ok());
        let request = SaveRequest {
            target: target.clone(),
            bytes: b"typed".to_vec(),
            snapshot: "typed".to_owned(),
            expect_hash: None,
            keep: None,
        };
        assert!(request.run().is_ok());
        assert_eq!(
            std::fs::read_to_string(&outside).ok().as_deref(),
            Some("keep")
        );
        assert_eq!(
            std::fs::read_to_string(&target).ok().as_deref(),
            Some("typed")
        );
    }
}
