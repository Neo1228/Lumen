//! Read-only session discovery for external CLI agents.
//!
//! Every scanner takes an explicit home directory so tests never touch the real user home. Only
//! paths and files of the opted-in sources are opened.

use std::fs;
use std::path::{Path, PathBuf};

use crate::model::{ScanLimits, SessionMeta, Source, SourcePrefs};

pub mod claude;
pub mod codex;
pub mod copilot;
pub mod cursor;
pub mod gemini;
pub mod opencode;
pub(crate) mod sqlite;

/// Discover sessions for every opted-in source, newest first.
pub fn scan(home: &Path, prefs: &SourcePrefs, limits: &ScanLimits) -> Vec<SessionMeta> {
    let mut sessions = Vec::new();
    for source in Source::ALL {
        if prefs.allows(source) {
            sessions.extend(scan_source(home, source, limits));
        }
    }
    sessions.sort_by(|a, b| {
        b.updated
            .cmp(&a.updated)
            .then_with(|| a.source.cmp(&b.source))
            .then_with(|| a.id.cmp(&b.id))
    });
    sessions.truncate(limits.max_sessions.saturating_mul(Source::ALL.len()));
    sessions
}

/// Discover sessions of one source regardless of preferences (callers check consent first).
pub fn scan_source(home: &Path, source: Source, limits: &ScanLimits) -> Vec<SessionMeta> {
    let mut found = match source {
        Source::Claude => claude::discover(home, limits),
        Source::Codex => codex::discover(home, limits),
        Source::OpenCode => opencode::discover(home, limits),
        Source::Gemini => gemini::discover(home, limits),
        Source::Copilot => copilot::discover(home, limits),
        Source::Cursor => cursor::discover(home, limits),
    };
    found.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.id.cmp(&b.id)));
    found.truncate(limits.max_sessions);
    found
}

/// A file found by walking a root directory, with its modification time.
pub(crate) struct FoundFile {
    pub path: PathBuf,
    pub modified: u64,
}

/// Walk `root` for files accepted by `accept`, bounded by `max_entries` and `max_files`.
/// Results are sorted newest first.
pub(crate) fn walk_files(
    root: &Path,
    max_entries: usize,
    max_files: usize,
    accept: &dyn Fn(&Path) -> bool,
) -> Vec<FoundFile> {
    let mut stack = vec![root.to_path_buf()];
    let mut visited = 0_usize;
    let mut files = Vec::new();
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            if visited > max_entries || files.len() >= max_files {
                break;
            }
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() || (kind.is_symlink() && path.is_dir()) {
                if !is_skipped_dir(&path) {
                    stack.push(path);
                }
            } else if kind.is_file() && accept(&path) {
                let modified = entry
                    .metadata()
                    .ok()
                    .and_then(|meta| meta.modified().ok())
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |duration| duration.as_secs());
                files.push(FoundFile { path, modified });
            }
        }
    }
    files.sort_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then_with(|| a.path.cmp(&b.path))
    });
    files
}

fn is_skipped_dir(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    matches!(name, "node_modules" | ".git" | "subagents" | "subagent")
}
