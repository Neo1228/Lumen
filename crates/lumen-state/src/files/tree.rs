//! Directory scans and the flattened file-tree rows.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::*;
use crate::State;
use crate::status::StatusMessage;
use lumen_workspace::watch::{HOT_BUDGET, WatchEvent, WatchKind, WatchThread};

/// Entries returned by one directory scan page; larger folders load more on demand.
pub(crate) const FILE_PAGE_SIZE: usize = 500;
/// Most entries one folder is ever listed with, bounding a pathological directory.
const MAX_DIR_ENTRIES: usize = 20_000;

/// One folder listing: sorted entries, the symlink names found and whether the cap dropped any.
struct DirListing {
    entries: Vec<(String, bool)>,
    links: Vec<String>,
    omitted: bool,
}

/// A directory page request handled by the persistent scan worker.
pub(crate) struct ScanRequest {
    pub(super) root: PathBuf,
    pub(super) dir: String,
    pub(super) epoch: u64,
    pub(super) offset: usize,
    pub(super) side: std::sync::Arc<ScanSide>,
}

/// Read and sort a folder once. Callers that request later pages reuse the cached listing.
fn read_listing(root: &Path, dir: &str) -> Result<DirListing, String> {
    let target = if dir.is_empty() {
        root.to_path_buf()
    } else {
        root.join(dir)
    };
    let mut entries: Vec<(String, bool)> = Vec::new();
    let mut omitted = false;
    let mut links: Vec<String> = Vec::new();
    let read = fs::read_dir(&target).map_err(|err| err.to_string())?;
    for entry in read.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        // `.git` is never workspace content; dotfiles and ignored folders are
        // filtered when the rows flatten so the visibility switches stay instant.
        if name == ".git" {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        // A link is listed as a leaf and never followed: its target may sit outside the
        // workspace or loop back into it.
        let link = meta.is_symlink();
        if link {
            links.push(name.clone());
        }
        let is_dir = !link && meta.is_dir();
        if !is_dir && !link && !meta.is_file() {
            continue;
        }
        if entries.len() < MAX_DIR_ENTRIES {
            entries.push((name, is_dir));
        } else {
            omitted = true;
        }
    }
    entries.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| lumen_core::natural::natural_cmp(&a.0, &b.0))
    });
    Ok(DirListing {
        entries,
        links,
        omitted,
    })
}

fn page_from_listing(
    listing: &DirListing,
    dir: String,
    epoch: u64,
    offset: usize,
    side: &ScanSide,
) -> ScanResult {
    let total = listing.entries.len();
    let page: Vec<(String, bool)> = listing
        .entries
        .iter()
        .skip(offset)
        .take(FILE_PAGE_SIZE)
        .cloned()
        .collect();
    let has_more = offset + page.len() < total;
    side.record(&dir, offset, None, &listing.links);
    ScanResult {
        epoch,
        dir,
        entries: page,
        offset,
        has_more: has_more || listing.omitted,
        error: None,
    }
}

#[cfg(test)]
pub(super) fn scan_dir_job(
    root: PathBuf,
    dir: String,
    epoch: u64,
    offset: usize,
    side: &ScanSide,
) -> ScanResult {
    match read_listing(&root, &dir) {
        Ok(listing) => page_from_listing(&listing, dir, epoch, offset, side),
        Err(message) => {
            side.record(&dir, offset, Some(&message), &[]);
            ScanResult {
                epoch,
                dir,
                entries: Vec::new(),
                offset,
                has_more: false,
                error: Some(lumen_i18n::error_text::localize(&message)),
            }
        }
    }
}

