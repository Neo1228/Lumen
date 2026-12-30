//! Before/after workspace snapshots around `run_command`, so files a shell command writes,
//! deletes or creates are checkpointed like files changed by the structured editing tools.
//!
//! The walk is bounded and skips VCS, Lumen state and common build/dependency folders. Every file
//! it reaches is stamped with its length and modification time; bytes are kept only under the
//! per-file, file-count and total caps. A changed file whose bytes were not kept is reported as
//! [`FileContent::Unknown`], never as created or deleted, so a restore cannot remove it.
//!
//! The kept bytes of the last snapshot of a few roots stay in memory, so the next snapshot reads
//! only the files whose length, times or inode changed since. They are dropped after a while
//! without a command there.

use crate::native::patch::line_counts;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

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
/// Most roots whose kept bytes are held between snapshots.
const MAX_REUSED_ROOTS: usize = 4;
/// Kept bytes of a root no command ran in for this long are dropped.
const REUSE_IDLE: Duration = Duration::from_secs(10 * 60);
/// A file changed this recently is read again next time: a second write within the file
/// system's timestamp granularity would leave its stamp as it was.
const SETTLE: Duration = Duration::from_secs(2);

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

/// What must be unchanged for kept bytes to stand for a file. The change time cannot be set by
/// a program, so a rewrite that restores length and modification time still differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: (i64, i64),
    changed: (i64, i64),
    inode: (u64, u64),
}

/// `None` where the platform reports no change time: every file is then read every time.
fn stamp(meta: &fs::Metadata) -> Option<Stamp> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        Some(Stamp {
            len: meta.len(),
            modified: (meta.mtime(), meta.mtime_nsec()),
            changed: (meta.ctime(), meta.ctime_nsec()),
            inode: (meta.dev(), meta.ino()),
        })
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        None
    }
}

impl Stamp {
    fn settled(&self, now: SystemTime, settle: Duration) -> bool {
        let (secs, nanos) = self.changed;
        let (Ok(secs), Ok(nanos)) = (u64::try_from(secs), u32::try_from(nanos)) else {
            return false;
        };
        now.duration_since(SystemTime::UNIX_EPOCH + Duration::new(secs, nanos))
            .is_ok_and(|age| age >= settle)
    }
}

type Reusable = HashMap<String, (Stamp, Arc<[u8]>)>;

/// The reusable bytes per root, least recently captured first.
struct Cache {
    roots: Vec<(PathBuf, Instant, Arc<Reusable>)>,
    /// A thread is waiting to drop what goes idle.
    sweeping: bool,
}

impl Cache {
    const fn new() -> Self {
        Self {
            roots: Vec::new(),
            sweeping: false,
        }
    }
}

static REUSE: Mutex<Cache> = Mutex::new(Cache::new());

fn reusable(root: &Path) -> Option<Arc<Reusable>> {
    let held = REUSE.lock().unwrap_or_else(PoisonError::into_inner);
    held.roots
        .iter()
        .find(|(path, ..)| path == root)
        .map(|(.., files)| Arc::clone(files))
}

fn keep_for_reuse(root: &Path, files: Reusable) {
    keep_in(&REUSE, root, files, REUSE_IDLE);
}

fn keep_in(cache: &'static Mutex<Cache>, root: &Path, files: Reusable, idle: Duration) {
    let mut held = cache.lock().unwrap_or_else(PoisonError::into_inner);
    held.roots.retain(|(path, ..)| path != root);
    if files.is_empty() {
        return;
    }
    if held.roots.len() >= MAX_REUSED_ROOTS {
        held.roots.remove(0);
    }
    held.roots
        .push((root.to_path_buf(), Instant::now(), Arc::new(files)));
    if !held.sweeping {
        held.sweeping = std::thread::Builder::new()
            .name("lumen-snapshot-sweep".to_owned())
            .spawn(move || sweep(cache, idle))
            .is_ok();
    }
}

/// Drop roots as they go idle; ends once nothing is held.
fn sweep(cache: &Mutex<Cache>, idle: Duration) {
    let mut wait = idle;
    loop {
        std::thread::sleep(wait);
        let mut held = cache.lock().unwrap_or_else(PoisonError::into_inner);
        held.roots.retain(|(_, used, _)| used.elapsed() < idle);
        // The list is in capture order, so the first root is the next to go idle.
        let Some((_, used, _)) = held.roots.first() else {
            held.sweeping = false;
            return;
        };
        wait = idle.saturating_sub(used.elapsed());
    }
}

#[derive(Clone, Debug)]
struct Seen {
    len: u64,
    modified: Option<SystemTime>,
    executable: bool,
    /// `None` when the file is present but its bytes were not kept.
    captured: Option<Arc<[u8]>>,
}

impl Seen {
    fn content(&self) -> FileContent {
        self.captured.as_ref().map_or(FileContent::Unknown, |kept| {
            FileContent::Bytes(kept.to_vec())
        })
    }

