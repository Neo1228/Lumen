//! Before/after workspace snapshots around `run_command`, so files a shell command writes,
//! deletes or creates are checkpointed like files changed by the structured editing tools.
//!
//! The walk is bounded (depth, file count, bytes per file and total) and skips VCS, Lumen state
//! and common build/dependency folders. Without git it covers tracked and untracked files alike;
//! files larger than the per-file cap are left out because the checkpoint store cannot hold them.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::native::patch::tally_change;
use crate::types::FileChange;

/// Most files included in one snapshot.
const MAX_SNAPSHOT_FILES: usize = 2_000;
/// Deepest directory nesting walked from the workspace root.
const MAX_SNAPSHOT_DEPTH: usize = 16;
/// Largest single file snapshotted (matches the checkpoint store's per-object cap).
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
/// Total bytes held for one snapshot.
const MAX_SNAPSHOT_BYTES: usize = 16 * 1024 * 1024;
/// Most changed files reported for one command (matches the checkpoint turn cap).
const MAX_CHANGES: usize = 200;

/// Folders skipped by the snapshot walk: VCS metadata, Lumen state, dependency/build output.
const SKIPPED_DIRS: &[&str] = &[
    ".git",
    ".lumen",
    "node_modules",
    "target",
    "dist",
    "build",
    ".next",
    ".nuxt",
    ".cache",
    ".venv",
    "venv",
    "__pycache__",
    ".idea",
    ".vscode",
];

#[derive(Clone, Debug)]
struct Entry {
    hash: String,
    bytes: Vec<u8>,
}

/// Snapshot of every regular file the bounded walk reached, keyed by `/`-separated relative path.
#[derive(Debug, Default)]
pub(crate) struct WorkspaceSnapshot {
    files: BTreeMap<String, Entry>,
}

/// Snapshot `root` before a shell command runs. Errors and unreadable entries are skipped; an
/// empty or unreadable root yields an empty snapshot and therefore no synthetic changes.
pub(crate) fn capture(root: &Path) -> WorkspaceSnapshot {
    let mut snapshot = WorkspaceSnapshot::default();
    let mut total = 0usize;
    let mut stack: Vec<(PathBuf, String, usize)> = vec![(root.to_path_buf(), String::new(), 0)];
    let mut visited = 0usize;
    while let Some((dir, rel_dir, depth)) = stack.pop() {
        if depth > MAX_SNAPSHOT_DEPTH || visited >= MAX_SNAPSHOT_FILES {
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut names: Vec<(String, PathBuf)> = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                Some((name, entry.path()))
            })
            .collect();
        names.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, path) in names {
            if visited >= MAX_SNAPSHOT_FILES {
                break;
            }
            let rel = if rel_dir.is_empty() {
                name.clone()
            } else {
                format!("{rel_dir}/{name}")
            };
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                if !SKIPPED_DIRS.contains(&name.as_str()) {
                    stack.push((path, rel, depth + 1));
                }
                continue;
            }
            if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
                continue;
            }
            if total.saturating_add(meta.len() as usize) > MAX_SNAPSHOT_BYTES {
                continue;
            }
            let Ok(bytes) = fs::read(&path) else {
                continue;
            };
            total = total.saturating_add(bytes.len());
            visited += 1;
            let hash = lumen_common::hash::sha256_hex(&bytes);
            snapshot.files.insert(rel, Entry { hash, bytes });
        }
    }
    snapshot
}

/// Changes between `before` and `after`, bounded to [`MAX_CHANGES`] files in path order.
pub(crate) fn diff(before: &WorkspaceSnapshot, after: &WorkspaceSnapshot) -> Vec<FileChange> {
    let mut changes = Vec::new();
    for (path, old) in &before.files {
        if changes.len() >= MAX_CHANGES {
            break;
        }
        match after.files.get(path) {
            Some(new) if new.hash == old.hash => {}
            Some(new) => {
                let (added, removed) = line_counts(&old.bytes, Some(&new.bytes));
                changes.push(FileChange {
                    path: path.clone(),
                    before: Some(old.bytes.clone()),
                    after: Some(new.bytes.clone()),
                    added,
                    removed,
                });
            }
            None => {
                let (added, removed) = line_counts(&old.bytes, None);
                changes.push(FileChange {
                    path: path.clone(),
                    before: Some(old.bytes.clone()),
                    after: None,
                    added,
                    removed,
                });
            }
        }
    }
    for (path, new) in &after.files {
        if changes.len() >= MAX_CHANGES {
            break;
        }
        if !before.files.contains_key(path) {
            let (added, removed) = line_counts(&[], Some(&new.bytes));
            changes.push(FileChange {
                path: path.clone(),
                before: None,
                after: Some(new.bytes.clone()),
                added,
                removed,
            });
        }
    }
    changes
}