/// Start the one worker thread that serves every directory page request. It keeps each
/// folder's sorted listing until the tree epoch changes, so loading page two never re-reads
/// or re-sorts the folder.
pub(super) fn start_scan_worker(tx: mpsc::Sender<ScanResult>) -> mpsc::Sender<ScanRequest> {
    // Unbounded: at most one request per folder not already loading.
    let (request_tx, request_rx) = mpsc::channel::<ScanRequest>();
    std::thread::spawn(move || {
        let mut cache: HashMap<String, DirListing> = HashMap::new();
        let mut cached_epoch = 0_u64;
        while let Ok(request) = request_rx.recv() {
            if request.epoch != cached_epoch {
                cache.clear();
                cached_epoch = request.epoch;
            }
            let result = match cache.entry(request.dir.clone()) {
                std::collections::hash_map::Entry::Occupied(entry) => page_from_listing(
                    entry.get(),
                    request.dir.clone(),
                    request.epoch,
                    request.offset,
                    &request.side,
                ),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    match read_listing(&request.root, &request.dir) {
                        Ok(listing) => {
                            let result = page_from_listing(
                                &listing,
                                request.dir.clone(),
                                request.epoch,
                                request.offset,
                                &request.side,
                            );
                            entry.insert(listing);
                            result
                        }
                        Err(message) => {
                            request
                                .side
                                .record(&request.dir, request.offset, Some(&message), &[]);
                            ScanResult {
                                epoch: request.epoch,
                                dir: request.dir.clone(),
                                entries: Vec::new(),
                                offset: request.offset,
                                has_more: false,
                                error: Some(lumen_i18n::error_text::localize(&message)),
                            }
                        }
                    }
                }
            };
            if tx.send(result).is_err() {
                break;
            }
            lumen_core::jobs::notify_completion();
        }
    });
    request_tx
}

pub(crate) fn is_ignored_entry(name: &str) -> bool {
    name.starts_with('.') || is_noise_dir(name)
}

/// Dependency and build folders hidden from the palette's quick file list and dimmed in the tree.
fn is_noise_dir(name: &str) -> bool {
    matches!(
        name,
        "target" | "node_modules" | "dist" | "build" | "vendor"
    )
}

/// A dotfile or anything below a dot folder.
fn is_dot_path(path: &str) -> bool {
    path.split('/').any(|part| part.starts_with('.'))
}

impl State {
    /// The files pane's reload button: rescan the tree from the top.
    pub fn reload_files(&mut self) {
        self.refresh_files();
        self.layout.files_scroll = 0;
        self.status = StatusMessage::info(lumen_i18n::tr("state.msg.refreshing_files"));
    }

    pub(crate) fn refresh_files(&mut self) {
        self.probe_tests();
        if self.host.headless {
            return;
        }
        self.start_file_git_job();
        let Ok(root) = lumen_common::paths::canonicalize(&self.ws.cwd) else {
            self.files.tree.dir_children.clear();
            self.files.tree.expanded_dirs.clear();
            self.files.tree.loading_dirs.clear();
            self.bump_file_tree();
            self.file_rows_changed();
            return;
        };
        self.files.tree.epoch = self.files.tree.epoch.wrapping_add(1);
        // Start (or re-baseline) the polling watcher on the resolved root.
        self.files.tree.watcher = WatchThread::spawn(root.clone());
        self.files.tree.dir_children.clear();
        self.files.tree.expanded_dirs.clear();
        self.files.tree.loading_dirs.clear();
        self.files.tree.dir_more.clear();
        self.files.tree.scan_side.clear();
        self.bump_file_tree();
        self.file_rows_changed();
        self.request_dir_scan(root, String::new());
    }

    pub(super) fn request_dir_scan(&mut self, root: PathBuf, dir: String) {
        let offset = 0;
        self.request_dir_scan_page(root, dir, offset);
    }

    fn request_dir_scan_page(&mut self, root: PathBuf, dir: String, offset: usize) {
        self.ensure_file_channel();
        let Some(tx) = self.files.tree.scan_request_tx.clone() else {
            return;
        };
        if !self.files.tree.loading_dirs.insert(dir.clone()) {
            return;
        }
        let epoch = self.files.tree.epoch;
        let side = std::sync::Arc::clone(&self.files.tree.scan_side);
        self.files.tree.pending_scans += 1;
        let _ = tx.send(ScanRequest {
            root,
            dir,
            epoch,
            offset,
            side,
        });
    }

