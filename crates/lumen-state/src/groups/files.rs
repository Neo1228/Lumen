//! File tree, file jobs, trash and workspace search.

use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;
use std::time::Instant;

use crate::file_jobs;
use crate::files::FileTreeState;
use crate::files::GrepJob;
use crate::workspace_search;
use lumen_workspace::file_trash;

/// How long a first `/rm` without a trash stays armed.
const DELETE_CONFIRM_WINDOW: Duration = Duration::from_secs(10);

/// File tree, file jobs, trash and workspace search.
pub(crate) struct FileOps {
    pub(crate) grep_job: Option<GrepJob>,
    /// Workspace search panel: fields, streaming results, replace checkpoint.
    pub(crate) search_panel: workspace_search::SearchPanel,
    /// Long file operations in flight (delete, copy), cancellable.
    pub(crate) file_jobs: Vec<file_jobs::FileJob>,
    /// Where `/rm` moves files; `None` when this system has no trash.
    pub(crate) trash_dir: Option<PathBuf>,
    /// The last path `/rm` moved to the trash (`/undelete` puts it back).
    last_trashed: Option<file_trash::Trashed>,
    /// A permanent delete waiting for its second `/rm` (path, when it was asked for).
    delete_armed: Option<(PathBuf, Instant)>,
    pub(crate) tree: FileTreeState,
}

impl FileOps {
    pub(crate) fn new(data_dir: &Path) -> Self {
        Self {
            grep_job: None,
            search_panel: workspace_search::SearchPanel::default(),
            file_jobs: Vec::new(),
            // Tests must never touch the real Trash.
            trash_dir: if cfg!(test) {
                Some(data_dir.join("trash"))
            } else {
                file_trash::default_trash_dir()
            },
            last_trashed: None,
            delete_armed: None,
            tree: FileTreeState::default(),
        }
    }

    /// Whether a second `/rm` of `path` now confirms its permanent delete.
    pub(crate) fn delete_confirmed(&self, path: &Path) -> bool {
        self.delete_armed
            .as_ref()
            .is_some_and(|(armed, at)| armed == path && at.elapsed() < DELETE_CONFIRM_WINDOW)
    }

    pub(crate) fn arm_delete(&mut self, path: PathBuf) {
        self.delete_armed = Some((path, Instant::now()));
    }

    pub(crate) fn disarm_delete(&mut self) {
        self.delete_armed = None;
    }

    /// `/rm` moved something to the trash: it is what `/undelete` restores, and no permanent
    /// delete waits any more.
    pub(crate) fn moved_to_trash(&mut self, trashed: file_trash::Trashed) {
        self.remember_trashed(trashed);
        self.disarm_delete();
    }

    /// Make `trashed` what `/undelete` restores.
    pub(crate) fn remember_trashed(&mut self, trashed: file_trash::Trashed) {
        self.last_trashed = Some(trashed);
    }

    pub(crate) fn take_trashed(&mut self) -> Option<file_trash::Trashed> {
        self.last_trashed.take()
    }
}