fn line_counts(before: &[u8], after: Option<&[u8]>) -> (u32, u32) {
    let old = String::from_utf8_lossy(before);
    let new = after.map(String::from_utf8_lossy).unwrap_or_default();
    // The LCS tally is quadratic; big files get a cheap line-count delta instead.
    if old.len().saturating_add(new.len()) <= 64 * 1024 {
        tally_change(&old, &new)
    } else {
        let old_lines = old.lines().count() as u32;
        let new_lines = new.lines().count() as u32;
        (
            new_lines.saturating_sub(old_lines),
            old_lines.saturating_sub(new_lines),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_core::testutil::TestDir;

    #[test]
    fn diff_reports_added_modified_and_deleted_files() {
        let dir = TestDir::with_prefix("lumen-shell-snap", "changes");
        let root: &Path = &dir;
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join("src/kept.txt"), "one\ntwo\n").unwrap();
        fs::write(root.join("src/dropped.txt"), "bye\n").unwrap();
        fs::write(root.join("src/edit.txt"), "a\nb\n").unwrap();
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::write(root.join(".git/HEAD"), "ignored").unwrap();

        let before = capture(root);
        fs::write(root.join("src/kept.txt"), "one\ntwo\n").unwrap();
        fs::write(root.join("src/edit.txt"), "a\nB\nc\n").unwrap();
        fs::remove_file(root.join("src/dropped.txt")).unwrap();
        fs::write(root.join("src/new.txt"), "fresh\n").unwrap();
        fs::write(root.join(".git/HEAD"), "changed").unwrap();
        let after = capture(root);
        let changes = diff(&before, &after);
        let paths: Vec<&str> = changes.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, ["src/dropped.txt", "src/edit.txt", "src/new.txt"]);

        let deleted = &changes[0];
        assert_eq!(deleted.before.as_deref(), Some(&b"bye\n"[..]));
        assert_eq!(deleted.after, None);
        assert_eq!(deleted.removed, 1);

        let edited = &changes[1];
        assert_eq!(edited.before.as_deref(), Some(&b"a\nb\n"[..]));
        assert_eq!(edited.after.as_deref(), Some(&b"a\nB\nc\n"[..]));
        assert_eq!(edited.added, 2);
        assert_eq!(edited.removed, 1);

        let added = &changes[2];
        assert_eq!(added.before, None);
        assert_eq!(added.after.as_deref(), Some(&b"fresh\n"[..]));
        assert_eq!(added.added, 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_shell_tool_call_reports_the_files_it_changed() {
        let dir = TestDir::with_prefix("lumen-shell-trace", "changes");
        let root: &Path = &dir;
        fs::write(root.join("tracked.txt"), "old\n").unwrap();
        fs::write(root.join("remove-me.txt"), "gone\n").unwrap();
        let args = serde_json::json!({
            "command": "printf 'new\\nline\\n' > tracked.txt && rm remove-me.txt && printf 'x\\n' > untracked.txt"
        });
        let (outcome, changes) = super::super::approval::execute_tool_traced(
            root,
            crate::types::HarnessMode::Build,
            "run_command",
            &args,
            None,
        );
        assert!(matches!(outcome, crate::native::ToolOutcome::Done(_)));
        let by_path: BTreeMap<&str, &FileChange> = changes
            .iter()
            .map(|change| (change.path.as_str(), change))
            .collect();
        assert_eq!(by_path.len(), 3, "{:?}", by_path.keys().collect::<Vec<_>>());
        assert_eq!(
            by_path["tracked.txt"].after.as_deref(),
            Some(&b"new\nline\n"[..])
        );
        assert_eq!(by_path["remove-me.txt"].after, None);
        assert_eq!(by_path["untracked.txt"].before, None);
        assert_eq!(by_path["untracked.txt"].after.as_deref(), Some(&b"x\n"[..]));
    }
}