    /// Scan a folder again after its listing failed.
    pub fn retry_dir_scan(&mut self, rel: &str) {
        let rel = rel.trim_matches('/').to_owned();
        if let Ok(root) = lumen_common::paths::canonicalize(&self.ws.cwd) {
            self.request_dir_scan(root, rel);
        }
        self.bump_file_tree();
        self.file_rows_changed();
    }

    /// The system message of a folder whose listing failed.
    #[must_use]
    pub fn dir_error(&self, rel: &str) -> Option<String> {
        self.files.tree.scan_side.error(rel.trim_matches('/'))
    }

    /// Load the next page of a folder that reported more entries.
    pub fn load_more_in_dir(&mut self, rel: &str) {
        let rel = rel.trim_matches('/').to_owned();
        if !self.files.tree.dir_more.contains(&rel) || self.files.tree.loading_dirs.contains(&rel) {
            return;
        }
        let offset = self.files.tree.dir_children.get(&rel).map_or(0, Vec::len);
        if offset == 0 {
            self.files.tree.dir_more.remove(&rel);
            return;
        }
        if let Ok(root) = lumen_common::paths::canonicalize(&self.ws.cwd) {
            self.request_dir_scan_page(root, rel, offset);
        }
    }

    pub fn toggle_dir(&mut self, rel: &str) {
        let rel = rel.trim_matches('/');
        if self.files.tree.expanded_dirs.contains(rel) {
            self.files.tree.expanded_dirs.remove(rel);
            let prefix = format!("{rel}/");
            self.files
                .tree
                .expanded_dirs
                .retain(|path| path != rel && !path.starts_with(&prefix));
            self.files
                .tree
                .loading_dirs
                .retain(|path| path != rel && !path.starts_with(&prefix));
        } else {
            self.files.tree.expanded_dirs.insert(rel.to_owned());
            if !self.files.tree.dir_children.contains_key(rel)
                && !self.files.tree.loading_dirs.contains(rel)
                && let Ok(root) = lumen_common::paths::canonicalize(&self.ws.cwd)
            {
                self.request_dir_scan(root, rel.to_owned());
            }
        }
        self.bump_file_tree();
        self.file_rows_changed();
    }

    /// Poll the workspace watcher; rescans affected loaded folders and refreshes git status
    /// when something changed outside the app. Returns true when a scan was queued.
    pub(crate) fn poll_file_watcher(&mut self) -> bool {
        if self.host.headless {
            return false;
        }
        let focused = self.window_focused();
        let due = self
            .files
            .tree
            .watcher
            .as_ref()
            .is_some_and(WatchThread::hot_due);
        let shown = due.then(|| self.shown_paths());
        let Some(watcher) = self.files.tree.watcher.as_mut() else {
            return false;
        };
        watcher.set_focused(focused);
        if let Some((dirs, files)) = shown {
            watcher.set_hot(dirs, files);
        }
        let events = watcher.poll();
        if events.is_empty() {
            return false;
        }
        let Ok(root) = lumen_common::paths::canonicalize(&self.ws.cwd) else {
            return false;
        };
        if watcher.root() != root.as_path() {
            self.files.tree.watcher = WatchThread::spawn(root);
            return false;
        }
        self.apply_watch_events(&events)
    }

