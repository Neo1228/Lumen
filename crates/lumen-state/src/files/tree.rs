//! Directory scans and the flattened file-tree rows.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

use super::*;
use crate::State;
use crate::status::StatusMessage;

pub(super) fn scan_dir_job(root: PathBuf, dir: String, epoch: u64) -> ScanResult {
    let target = if dir.is_empty() {
        root
    } else {
        root.join(&dir)
    };
    let mut entries: Vec<(String, bool)> = Vec::new();
    match fs::read_dir(&target) {
        Ok(read) => {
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
                if meta.is_symlink() {
                    continue;
                }
                let is_dir = meta.is_dir();
                if !is_dir && !meta.is_file() {
                    continue;
                }
                entries.push((name, is_dir));
            }
            entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            entries.truncate(500);
            ScanResult {
                epoch,
                dir,
                entries,
                error: None,
            }
        }
        Err(err) => ScanResult {
            epoch,
            dir,
            entries: Vec::new(),
            error: Some(err.to_string()),
        },
    }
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
        self.files_scroll = 0;
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.refreshing_files"));
    }

    pub(crate) fn refresh_files(&mut self) {
        if self.headless {
            return;
        }
        self.start_file_git_job();
        let root = match fs::canonicalize(&self.cwd) {
            Ok(root) => root,
            Err(_) => {
                self.tree.dir_children.clear();
                self.tree.expanded_dirs.clear();
                self.tree.loading_dirs.clear();
                self.bump_file_tree();
                self.file_rows_changed();
                return;
            }
        };
        self.tree.epoch = self.tree.epoch.wrapping_add(1);
        self.tree.dir_children.clear();
        self.tree.expanded_dirs.clear();
        self.tree.loading_dirs.clear();
        self.bump_file_tree();
        self.file_rows_changed();
        self.request_dir_scan(root, String::new());
    }

    pub(super) fn request_dir_scan(&mut self, root: PathBuf, dir: String) {
        self.ensure_file_channel();
        let Some(tx) = self.tree.scan_tx.clone() else {
            return;
        };
        if !self.tree.loading_dirs.insert(dir.clone()) {
            return;
        }
        let epoch = self.tree.epoch;
        self.tree.pending_scans += 1;
        std::thread::spawn(move || {
            let _ = tx.send(scan_dir_job(root, dir, epoch));
        });
    }

    pub fn toggle_dir(&mut self, rel: &str) {
        let rel = rel.trim_matches('/');
        if self.tree.expanded_dirs.contains(rel) {
            self.tree.expanded_dirs.remove(rel);
            let prefix = format!("{rel}/");
            self.tree
                .expanded_dirs
                .retain(|path| path != rel && !path.starts_with(&prefix));
            self.tree
                .loading_dirs
                .retain(|path| path != rel && !path.starts_with(&prefix));
        } else {
            self.tree.expanded_dirs.insert(rel.to_owned());
            if !self.tree.dir_children.contains_key(rel)
                && !self.tree.loading_dirs.contains(rel)
                && let Ok(root) = fs::canonicalize(&self.cwd)
            {
                self.request_dir_scan(root, rel.to_owned());
            }
        }
        self.bump_file_tree();
        self.file_rows_changed();
    }

    /// Mark the flattened rows stale: call after any change to `dir_children` or `expanded_dirs`.
    pub(crate) fn bump_file_tree(&mut self) {
        self.tree.rev = self.tree.rev.wrapping_add(1);
    }

    /// The visible tree, flattened. Cached until the tree or an expansion changes, so a
    /// frame (and each scroll event) shares one allocation instead of rebuilding every row.
    pub fn file_rows(&self) -> Rc<[FileTreeEntry]> {
        if let Some((rev, rows)) = self.tree.rows_cache.borrow().as_ref()
            && *rev == self.tree.rev
        {
            return Rc::clone(rows);
        }
        let rows: Rc<[FileTreeEntry]> = self.flatten_file_rows().into();
        *self.tree.rows_cache.borrow_mut() = Some((self.tree.rev, Rc::clone(&rows)));
        rows
    }

    pub(super) fn flatten_file_rows(&self) -> Vec<FileTreeEntry> {
        let children = &self.tree.dir_children;
        let expanded = &self.tree.expanded_dirs;
        let explorer = &self.tree.explorer;
        let dotfiles = explorer.visible.dotfiles;
        let show_ignored = explorer.visible.ignored;
        let query = self.file_filter_query();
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
        };
        let mut rows = Vec::new();
        if query.is_empty() {
            fn walk(
                parent: &str,
                depth: usize,
                children: &HashMap<String, Vec<(String, bool)>>,
                expanded: &HashSet<String>,
                accept: &dyn Fn(&str, &str) -> bool,
                entry: &dyn Fn(&str, &str, bool, usize) -> FileTreeEntry,
                out: &mut Vec<FileTreeEntry>,
            ) {
                let Some(entries) = children.get(parent) else {
                    return;
                };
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
                        walk(&path, depth + 1, children, expanded, accept, entry, out);
                    }
                }
            }
            walk("", 0, children, expanded, &visible, &entry, &mut rows);
            return rows;
        }
        // Filter query: match name or path, keep the folders leading to a match and walk
        // every folder whose children are already loaded so collapsed matches still show.
        let matches = |name: &str, path: &str| {
            name.to_lowercase().contains(&query) || path.to_lowercase().contains(&query)
        };
        fn walk_filtered(
            parent: &str,
            depth: usize,
            children: &HashMap<String, Vec<(String, bool)>>,
            accept: &dyn Fn(&str, &str) -> bool,
            matches: &dyn Fn(&str, &str) -> bool,
            entry: &dyn Fn(&str, &str, bool, usize) -> FileTreeEntry,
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
                        accept,
                        matches,
                        entry,
                        &mut below,
                    );
                if matches(name, &path) || child_match {
                    out.push(entry(name, &path, *is_dir, depth));
                    out.extend(below);
                    any = true;
                }
            }
            any
        }
        walk_filtered("", 0, children, &visible, &matches, &entry, &mut rows);
        rows
    }

    pub fn expanded_dirs_contains(&self, rel: &str) -> bool {
        self.tree.expanded_dirs.contains(rel.trim_matches('/'))
    }
}
