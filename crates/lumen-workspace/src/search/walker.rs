//! In-tree fallback walker: sorted recursive scan respecting `.gitignore`, the include/exclude
//! globs, secret paths, binary files and the 5 MB file cap.

use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use super::glob::IgnoreRules;
use super::{
    MAX_FILE_BYTES, Prepared, RawMatch, SearchDone, SearchEngineKind, SearchEvent, SearchMatch,
    build_match, is_secret_component,
};

const MAX_DEPTH: usize = 64;
const BINARY_PROBE: usize = 8192;

pub(crate) fn run(
    root: &Path,
    prepared: &Prepared,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(SearchEvent),
) -> SearchDone {
    let mut ignores = IgnoreRules::default();
    let root_gitignore = root.join(".gitignore");
    if let Ok(content) = fs::read_to_string(&root_gitignore) {
        ignores.extend(IgnoreRules::parse(&content, ""));
    }
    let mut state = WalkState {
        prepared,
        cancel,
        emit,
        total: 0,
        truncated: false,
        cancelled: false,
    };
    state.visit_dir(root, "", &ignores, 0);
    SearchDone {
        engine: SearchEngineKind::Walker,
        truncated: state.truncated,
        error: None,
    }
}

struct WalkState<'a> {
    prepared: &'a Prepared,
    cancel: &'a AtomicBool,
    emit: &'a mut dyn FnMut(SearchEvent),
    total: usize,
    truncated: bool,
    cancelled: bool,
}

impl WalkState<'_> {
    fn visit_dir(&mut self, dir: &Path, rel_dir: &str, inherited: &IgnoreRules, depth: usize) {
        if self.cancelled || self.truncated || depth > MAX_DEPTH {
            return;
        }
        if self.cancel.load(Ordering::Relaxed) {
            self.cancelled = true;
            return;
        }
        let mut ignores = inherited.clone();
        if !rel_dir.is_empty() {
            let nested = dir.join(".gitignore");
            if let Ok(content) = fs::read_to_string(&nested) {
                ignores.extend(IgnoreRules::parse(&content, rel_dir));
            }
        }
        let Ok(read) = fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = read.flatten().collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            if self.cancelled || self.truncated {
                return;
            }
            if self.cancel.load(Ordering::Relaxed) {
                self.cancelled = true;
                return;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == ".git" || name == ".jj" || is_secret_component(&name) {
                continue;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            let rel = if rel_dir.is_empty() {
                name
            } else {
                format!("{rel_dir}/{name}")
            };
            let path = entry.path();
            if file_type.is_dir() {
                if is_secret_component(rel.rsplit('/').next().unwrap_or(&rel)) {
                    continue;
                }
                if ignores.ignored(&rel, true) {
                    continue;
                }
                self.visit_dir(&path, &rel, &ignores, depth + 1);
            } else if file_type.is_file() {
                if ignores.ignored(&rel, false) || !self.prepared.allows(&rel) {
                    continue;
                }
                self.scan_file(&path, &rel);
            }
        }
    }

    fn scan_file(&mut self, path: &Path, rel: &str) {
        let Ok(meta) = fs::metadata(path) else {
            return;
        };
        if meta.len() > MAX_FILE_BYTES {
            return;
        }
        let Ok(mut file) = fs::File::open(path) else {
            return;
        };
        let mut bytes = Vec::with_capacity(meta.len() as usize);
        if file
            .by_ref()
            .take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .is_err()
            || bytes.len() as u64 > MAX_FILE_BYTES
        {
            return;
        }
        if bytes[..bytes.len().min(BINARY_PROBE)].contains(&0) {
            return;
        }
        let text = String::from_utf8_lossy(&bytes);
        let mut matches: Vec<SearchMatch> = Vec::new();
        let remaining = self.prepared.cap.saturating_sub(self.total);
        for (index, line) in text.lines().enumerate() {
            if self.cancelled || self.truncated {
                break;
            }
            if self.cancel.load(Ordering::Relaxed) {
                self.cancelled = true;
                break;
            }
            let Ok(found) = self
                .prepared
                .finder
                .regex()
                .find_all(line, remaining.saturating_add(1))
            else {
                continue;
            };
            for item in found {
                if item.end <= item.start {
                    continue;
                }
                if self.total >= self.prepared.cap {
                    self.truncated = true;
                    break;
                }
                if let Some(built) = build_match(RawMatch {
                    line: u32::try_from(index + 1).unwrap_or(u32::MAX),
                    text: line,
                    start: item.start,
                    end: item.end,
                }) {
                    matches.push(built);
                    self.total += 1;
                }
            }
            if self.truncated {
                break;
            }
        }
        if !matches.is_empty() {
            (self.emit)(SearchEvent::Matches {
                path: rel.to_owned(),
                matches,
            });
        }
    }
}