    /// What to watch most closely, most urgent first: the open editor buffers, the tree rows on
    /// screen, then the rows of the other expanded folders until the watcher's budget is full.
    fn shown_paths(&self) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let Some(root) = self.files.tree.watcher.as_ref().map(WatchThread::root) else {
            return (Vec::new(), Vec::new());
        };
        let rows = self.file_rows();
        let visible = rows.len().saturating_sub(self.max_files_scroll()).max(1);
        let top = self.layout.files_scroll.min(rows.len());
        let mut dirs = vec![root.to_path_buf()];
        let mut seen = HashSet::new();
        let mut files = Vec::new();
        for tab in self.editor_tabs() {
            files.push(root.join(tab.path));
        }
        if let Some(viewer) = self.preview.viewer.as_ref() {
            files.push(root.join(&viewer.path));
        }
        seen.extend(files.iter().cloned());
        let on_screen = rows.iter().skip(top).take(visible);
        let off_screen = rows.iter().take(top).chain(rows.iter().skip(top + visible));
        for row in on_screen.chain(off_screen) {
            // The walk ends here, so its cost does not grow with the size of the tree.
            if files.len() >= HOT_BUDGET || dirs.len() >= HOT_BUDGET {
                break;
            }
            if row.more || row.retry {
                continue;
            }
            if !row.is_dir {
                let path = root.join(&row.path);
                if seen.insert(path.clone()) {
                    files.push(path);
                }
            } else if self.files.tree.expanded_dirs.contains(&row.path) {
                dirs.push(root.join(&row.path));
            }
        }
        (dirs, files)
    }

    /// Apply events from the watcher directly (tests and a forced rescan).
    pub(crate) fn apply_watch_events(&mut self, events: &[WatchEvent]) -> bool {
        let Ok(root) = lumen_common::paths::canonicalize(&self.ws.cwd) else {
            return false;
        };
        // Anything observed may move the repository's status, shown folder or not.
        if !events.is_empty() {
            self.scm_mark_stale();
        }
        let mut parents: HashSet<String> = HashSet::new();
        let mut repo_moved = false;
        for event in events {
            if event.kind == WatchKind::Repo {
                repo_moved = true;
                self.scm.refs_moved = true;
                continue;
            }
            let Ok(rel) = event.path.strip_prefix(&root) else {
                continue;
            };
            let parent = rel.parent().unwrap_or_else(|| Path::new(""));
            let parent_text = parent.to_string_lossy().replace('\\', "/");
            if parent_text.is_empty()
                || self.files.tree.expanded_dirs.contains(parent_text.as_str())
                || self
                    .files
                    .tree
                    .dir_children
                    .contains_key(parent_text.as_str())
            {
                parents.insert(parent_text);
            }
        }
        if parents.is_empty() {
            // A commit or a checkout changes the marks without touching a listed file, and an
            // edit inside a folder never listed changes that folder's mark.
            if !events.is_empty() {
                self.file_git_changed();
            }
            return repo_moved;
        }
        for parent in parents {
            self.files.tree.dir_more.remove(&parent);
            self.request_dir_scan(root.clone(), parent);
        }
        self.file_git_changed();
        true
    }

    /// Mark the flattened rows stale: call after any change to `dir_children` or `expanded_dirs`.
    pub(crate) fn bump_file_tree(&mut self) {
        self.files.tree.rev = self.files.tree.rev.wrapping_add(1);
    }

    /// The visible tree, flattened. Cached until the tree or an expansion changes, so a
    /// frame (and each scroll event) shares one allocation instead of rebuilding every row.
    pub fn file_rows(&self) -> Rc<[FileTreeEntry]> {
        let key = (self.files.tree.rev, self.files.tree.scan_side.rev());
        if let Some((rev, rows)) = self.files.tree.rows_cache.borrow().as_ref()
            && *rev == key
        {
            return Rc::clone(rows);
        }
        let rows: Rc<[FileTreeEntry]> = self.flatten_file_rows().into();
        *self.files.tree.rows_cache.borrow_mut() = Some((key, Rc::clone(&rows)));
        rows
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one linear sequence of steps; splitting would hide the order"
    )]
    pub(super) fn flatten_file_rows(&self) -> Vec<FileTreeEntry> {
        let children = &self.files.tree.dir_children;
        let expanded = &self.files.tree.expanded_dirs;
        let explorer = &self.files.tree.explorer;
        let dotfiles = explorer.visible.dotfiles;
        let show_ignored = explorer.visible.ignored;
        let query = self.file_filter_query();
        let more_dirs = &self.files.tree.dir_more;
        let symlinks = &self.files.tree.scan_side.symlinks();
        let errors = &self.files.tree.scan_side.errors();
        let mark_for = |path: &str| explorer.git.mark(path);
        let ignored_for =
            |path: &str| explorer.git.is_ignored(path) || path.split('/').any(is_noise_dir);
        let visible = |_name: &str, path: &str| -> bool {
            (dotfiles || !is_dot_path(path)) && (show_ignored || !ignored_for(path))
        };
        let entry = |name: &str, path: &str, is_dir: bool, depth: usize| FileTreeEntry {
            name: name.to_owned(),
            path: path.to_owned(),
            is_dir,
            depth,
            git_mark: mark_for(path),
            ignored: ignored_for(path),
            more: false,
            symlink: symlinks.contains(path),
            retry: false,
        };
        let more_row = |dir: &str, depth: usize| FileTreeEntry {
            name: lumen_i18n::tr("inspector.files.load_more"),
            path: dir.to_owned(),
            is_dir: false,
            depth,
            git_mark: None,
            ignored: false,
            more: true,
            symlink: false,
            retry: false,
        };
        let error_row = |dir: &str, depth: usize| FileTreeEntry {
            name: lumen_i18n::tr("editor_files.files.read_error"),
            path: dir.to_owned(),
            is_dir: false,
            depth,
            git_mark: None,
            ignored: false,
            more: false,
            symlink: false,
            retry: true,
        };
        let mut rows = Vec::new();
        if query.is_empty() {
            #[allow(clippy::too_many_arguments, reason = "recursive tree walk helper")]
            fn walk(
                parent: &str,
                depth: usize,
                children: &HashMap<String, Vec<(String, bool)>>,
                expanded: &HashSet<String>,
                more: &HashSet<String>,
                errors: &HashMap<String, String>,
                accept: &dyn Fn(&str, &str) -> bool,
                entry: &dyn Fn(&str, &str, bool, usize) -> FileTreeEntry,
                more_row: &dyn Fn(&str, usize) -> FileTreeEntry,
                error_row: &dyn Fn(&str, usize) -> FileTreeEntry,
                out: &mut Vec<FileTreeEntry>,
            ) {
                let entries = children.get(parent).map_or(&[][..], Vec::as_slice);
                for (name, is_dir) in entries {
                    let path = if parent.is_empty() {
                        name.clone()
                    } else {
                        format!("{parent}/{name}")
                    };
                    if !accept(name, &path) {
                        continue;
                    }
                    out.push(entry(name, &path, *is_dir, depth));
                    if *is_dir && expanded.contains(&path) {
                        walk(
                            &path,
                            depth + 1,
                            children,
                            expanded,
                            more,
                            errors,
                            accept,
                            entry,
                            more_row,
                            error_row,
                            out,
                        );
                    }
                }
                if errors.contains_key(parent) {
                    out.push(error_row(parent, depth));
                }
                if more.contains(parent) {
                    out.push(more_row(parent, depth));
                }
            }
            walk(
                "", 0, children, expanded, more_dirs, errors, &visible, &entry, &more_row,
                &error_row, &mut rows,
            );
            return rows;
        }
        // Filter query: match name or path, keep the folders leading to a match and walk
        // every folder whose children are already loaded so collapsed matches still show.
        let matches = |name: &str, path: &str| {
            name.to_lowercase().contains(&query) || path.to_lowercase().contains(&query)
        };
        #[allow(clippy::too_many_arguments, reason = "recursive tree walk helper")]
        fn walk_filtered(
            parent: &str,
            depth: usize,
            children: &HashMap<String, Vec<(String, bool)>>,
            more: &HashSet<String>,
            accept: &dyn Fn(&str, &str) -> bool,
            matches: &dyn Fn(&str, &str) -> bool,
            entry: &dyn Fn(&str, &str, bool, usize) -> FileTreeEntry,
            more_row: &dyn Fn(&str, usize) -> FileTreeEntry,
            out: &mut Vec<FileTreeEntry>,
        ) -> bool {
            let Some(entries) = children.get(parent) else {
                return false;
            };
            let mut any = false;
            for (name, is_dir) in entries {
                let path = if parent.is_empty() {
                    name.clone()
                } else {
                    format!("{parent}/{name}")
                };
                if !accept(name, &path) {
                    continue;
                }
                let mut below = Vec::new();
                let child_match = *is_dir
                    && walk_filtered(
                        &path,
                        depth + 1,
                        children,
                        more,
                        accept,
                        matches,
                        entry,
                        more_row,
                        &mut below,
                    );
                if matches(name, &path) || child_match {
                    out.push(entry(name, &path, *is_dir, depth));
                    out.extend(below);
                    any = true;
                }
            }
            if more.contains(parent) && (any || !entries.is_empty()) {
                out.push(more_row(parent, depth));
                any = true;
            }
            any
        }
        walk_filtered(
            "", 0, children, more_dirs, &visible, &matches, &entry, &more_row, &mut rows,
        );
        rows
    }

    pub fn expanded_dirs_contains(&self, rel: &str) -> bool {
        self.files
            .tree
            .expanded_dirs
            .contains(rel.trim_matches('/'))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_scan_pages_past_five_hundred_entries_in_natural_order() {
        let dir = lumen_common::testutil::TestDir::new("tree-paging");
        for index in 0..1200 {
            let name = format!("f{index}.txt");
            if let Err(err) = fs::write(dir.join(&name), b"") {
                panic!("write {name}: {err}");
            }
        }
        let root = lumen_common::paths::canonicalize(&*dir).expect("canonical root");
        let first = scan_dir_job(root.clone(), String::new(), 1, 0, &ScanSide::default());
        assert!(first.error.is_none());
        assert_eq!(first.entries.len(), FILE_PAGE_SIZE);
        assert!(first.has_more);
        assert_eq!(first.entries[0].0, "f0.txt");
        assert_eq!(first.entries[9].0, "f9.txt");
        assert_eq!(first.entries[10].0, "f10.txt");

        let second = scan_dir_job(
            root.clone(),
            String::new(),
            1,
            FILE_PAGE_SIZE,
            &ScanSide::default(),
        );
        assert_eq!(second.entries.len(), FILE_PAGE_SIZE);
        assert!(second.has_more);
        assert_eq!(second.entries[0].0, "f500.txt");

        let third = scan_dir_job(root, String::new(), 1, 1000, &ScanSide::default());
        assert_eq!(third.entries.len(), 200);
        assert!(!third.has_more);
        assert_eq!(third.entries[199].0, "f1199.txt");
    }

    #[cfg(unix)]
    #[test]
    fn links_are_leaves_and_unreadable_folders_report_an_error() {
        let dir = lumen_common::testutil::TestDir::new("tree-links");
        fs::create_dir(dir.join("real")).expect("dir");
        fs::write(dir.join("real").join("a.txt"), b"x").expect("file");
        std::os::unix::fs::symlink(dir.join("real"), dir.join("alias")).expect("link");
        let root = lumen_common::paths::canonicalize(&*dir).expect("canonical root");
        let side = ScanSide::default();
        let scan = scan_dir_job(root.clone(), String::new(), 1, 0, &side);
        let alias = scan.entries.iter().find(|(name, _)| name == "alias");
        assert_eq!(alias, Some(&("alias".to_owned(), false)), "never a folder");
        assert!(side.symlinks().contains("alias"));
        assert!(!side.symlinks().contains("real"));
        let missing = scan_dir_job(root, "gone".to_owned(), 1, 0, &side);
        assert!(missing.error.is_some());
        assert!(side.error("gone").is_some());
        side.record("gone", 0, None, &[]);
        assert!(side.error("gone").is_none());
    }
}
