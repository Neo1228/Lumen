//! Which files the calls of a batch write, and what each subagent has seen of them.

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

use crate::native::approval::preview_for_call;
use crate::native::defs::arg_str;
use crate::native::paths::resolve_tool_path;
use crate::types::HarnessMode;

#[derive(Default)]
struct FileState {
    /// Changes made to the file by this batch.
    changes: u64,
    /// The number of each subagent's latest change.
    by: HashMap<usize, u64>,
}

/// Who changed which file, and what each subagent has seen of it.
#[derive(Default)]
pub(super) struct Ledger {
    files: HashMap<String, FileState>,
    /// The change count of a file when a subagent last read or wrote it.
    seen: HashMap<(usize, String), u64>,
}

impl Ledger {
    pub(super) fn read(&mut self, who: usize, file: String) {
        let changes = self.files.get(&file).map_or(0, |state| state.changes);
        self.seen.insert((who, file), changes);
    }

    /// Another subagent that changed `file` since `who` last saw it.
    pub(super) fn unseen_by(&self, who: usize, file: &str) -> Option<usize> {
        let seen = self
            .seen
            .get(&(who, file.to_owned()))
            .copied()
            .unwrap_or_default();
        self.files
            .get(file)?
            .by
            .iter()
            .find(|(by, change)| **by != who && **change > seen)
            .map(|(by, _)| *by)
    }

    pub(super) fn wrote(&mut self, who: usize, file: String) {
        // A command can change a file its subagent never read; that one stays out of date.
        let current = self.unseen_by(who, &file).is_none();
        let state = self.files.entry(file.clone()).or_default();
        state.changes += 1;
        state.by.insert(who, state.changes);
        if current {
            let changes = state.changes;
            self.seen.insert((who, file), changes);
        }
    }
}

/// One spelling per file. The default file systems of macOS and Windows ignore case.
pub(in crate::native) fn file_key(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(any(target_os = "macos", windows)) {
        text.to_lowercase()
    } else {
        text.into_owned()
    }
}

/// Every file a patch call writes, as the patch names it. The preview shows only the first
/// ones; rules and protected files have to see all of them.
pub(in crate::native) fn written_files(root: &Path, name: &str, args: &Value) -> Vec<String> {
    let Some(preview) = preview_for_call(root, HarnessMode::Full, name, args)
        .ok()
        .flatten()
    else {
        return Vec::new();
    };
    if preview.truncated {
        return crate::native::patch::planned_paths(root, args);
    }
    preview.files.into_iter().map(|file| file.path).collect()
}

/// The files a call is about to change, as far as its arguments tell.
pub(in crate::native) fn targets(root: &Path, name: &str, args: &Value) -> Vec<String> {
    let resolve = |path: &str| {
        resolve_tool_path(root, path, true)
            .ok()
            .map(|path| file_key(&path))
    };
    match name {
        "write_file" | "replace_in_file" => arg_str(args, "path")
            .and_then(resolve)
            .into_iter()
            .collect(),
        "apply_patch" | "edit" => written_files(root, name, args)
            .iter()
            .filter_map(|path| resolve(path))
            .collect(),
        _ => Vec::new(),
    }
}
