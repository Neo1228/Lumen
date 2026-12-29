//! Tracking a user's save or replace from before the write until after it.

use std::fs;
use std::path::{Path, PathBuf};

use super::{LineAuthor, MAX_FILE_BYTES, Tracker};

/// A file's content: `None` when it does not exist, `Err` when it cannot be tracked.
fn snapshot(path: &Path) -> Result<Option<Vec<u8>>, ()> {
    match fs::metadata(path) {
        Ok(meta) if meta.is_file() && meta.len() <= MAX_FILE_BYTES as u64 => {
            fs::read(path).map(Some).or(Err(()))
        }
        Ok(_) => Err(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(()),
    }
}

/// The user's save of one file, from before the write until after it.
#[derive(Debug)]
pub struct SaveTrace {
    tracker: Tracker,
    base: PathBuf,
    path: PathBuf,
    before: Option<Vec<u8>>,
    /// What the user had typed when a formatter then rewrote the buffer: the formatter's changes
    /// are not theirs.
    typed: Option<String>,
}

impl SaveTrace {
    pub fn begin(
        tracker: Tracker,
        base: PathBuf,
        path: &str,
        typed: Option<String>,
    ) -> Option<Self> {
        let path = PathBuf::from(path);
        let before = snapshot(&base.join(&path)).ok()?;
        Some(Self {
            tracker,
            base,
            path,
            before,
            typed,
        })
    }

    /// The write landed.
    pub fn finish(self) {
        let Ok(after) = snapshot(&self.base.join(&self.path)) else {
            return;
        };
        let after = after.as_deref();
        let mut steps = Vec::with_capacity(2);
        match &self.typed {
            Some(typed) => {
                steps.push((Some(typed.as_bytes()), LineAuthor::Human));
                steps.push((after, LineAuthor::Unknown));
            }
            None => steps.push((after, LineAuthor::Human)),
        }
        self.tracker
            .record_steps(&self.base, &self.path, self.before.as_deref(), &steps);
    }
}

impl Tracker {
    /// The user replaced text across the workspace: `path` held `before` and now holds what is on
    /// disk.
    pub fn record_replaced(&self, root: &Path, path: &str, before: &str) {
        if let Ok(after) = snapshot(&root.join(path)) {
            self.record(
                root,
                Path::new(path),
                Some(before.as_bytes()),
                after.as_deref(),
                LineAuthor::Human,
            );
        }
    }
}
