//! Which document is being opened, kept on disk while it is.
//!
//! A mark that is still there at the next start belongs to a run that ended while it opened
//! that document. Opening it again by itself could end every start the same way, so the viewer
//! says what happened and waits for the person.

use std::fs::File;
use std::path::{Path, PathBuf};

use crate::State;

const FOLDER: &str = "opening";

/// Says that `document` is being opened, until dropped. Held locked, so that another window can
/// tell a mark in use from one that was left.
#[derive(Debug)]
pub(crate) struct Mark {
    path: PathBuf,
    _lock: File,
}

impl Mark {
    /// `None` when it cannot be written, or another window opens the same document.
    pub(super) fn set(data_dir: &Path, document: &Path) -> Option<Self> {
        let path = mark_of(data_dir, document);
        lumen_core::fsutil::ensure_private_dir(path.parent()?).ok()?;
        let lock = File::create(&path).ok()?;
        lock.try_lock().ok()?;
        Some(Self { path, _lock: lock })
    }

    pub(super) fn is_for(&self, data_dir: &Path, document: &Path) -> bool {
        self.path == mark_of(data_dir, document)
    }
}

impl Drop for Mark {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// The mark's name says nothing about the document to someone who reads the folder.
fn mark_of(data_dir: &Path, document: &Path) -> PathBuf {
    let name = lumen_common::hash::sha256_hex(document.to_string_lossy().as_bytes());
    data_dir.join(FOLDER).join(name)
}

/// Whether a run ended while it opened `document`.
fn was_left(data_dir: &Path, document: &Path) -> bool {
    File::open(mark_of(data_dir, document)).is_ok_and(|mark| mark.try_lock().is_ok())
}

impl State {
    /// Open `path` again at the start. One whose opening ended the last run is shown without
    /// being drawn, see [`Self::document_is_held`].
    pub(crate) fn reopen_file(&mut self, path: &str) {
        if was_left(&self.host.data_dir, &self.ws.cwd.join(path)) {
            self.code.tools.ext.held.push(path.to_owned());
        }
        self.open_file(path);
    }

    /// Scenes: the document on screen as one that ended the last run.
    pub(crate) fn hold_viewed_document(&mut self) {
        let path = self.preview.viewer.as_ref().map(|v| v.path.clone());
        self.code.tools.ext.held.extend(path);
    }

    /// Scenes and tests: the size that the view asks for now could not be drawn in time.
    #[cfg(any(test, feature = "test-support"))]
    pub fn fail_shown_document(&mut self) {
        let error = lumen_documents::Error::Timeout;
        let size = self.pdf_size();
        self.code.tools.ext.pdf.fail_shown(size, error);
        self.code.tools.ext.svg.fail_asked(error);
        self.mark_dirty();
    }

    /// Whether the document `path` waits for [`Self::open_held_document`], because Lumen closed
    /// while it was opening it.
    #[must_use]
    pub fn document_is_held(&self, path: &str) -> bool {
        self.code.tools.ext.held.iter().any(|held| held == path)
    }

    /// Open the document on screen although the last run ended with it.
    pub fn open_held_document(&mut self) {
        let Some(path) = self
            .preview
            .viewer
            .as_ref()
            .map(|viewer| viewer.path.clone())
        else {
            return;
        };
        self.code.tools.ext.held.retain(|held| *held != path);
        let _ = std::fs::remove_file(mark_of(&self.host.data_dir, &self.ws.cwd.join(&path)));
        self.mark_dirty();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_is_left_only_by_a_run_that_ended() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-opening", "marks");
        let document = Path::new("/work/a.pdf");
        assert!(!was_left(&dir, document));
        let mark = Mark::set(&dir, document).expect("set");
        assert!(!was_left(&dir, document), "another window opens it");
        assert!(Mark::set(&dir, document).is_none());
        // What a run that ended leaves: the file, and no lock.
        let path = mark.path.clone();
        drop(mark);
        assert!(!path.exists());
        std::fs::write(&path, "").expect("left");
        assert!(was_left(&dir, document));
        assert!(!was_left(&dir, Path::new("/work/b.pdf")));
    }
}
