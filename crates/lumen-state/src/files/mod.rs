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
pub(crate) use self::open::read_file_job;
#[cfg(not(test))]
pub(crate) use self::open::read_file_job;
pub(super) use self::search::GrepJob;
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
    /// A symbolic link: listed as a leaf (never followed into a folder) with a link glyph.
    pub symlink: bool,
    /// Trailing row of a folder that could not be read; `name` carries the message and
    /// pressing it scans the folder again.
    pub retry: bool,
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

/// Side results of the directory scans, written by the scan threads before a page is sent and
/// read when the rows flatten. A change bumps `rev`, which the row cache keys on.
#[derive(Debug, Default)]
pub(crate) struct ScanSide {
    /// Folders whose last scan failed, with the system message.
    errors: std::sync::Mutex<HashMap<String, String>>,
    /// Workspace-relative paths of the symbolic links the scans found.
    symlinks: std::sync::Mutex<HashSet<String>>,
    rev: std::sync::atomic::AtomicU64,
}

impl ScanSide {
    pub(crate) fn rev(&self) -> u64 {
        self.rev.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn bump(&self) {
        self.rev.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    /// Record the outcome of one folder page: `error` replaces the folder's failure, `links` are
    /// the names found in the first page (later pages only add).
    pub(crate) fn record(&self, dir: &str, offset: usize, error: Option<&str>, links: &[String]) {
        if let Ok(mut errors) = self.errors.lock() {
            match error {
                Some(message) => {
                    errors.insert(dir.to_owned(), message.to_owned());
                }
                None => {
                    errors.remove(dir);
                }
            }
        }
        if let Ok(mut set) = self.symlinks.lock() {
            if offset == 0 {
                set.retain(|path| path.rsplit_once('/').map_or("", |(parent, _)| parent) != dir);
            }
            for name in links {
                set.insert(if dir.is_empty() {
                    name.clone()
                } else {
                    format!("{dir}/{name}")
                });
            }
        }
        self.bump();
    }

    pub(crate) fn clear(&self) {
        if let Ok(mut errors) = self.errors.lock() {
            errors.clear();
        }
        if let Ok(mut set) = self.symlinks.lock() {
            set.clear();
        }
        self.bump();
    }

    pub(crate) fn error(&self, dir: &str) -> Option<String> {
        self.errors.lock().ok()?.get(dir).cloned()
    }

    pub(crate) fn errors(&self) -> HashMap<String, String> {
        self.errors
            .lock()
            .map(|map| map.clone())
            .unwrap_or_default()
    }

    pub(crate) fn symlinks(&self) -> HashSet<String> {
        self.symlinks
            .lock()
            .map(|set| set.clone())
            .unwrap_or_default()
    }
}

pub(crate) struct OpenResult {
    pub(crate) seq: u64,
    pub(crate) path: String,
    pub(crate) is_binary: bool,
    pub(crate) size: u64,
    pub(crate) lines: Vec<String>,
    pub(crate) image_png: Option<Vec<u8>>,
    pub(crate) encoding: Option<&'static str>,
    pub(crate) eol: Option<&'static str>,
    pub(crate) truncated: bool,
    pub(crate) error: Option<String>,
}

/// Longest file path shown whole in a status message; longer ones keep both ends.
pub(super) const PATH_LABEL_MAX: usize = 72;

pub(super) fn path_label(path: &str) -> String {
    lumen_core::textutil::ellipsize_middle(path, PATH_LABEL_MAX)
}

impl State {
    pub fn toggle_sidebar(&mut self) {
        if self.sidebar_open && self.viewport.0 < 760.0 && !self.sidebar_peek {
            // Folded by the narrow window: the first press shows it.
            self.sidebar_peek = true;
        } else {
            self.sidebar_open = !self.sidebar_open;
            self.sidebar_peek = self.sidebar_open;
        }
        self.save();
    }

    pub fn show_files(&mut self) {
        self.reveal_inspector();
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
        // Narrow windows toggle the drawer; wide ones the column.
        if self.viewport.0 >= 1040.0 {
            self.inspector_open = !self.inspector_open;
        } else if self.inspector_shown() {
            self.inspector_peek = false;
        } else {
            self.reveal_inspector();
        }
        if self.inspector_shown() {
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
            let request_tx = tree::start_scan_worker(tx.clone());
            self.tree.scan_tx = Some(tx);
            self.tree.scan_rx = Some(rx);
            self.tree.scan_request_tx = Some(request_tx);
        }
    }
}

/// Flattened rows with the (tree, scan-side) revisions they were built for.
pub(crate) type RowsCache = ((u64, u64), Rc<[FileTreeEntry]>);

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
    pub(crate) scan_request_tx: Option<mpsc::Sender<tree::ScanRequest>>,
    pub(crate) pending_scans: usize,
    /// What scans learned beyond the entry list: failed folders and symbolic links.
    pub(crate) scan_side: std::sync::Arc<ScanSide>,
    /// Explorer selection, inline input, filter, drag and undo history.
    pub(crate) explorer: explorer::ExplorerState,
    pub(crate) epoch: u64,
    pub(crate) rev: u64,
    pub(crate) rows_cache: std::cell::RefCell<Option<RowsCache>>,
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
