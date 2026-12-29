//! Before/after workspace snapshots around `run_command`, so files a shell command writes,
//! deletes or creates are checkpointed like files changed by the structured editing tools.
//!
//! The walk is bounded and skips VCS, Lumen state and common build/dependency folders. Every file
//! it reaches is stamped with its length and modification time; bytes are kept only under the
//! per-file, file-count and total caps. A changed file whose bytes were not kept is reported as
//! [`FileContent::Unknown`], never as created or deleted, so a restore cannot remove it.

use crate::native::patch::line_counts;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::types::{FileChange, FileContent};

/// Most files whose bytes one snapshot keeps.
const MAX_SNAPSHOT_FILES: usize = 2_000;
/// Most files one snapshot stamps.
const MAX_WALKED_FILES: usize = 20_000;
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
struct Captured {
    hash: String,
    bytes: Vec<u8>,
}

#[derive(Clone, Debug)]
struct Seen {
    len: u64,
    modified: Option<SystemTime>,
    executable: bool,
    /// `None` when the file is present but its bytes were not kept.
    captured: Option<Captured>,
}

impl Seen {
    fn content(&self) -> FileContent {
        self.captured.as_ref().map_or(FileContent::Unknown, |kept| {
            FileContent::Bytes(kept.bytes.clone())
        })
    }

    fn unchanged(&self, after: &Self) -> bool {
        match (&self.captured, &after.captured) {
            (Some(old), Some(new)) => old.hash == new.hash,
            _ => self.len == after.len && self.modified == after.modified,
        }
    }
}

/// Every file the bounded walk reached, keyed by `/`-separated relative path.
#[derive(Debug)]
pub(crate) struct WorkspaceSnapshot {
    files: BTreeMap<String, Seen>,
    /// The walk reached every file, so a path it does not hold did not exist.
    complete: bool,
}

/// Snapshot `root` before a shell command runs. A folder that cannot be read leaves the
/// snapshot incomplete.
pub(crate) fn capture(root: &Path) -> WorkspaceSnapshot {
    let mut snapshot = WorkspaceSnapshot {
        files: BTreeMap::new(),
        complete: true,
    };
    let mut total = 0usize;
    let mut kept = 0usize;
    let mut stack: Vec<(PathBuf, String, usize)> = vec![(root.to_path_buf(), String::new(), 0)];
    while let Some((dir, rel_dir, depth)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            snapshot.complete = false;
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
            if snapshot.files.len() >= MAX_WALKED_FILES {
                snapshot.complete = false;
                return snapshot;
            }
            let rel = if rel_dir.is_empty() {
                name.clone()
            } else {
                format!("{rel_dir}/{name}")
            };
            let Ok(meta) = fs::symlink_metadata(&path) else {
                snapshot.complete = false;
                continue;
            };
            if meta.is_dir() {
                if SKIPPED_DIRS.contains(&name.as_str()) {
                    continue;
                }
                if depth < MAX_SNAPSHOT_DEPTH {
                    stack.push((path, rel, depth + 1));
                } else {
                    snapshot.complete = false;
                }
                continue;
            }
            // Links and special files are present but never read.
            let fits = meta.is_file()
                && meta.len() <= MAX_FILE_BYTES
                && kept < MAX_SNAPSHOT_FILES
                && total.saturating_add(meta.len() as usize) <= MAX_SNAPSHOT_BYTES;
            let captured = fits.then(|| fs::read(&path).ok()).flatten().map(|bytes| {
                total = total.saturating_add(bytes.len());
                kept += 1;
                Captured {
                    hash: lumen_common::hash::sha256_hex(&bytes),
                    bytes,
                }
            });
            snapshot.files.insert(
                rel,
                Seen {
                    len: meta.len(),
                    modified: meta.modified().ok(),
                    executable: meta.is_file() && crate::native::fs_tools::is_executable(&path),
                    captured,
                },
            );
        }
    }
    snapshot
}