    fn unchanged(&self, after: &Self) -> bool {
        match (&self.captured, &after.captured) {
            (Some(old), Some(new)) => Arc::ptr_eq(old, new) || old == new,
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
    capture_settled(root, SETTLE)
}

fn capture_settled(root: &Path, settle: Duration) -> WorkspaceSnapshot {
    let previous = reusable(root);
    let mut next = Reusable::new();
    let now = SystemTime::now();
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
                keep_for_reuse(root, next);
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
            let captured = fits
                .then(|| {
                    let stamp = stamp(&meta);
                    let held = stamp.and_then(|stamp| {
                        previous
                            .as_deref()?
                            .get(&rel)
                            .filter(|(seen, _)| *seen == stamp)
                            .map(|(_, bytes)| Arc::clone(bytes))
                    });
                    let bytes = match held {
                        Some(bytes) => bytes,
                        None => Arc::from(fs::read(&path).ok()?),
                    };
                    total = total.saturating_add(bytes.len());
                    kept += 1;
                    if let Some(stamp) = stamp.filter(|stamp| stamp.settled(now, settle)) {
                        next.insert(rel.clone(), (stamp, Arc::clone(&bytes)));
                    }
                    Some(bytes)
                })
                .flatten();
            snapshot.files.insert(
                rel,
                Seen {
                    len: meta.len(),
                    modified: meta.modified().ok(),
                    executable: lumen_common::proc::has_exec_bit(&meta),
                    captured,
                },
            );
        }
    }
    keep_for_reuse(root, next);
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

    #[cfg(unix)]
    #[test]
    fn unchanged_bytes_are_reused_and_a_rewrite_that_keeps_length_and_time_is_seen() {
        let dir = TestDir::with_prefix("lumen-shell-snap", "reuse");
        let root: &Path = &dir;
        fs::write(root.join("same.txt"), "same\n").unwrap();
        fs::write(root.join("swap.txt"), "aaaa\n").unwrap();
        let modified = fs::metadata(root.join("swap.txt"))
            .unwrap()
            .modified()
            .unwrap();
        let before = capture_settled(root, Duration::ZERO);
        // Past the coarsest change-time tick of the file systems tests run on.
        std::thread::sleep(Duration::from_millis(50));
        let file = fs::File::options()
            .write(true)
            .open(root.join("swap.txt"))
            .unwrap();
        std::io::Write::write_all(&mut &file, b"bbbb\n").unwrap();
        file.set_modified(modified).unwrap();
        drop(file);
        let after = capture_settled(root, Duration::ZERO);

        let kept = |snapshot: &WorkspaceSnapshot| snapshot.files["same.txt"].captured.clone();
        assert!(Arc::ptr_eq(&kept(&before).unwrap(), &kept(&after).unwrap()));
        let changes = diff(&before, &after);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].before.bytes(), Some(&b"aaaa\n"[..]));
        assert_eq!(changes[0].after.bytes(), Some(&b"bbbb\n"[..]));
    }

    #[test]
    fn kept_bytes_are_dropped_once_a_root_is_idle() {
        static CACHE: Mutex<Cache> = Mutex::new(Cache::new());
        let bytes: Arc<[u8]> = Arc::from(&b"x"[..]);
        let stamp = Stamp {
            len: 1,
            modified: (0, 0),
            changed: (0, 0),
            inode: (0, 0),
        };
        let files = Reusable::from([("a".to_owned(), (stamp, Arc::clone(&bytes)))]);
        keep_in(&CACHE, Path::new("idle"), files, Duration::from_millis(20));
        let deadline = Instant::now() + Duration::from_secs(10);
        while Arc::strong_count(&bytes) > 1 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(Arc::strong_count(&bytes), 1, "the bytes were not dropped");
        assert!(CACHE.lock().unwrap().roots.is_empty());
    }

    #[test]
    fn a_file_changed_just_now_is_not_kept_for_reuse() {
        let dir = TestDir::with_prefix("lumen-shell-snap", "fresh");
        let root: &Path = &dir;
        fs::write(root.join("new.txt"), "new\n").unwrap();
        capture(root);
        assert!(reusable(root).is_none());
    }

    /// Times what one `run_command` costs around the command, on 20,000 files of which 2,000
    /// (15.6 MB) have their bytes kept.
    #[test]
    #[ignore = "timing; run in release with --nocapture"]
    fn perf_snapshot() {
        let dir = TestDir::with_prefix("lumen-shell-snap", "perf");
        let root: &Path = &dir;
        let kept = vec![b'k'; 8 * 1024];
        for folder in 0..200 {
            let sub = root.join(format!("d{folder:03}"));
            fs::create_dir(&sub).unwrap();
            for file in 0..100 {
                let body: &[u8] = if folder < 20 { &kept } else { b"x\n" };
                fs::write(sub.join(format!("f{file:02}")), body).unwrap();
            }
        }
        // Let the files age past any freshness window before the first capture.
        std::thread::sleep(Duration::from_secs(3));
        let mut times = Vec::new();
        for run in 0..8 {
            let start = Instant::now();
            let before = capture(root);
            let after = capture(root);
            assert!(diff(&before, &after).is_empty());
            times.push((run, start.elapsed()));
        }
        eprintln!("first: {:?}", times[0].1);
        let mut rest: Vec<_> = times[1..].iter().map(|t| t.1).collect();
        rest.sort();
        eprintln!(
            "later median: {:?} min: {:?}",
            rest[rest.len() / 2],
            rest[0]
        );
    }
}
