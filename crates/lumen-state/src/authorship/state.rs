//! Where the application reports writes: agent tool changes, hooks, editor saves, and the
//! diff view's author filter. Nothing is recorded while the setting is off.

use std::fs;
use std::path::{Path, PathBuf};

use lumen_provider::{FileChange, FileContent};
use serde_json::Value;

use super::{AuthorFilter, LineAuthor, MAX_FILE_BYTES, Tracker, hooks};
use crate::State;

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
pub(crate) struct SaveTrace {
    tracker: Tracker,
    base: PathBuf,
    path: PathBuf,
    before: Option<Vec<u8>>,
    /// What the user had typed when a formatter then rewrote the buffer: the formatter's changes
    /// are not theirs.
    typed: Option<String>,
}

impl SaveTrace {
    pub(crate) fn begin(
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
    pub(crate) fn finish(self) {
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
    pub(crate) fn record_replaced(&self, root: &Path, path: &str, before: &str) {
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

impl State {
    /// The text typed into `path` before format-on-save rewrote it, if it did.
    pub(crate) fn take_typed_before_format(&mut self, path: &str) -> Option<String> {
        self.code
            .tools
            .typed_before_format
            .take()
            .filter(|(typed_path, _)| typed_path == path)
            .map(|(_, text)| text)
    }

    /// Start watching the save of the foreground buffer.
    pub(crate) fn editor_save_trace(&mut self) -> Option<SaveTrace> {
        let path = self.code.editor.as_ref()?.path.clone();
        let typed = self.take_typed_before_format(&path);
        SaveTrace::begin(
            self.authorship_tracker()?,
            self.ws.cwd.clone(),
            &path,
            typed,
        )
    }

    /// The authorship store, unless the user turned tracking off.
    pub(crate) fn authorship_tracker(&self) -> Option<Tracker> {
        self.app
            .settings_ui
            .prefs
            .diff_authorship
            .then(|| Tracker::new(&self.host.data_dir))
    }

    /// An agent tool changed `change.path` in `folder`.
    pub(crate) fn authorship_record_agent(&self, folder: &Path, change: &FileChange) {
        // An unseen side would read as "did not exist" and credit the whole file to the agent.
        if change.before == FileContent::Unknown || change.after == FileContent::Unknown {
            return;
        }
        if let Some(tracker) = self.authorship_tracker() {
            tracker.record(
                folder,
                Path::new(&change.path),
                change.before.bytes(),
                change.after.bytes(),
                LineAuthor::Agent,
            );
        }
    }

    /// A tool hook from an agent in a terminal.
    pub(crate) fn authorship_record_hook(&self, body: &Value) {
        if let Some(tracker) = self.authorship_tracker()
            && let Some(write) = hooks::parse(body)
        {
            tracker.record(
                &write.base,
                &write.path,
                write.before.as_deref().map(str::as_bytes),
                Some(write.after.as_bytes()),
                LineAuthor::Agent,
            );
        }
    }

    /// Show the changes of one author in the open diff.
    pub fn diff_set_author_filter(&mut self, filter: AuthorFilter) {
        let Some(diff) = self.scm.diff.as_mut() else {
            return;
        };
        if diff.author_filter == filter {
            return;
        }
        diff.author_filter = filter;
        diff.cursor = None;
        diff.scroll = 0.0;
        self.diff_rebuild();
    }
}