/// Changes between `before` and `after`, bounded to [`MAX_CHANGES`] files in path order.
pub(crate) fn diff(before: &WorkspaceSnapshot, after: &WorkspaceSnapshot) -> Vec<FileChange> {
    let paths: BTreeSet<&String> = before.files.keys().chain(after.files.keys()).collect();
    let missing = |complete: bool| {
        if complete {
            FileContent::Absent
        } else {
            FileContent::Unknown
        }
    };
    paths
        .into_iter()
        .filter_map(|path| {
            let (was, now, executable) = match (before.files.get(path), after.files.get(path)) {
                (Some(old), Some(new)) if old.unchanged(new) => return None,
                (Some(old), Some(new)) => (old.content(), new.content(), old.executable),
                (Some(old), None) => (old.content(), missing(after.complete), old.executable),
                (None, Some(new)) => (missing(before.complete), new.content(), false),
                (None, None) => return None,
            };
            let (added, removed) = if was == FileContent::Unknown || now == FileContent::Unknown {
                (0, 0)
            } else {
                line_counts(was.bytes().unwrap_or_default(), now.bytes())
            };
            Some(FileChange {
                path: path.clone(),
                before: was,
                after: now,
                added,
                removed,
                executable,
            })
        })
        .take(MAX_CHANGES)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_common::testutil::TestDir;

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
        assert_eq!(deleted.before.bytes(), Some(&b"bye\n"[..]));
        assert_eq!(deleted.after, FileContent::Absent);
        assert_eq!(deleted.removed, 1);

        let edited = &changes[1];
        assert_eq!(edited.before.bytes(), Some(&b"a\nb\n"[..]));
        assert_eq!(edited.after.bytes(), Some(&b"a\nB\nc\n"[..]));
        assert_eq!(edited.added, 2);
        assert_eq!(edited.removed, 1);

        let added = &changes[2];
        assert_eq!(added.before, FileContent::Absent);
        assert_eq!(added.after.bytes(), Some(&b"fresh\n"[..]));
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
            by_path["tracked.txt"].after.bytes(),
            Some(&b"new\nline\n"[..])
        );
        assert_eq!(by_path["remove-me.txt"].after, FileContent::Absent);
        assert_eq!(by_path["untracked.txt"].before, FileContent::Absent);
        assert_eq!(by_path["untracked.txt"].after.bytes(), Some(&b"x\n"[..]));
    }

    #[test]
    fn a_file_too_large_to_keep_is_never_reported_as_created_or_deleted() {
        let dir = TestDir::with_prefix("lumen-shell-snap", "large");
        let root: &Path = &dir;
        let big = vec![b'x'; MAX_FILE_BYTES as usize + 1024];
        fs::write(root.join("data.bin"), &big).unwrap();
        fs::write(root.join("still.bin"), &big).unwrap();
        fs::write(root.join("gone.bin"), &big).unwrap();
        let before = capture(root);
        fs::write(root.join("data.bin"), "short now\n").unwrap();
        fs::remove_file(root.join("gone.bin")).unwrap();
        let changes = diff(&before, &capture(root));
        let by_path: BTreeMap<&str, &FileChange> = changes
            .iter()
            .map(|change| (change.path.as_str(), change))
            .collect();
        assert_eq!(by_path.len(), 2, "{:?}", by_path.keys().collect::<Vec<_>>());
        assert_eq!(by_path["data.bin"].before, FileContent::Unknown);
        assert_eq!(by_path["data.bin"].after.bytes(), Some(&b"short now\n"[..]));
        assert_eq!(by_path["gone.bin"].before, FileContent::Unknown);
        assert_eq!(by_path["gone.bin"].after, FileContent::Absent);
    }

    #[test]
    fn a_file_past_the_total_cap_is_not_new_when_the_window_moves() {
        let dir = TestDir::with_prefix("lumen-shell-snap", "window");
        let root: &Path = &dir;
        let chunk = vec![b'y'; MAX_FILE_BYTES as usize];
        let held = MAX_SNAPSHOT_BYTES / chunk.len();
        for index in 0..=held {
            fs::write(root.join(format!("f{index:02}")), &chunk).unwrap();
        }
        let before = capture(root);
        fs::remove_file(root.join("f00")).unwrap();
        let changes = diff(&before, &capture(root));
        let paths: Vec<&str> = changes.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, ["f00"], "the file skipped before did not appear");
    }

    #[test]
    fn one_deep_folder_does_not_end_the_walk() {
        let dir = TestDir::with_prefix("lumen-shell-snap", "deep");
        let root: &Path = &dir;
        let deep = "z/".repeat(MAX_SNAPSHOT_DEPTH + 2);
        fs::create_dir_all(root.join(&deep)).unwrap();
        fs::create_dir_all(root.join("a")).unwrap();
        fs::write(root.join("a/kept.txt"), "one\n").unwrap();
        let before = capture(root);
        assert!(!before.complete);
        fs::write(root.join("a/kept.txt"), "two\n").unwrap();
        fs::write(root.join("a/new.txt"), "new\n").unwrap();
        let changes = diff(&before, &capture(root));
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0].before.bytes(), Some(&b"one\n"[..]));
        // Absence was not established, so the restore may not delete it.
        assert_eq!(changes[1].before, FileContent::Unknown);
    }
}
