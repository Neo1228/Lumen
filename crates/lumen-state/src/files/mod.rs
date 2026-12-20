//! File tree, viewer, workspace search and file-open jobs.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::mpsc::{self};

use lumen_core::dock::PRIMARY_GROUP;

use crate::State;
use crate::types::FocusArea;

mod clipboard_files;
mod import;
mod os_drop;
pub(crate) mod watcher;

mod explorer;
mod git_status;
mod open;
mod search;
mod secrets;
mod tree;

pub use self::explorer::{FileInlineView, InlineMode, OpenInApp, SelectMode};
pub use self::git_status::GitMark;
#[cfg(test)]
pub(super) use self::open::read_file_job;
pub(super) use self::search::GrepJob;
#[cfg(test)]
pub(super) use self::search::grep_workspace;
pub(crate) use self::secrets::{is_secret_component, is_secret_path};
pub(super) use self::tree::is_ignored_entry;

/// Largest file the workspace text search reads.
const SEARCH_FILE_MAX_BYTES: u64 = 512 * 1024;

const RECENT_FILES_MAX: usize = 16;

#[derive(Clone, Debug)]
pub struct FileTreeEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub depth: usize,
    /// Git decoration for the row (files and the folders above them).
    pub git_mark: Option<GitMark>,
    /// True when the path is git-ignored or inside an ignored build folder.
    pub ignored: bool,
    /// Trailing row of a folder with another page of entries to load.
    pub more: bool,
}

#[derive(Debug)]
pub(super) struct ScanResult {
    pub(super) epoch: u64,
    pub(super) dir: String,
    pub(super) entries: Vec<(String, bool)>,
    /// Index of the first returned entry in the folder's full order.
    pub(super) offset: usize,
    /// More entries exist after this page.
    pub(super) has_more: bool,
    pub(super) error: Option<String>,
}

pub(super) struct OpenResult {
    pub(super) seq: u64,
    pub(super) path: String,
    pub(super) is_binary: bool,
    pub(super) size: u64,
    pub(super) lines: Vec<String>,
    pub(super) image_png: Option<Vec<u8>>,
    pub(super) encoding: Option<&'static str>,
    pub(super) eol: Option<&'static str>,
    pub(super) truncated: bool,
    pub(super) error: Option<String>,
}

/// Longest file path shown whole in a status message; longer ones keep both ends.
pub(super) const PATH_LABEL_MAX: usize = 72;

pub(super) fn path_label(path: &str) -> String {
    lumen_core::textutil::ellipsize_middle(path, PATH_LABEL_MAX)
}

impl State {
    pub fn toggle_sidebar(&mut self) {
        self.sidebar_open = !self.sidebar_open;
        self.save();
    }

    pub fn show_files(&mut self) {
        self.inspector_open = true;
        self.viewer = None;
        self.viewer_scroll = 0.0;
        self.viewer_preview = false;
        self.set_focus(FocusArea::Files);
        self.set_focused_group(PRIMARY_GROUP);
        self.focused_seam = None;
        self.files_scroll = 0;
        self.refresh_files();
        self.save();
    }

    pub fn toggle_inspector(&mut self) {
        self.inspector_open = !self.inspector_open;
        if self.inspector_open {
            let area = if self.viewer_in_inspector() {
                FocusArea::Viewer
            } else {
                FocusArea::Files
            };
            self.set_focus(area);
        } else {
            self.set_focus(FocusArea::Chat);
        }
        self.set_focused_group(PRIMARY_GROUP);
        self.save();
    }

    pub fn focus_files_pane(&mut self) {
        self.set_focus(FocusArea::Files);
        self.set_focused_group(PRIMARY_GROUP);
    }

    pub fn toggle_inspector_wide(&mut self) {
        self.inspector_wide = !self.inspector_wide;
        self.save();
    }

    fn ensure_file_channel(&mut self) {
        if self.tree.scan_tx.is_none() || self.tree.scan_rx.is_none() {
            let (tx, rx) = mpsc::channel();
            self.tree.scan_tx = Some(tx);
            self.tree.scan_rx = Some(rx);
        }
    }
}

/// Workspace file tree, directory scans and file-open requests.
#[derive(Default)]
pub(crate) struct FileTreeState {
    pub(crate) dir_children: HashMap<String, Vec<(String, bool)>>,
    pub(crate) expanded_dirs: HashSet<String>,
    pub(crate) loading_dirs: HashSet<String>,
    /// Folders whose listing has another page to load.
    pub(crate) dir_more: HashSet<String>,
    /// Stat-polling workspace watcher (live tree updates for external changes).
    pub(crate) watcher: Option<watcher::PollWatcher>,
    pub(crate) scan_tx: Option<mpsc::Sender<ScanResult>>,
    pub(crate) scan_rx: Option<mpsc::Receiver<ScanResult>>,
    pub(crate) pending_scans: usize,
    /// Explorer selection, inline input, filter, drag and undo history.
    pub(crate) explorer: explorer::ExplorerState,
    pub(crate) epoch: u64,
    pub(crate) rev: u64,
    pub(crate) rows_cache: std::cell::RefCell<Option<(u64, Rc<[FileTreeEntry]>)>>,
    pub(crate) open_seq: u64,
    pub(crate) open_tx: Option<mpsc::Sender<OpenResult>>,
    pub(crate) open_rx: Option<mpsc::Receiver<OpenResult>>,
    pub(crate) pending_open: usize,
    pub(crate) pending_open_line: Option<usize>,
    /// Show the Markdown preview when the pending open lands (menu: Open Markdown Preview).
    pub(crate) pending_preview: bool,
    /// The pointer clicked a file row once: open it in a reusable preview tab.
    pub(crate) open_preview_click: bool,
    pub(crate) viewer_restore_path: String,
}
