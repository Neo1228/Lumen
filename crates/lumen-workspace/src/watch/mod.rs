//! Workspace change watching: system notifications ([`native`]), with a stat-based poller where
//! there are none.
//!
//! Every tick stats what the app shows (visible tree rows and open files) and the repository's
//! own state files, then a bounded slice of the rest of the workspace: directories whose mtime
//! changed are re-listed (cheap add/remove detection) and known files are stat-checked
//! round-robin for content edits. Work is capped per tick so a large repository never blocks the
//! UI thread, and a forced rescan recovers from missed events. Uses only `std::fs` metadata, so
//! it behaves the same on macOS, Linux and Windows and on network drives.

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime};

mod native;
mod poll;
mod refs;
mod thread;
pub use self::poll::PollWatcher;
use self::refs::RefWatch;
pub use self::thread::WatchThread;

/// Directories statted per tick.
pub const DIR_BUDGET: usize = 128;
/// Files stat-checked per tick.
pub const FILE_BUDGET: usize = 800;
/// Minimum gap between automatic ticks.
pub const POLL_INTERVAL: Duration = Duration::from_millis(400);
/// The gap while the window is not focused: nobody is watching the tree change.
const UNFOCUSED_INTERVAL: Duration = Duration::from_secs(2);
/// Most shown files, and most shown folders, checked on every tick (about a millisecond).
pub const HOT_BUDGET: usize = 256;
/// Files under the git directory that change when the repository does, without any change to
/// the work tree (commit, stage, checkout, fetch). Loose refs are watched by [`RefWatch`].
const REPO_STATE_FILES: &[&str] = &[
    "HEAD",
    "index",
    "logs/HEAD",
    "FETCH_HEAD",
    "reftable/tables.list",
];
/// The same, in the directory linked worktrees share (the git directory itself otherwise).
const SHARED_STATE_FILES: &[&str] = &["packed-refs", "reftable/tables.list", "FETCH_HEAD"];
/// Most folders of `refs/` and `logs/refs/` statted per tick (branch folders come first). A
/// repository with more also has the current branch's ref and its upstream's checked by name.
const MAX_REF_DIRS: usize = 256;
/// Most events returned by one tick; the rest wait for the next one.
pub const MAX_EVENTS: usize = 256;
/// Folders never watched: VCS metadata and dependency/build output.
const SKIP_DIRS: &[&str] = &[".git", "node_modules", "target", "dist", "build", "vendor"];
/// Most entries recorded per directory.
const MAX_ENTRIES_PER_DIR: usize = 4000;
/// Most directories watched in one workspace.
const MAX_WATCHED_DIRS: usize = 2000;
/// Most entries recorded in the baseline (bounds memory on pathological trees).
const MAX_WATCHED_ENTRIES: usize = 200_000;
/// A directory mtime this young may still be shared by a later change: file times advance in
/// steps (about 16 ms on NTFS, 2 s on FAT), so it is not trusted until it has aged.
const MTIME_SETTLE: Duration = Duration::from_secs(2);

/// What happened to a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WatchKind {
    Created,
    Changed,
    Removed,
    /// A repository state file changed; no workspace path did.
    Repo,
}

/// One observed filesystem change, workspace-relative when possible.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct WatchEvent {
    pub path: PathBuf,
    pub kind: WatchKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileStamp {
    is_dir: bool,
    len: u64,
    modified: Option<SystemTime>,
    /// Inode and change time of a file, which a restored modification time does not undo.
    #[cfg(unix)]
    identity: (u64, i64, i64),
}

/// The directory mtime for a listing that starts now, and whether it is old enough that an equal
/// mtime later proves the listing is still current.
fn dir_clock(meta: &fs::Metadata) -> (Option<SystemTime>, bool) {
    let mtime = meta.modified().ok();
    let settled = mtime
        .and_then(|time| SystemTime::now().duration_since(time).ok())
        .is_some_and(|age| age >= MTIME_SETTLE);
    (mtime, settled)
}

fn stamp_of(meta: &fs::Metadata) -> FileStamp {
    FileStamp {
        is_dir: meta.is_dir(),
        len: meta.len(),
        modified: meta.modified().ok(),
        #[cfg(unix)]
        identity: {
            use std::os::unix::fs::MetadataExt;
            if meta.is_dir() {
                (0, 0, 0)
            } else {
                (meta.ino(), meta.ctime(), meta.ctime_nsec())
            }
        },
    }
}

/// The git directory of the repository holding `root`, following a `.git` file (linked
/// worktrees and submodules).
fn git_dir(root: &Path) -> Option<PathBuf> {
    root.ancestors().find_map(|folder| {
        let dot = folder.join(".git");
        let meta = fs::metadata(&dot).ok()?;
        if meta.is_dir() {
            return Some(dot);
        }
        let text = fs::read_to_string(&dot).ok()?;
        let target = text.strip_prefix("gitdir:")?.trim();
        Some(folder.join(target))
    })
}

fn stamp_at(path: &Path) -> Option<FileStamp> {
    fs::metadata(path).ok().map(|meta| stamp_of(&meta))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baseline_then_create_modify_delete_events() {
        let dir = lumen_common::testutil::TestDir::new("watch-basic");
        let root = lumen_common::paths::canonicalize(&*dir).expect("canonical");
        let mut watcher = PollWatcher::new(root.clone());
        assert!(watcher.scan_now().is_empty());
        assert_eq!(watcher.watched_dirs(), 1);

        fs::write(root.join("a.txt"), b"one").expect("write");
        let events = watcher.scan_now();
        assert!(
            events
                .iter()
                .any(|event| event.path == root.join("a.txt") && event.kind == WatchKind::Created),
            "{events:?}"
        );

        fs::write(root.join("a.txt"), b"much longer content").expect("modify");
        let events = watcher.scan_now();
        assert!(
            events
                .iter()
                .any(|event| event.path == root.join("a.txt") && event.kind == WatchKind::Changed),
            "{events:?}"
        );

        fs::remove_file(root.join("a.txt")).expect("remove");
        let events = watcher.scan_now();
        assert!(
            events
                .iter()
                .any(|event| event.path == root.join("a.txt") && event.kind == WatchKind::Removed),
            "{events:?}"
        );
    }

    /// Coarse file clocks leave the directory mtime unchanged by a create that follows the
    /// listing closely. Putting the old mtime back reproduces that on a fine-grained clock
    /// (Unix only: std cannot open a directory to set its times on Windows).
    #[cfg(unix)]
    #[test]
    fn a_create_that_leaves_the_directory_mtime_unchanged_is_reported() {
        let dir = lumen_common::testutil::TestDir::new("watch-coarse");
        let root = lumen_common::paths::canonicalize(&*dir).expect("canonical");
        let before = fs::metadata(&root)
            .and_then(|meta| meta.modified())
            .expect("mtime");
        let mut watcher = PollWatcher::new(root.clone());
        let _ = watcher.scan_now();
        fs::write(root.join("a.txt"), b"one").expect("write");
        fs::File::open(&root)
            .and_then(|handle| handle.set_modified(before))
            .expect("restore mtime");
        let events = watcher.scan_now();
        assert!(
            events
                .iter()
                .any(|event| event.path == root.join("a.txt") && event.kind == WatchKind::Created),
            "{events:?}"
        );
    }

    #[test]
    fn new_nested_directory_is_watched_and_reports_children() {
        let dir = lumen_common::testutil::TestDir::new("watch-nested");
        let root = lumen_common::paths::canonicalize(&*dir).expect("canonical");
        let mut watcher = PollWatcher::new(root.clone());
        let _ = watcher.scan_now();
        fs::create_dir(root.join("sub")).expect("mkdir");
        let events = watcher.scan_now();
        assert!(
            events
                .iter()
                .any(|event| event.path == root.join("sub") && event.kind == WatchKind::Created)
        );
        assert_eq!(watcher.watched_dirs(), 2, "new directory watched");
        fs::write(root.join("sub").join("b.txt"), b"x").expect("write");
        let events = watcher.scan_now();
        assert!(
            events
                .iter()
                .any(|event| event.path == root.join("sub").join("b.txt")
                    && event.kind == WatchKind::Created)
        );
    }

    #[test]
    fn interval_gates_automatic_ticks() {
        let dir = lumen_common::testutil::TestDir::new("watch-interval");
        let root = lumen_common::paths::canonicalize(&*dir).expect("canonical");
        let mut watcher = PollWatcher::new(root.clone());
        watcher.set_interval(Duration::from_millis(50));
        let start = Instant::now();
        let _ = watcher.poll(start);
        fs::write(root.join("a.txt"), b"x").expect("write");
        let early = watcher.poll(start + Duration::from_millis(10));
        assert!(early.is_empty());
        let later = watcher.poll(start + Duration::from_millis(60));
        assert!(!later.is_empty());
    }

    fn watched(tag: &str) -> (lumen_common::testutil::TestDir, PathBuf, PollWatcher) {
        let dir = lumen_common::testutil::TestDir::new(tag);
        let root = lumen_common::paths::canonicalize(&*dir).expect("canonical");
        let watcher = PollWatcher::new(root.clone());
        (dir, root, watcher)
    }

    #[test]
    fn a_removed_folder_leaves_nothing_behind() {
        let (_dir, root, mut watcher) = watched("watch-subtree");
        fs::create_dir_all(root.join("d/e")).expect("mkdir");
        fs::write(root.join("d/a"), b"x").expect("write");
        fs::write(root.join("d/e/b"), b"x").expect("write");
        watcher.scan_now();
        for _ in 0..3 {
            fs::remove_dir_all(root.join("d")).expect("remove");
            watcher.scan_now();
            watcher.scan_now();
            assert!(watcher.files.is_empty(), "{:?}", watcher.files);
            fs::create_dir_all(root.join("d/e")).expect("mkdir");
            fs::write(root.join("d/a"), b"x").expect("write");
            fs::write(root.join("d/e/b"), b"x").expect("write");
            watcher.scan_now();
            watcher.scan_now();
        }
        assert_eq!(watcher.files.len(), 2, "{:?}", watcher.files);
        assert_eq!(watcher.dir_order.len(), 3, "{:?}", watcher.dir_order);
    }

    #[test]
    fn a_folder_renamed_only_in_case_is_watched_once() {
        let (_dir, root, mut watcher) = watched("watch-case");
        fs::create_dir(root.join("Src")).expect("mkdir");
        fs::write(root.join("Src/a"), b"x").expect("write");
        watcher.scan_now();
        fs::rename(root.join("Src"), root.join("src")).expect("rename");
        watcher.scan_now();
        watcher.scan_now();
        assert!(!watcher.dirs.contains_key(&root.join("Src")));
        assert_eq!(watcher.files, [root.join("src/a")]);
    }

    /// A stat that fails once (a network mount, a delete-then-write save) does not end the
    /// checks on a file.
    #[test]
    fn a_file_missing_for_one_check_is_still_checked() {
        let (_dir, root, mut watcher) = watched("watch-blink");
        let path = root.join("a.txt");
        fs::write(&path, b"one").expect("write");
        watcher.scan_now();
        fs::rename(&path, root.join(".away")).expect("rename");
        watcher.scan_files(&mut Vec::new());
        fs::rename(root.join(".away"), &path).expect("rename back");
        watcher.scan_files(&mut Vec::new());
        fs::write(&path, b"much longer content").expect("rewrite");
        let mut events = Vec::new();
        watcher.scan_files(&mut events);
        assert!(
            events
                .iter()
                .any(|event| event.path == path && event.kind == WatchKind::Changed),
            "{events:?}"
        );
    }

    /// Coarse clocks, `cp -p` and `rsync -t` leave size and mtime as they were.
    #[cfg(unix)]
    #[test]
    fn a_same_size_rewrite_with_the_old_mtime_is_reported() {
        let (_dir, root, mut watcher) = watched("watch-mtime");
        let path = root.join("a.txt");
        fs::write(&path, b"aaaa").expect("write");
        let written = fs::metadata(&path)
            .and_then(|meta| meta.modified())
            .expect("mtime");
        watcher.scan_now();
        // Change times advance in kernel ticks.
        std::thread::sleep(Duration::from_millis(30));
        fs::write(&path, b"bbbb").expect("rewrite");
        fs::File::options()
            .write(true)
            .open(&path)
            .and_then(|file| file.set_modified(written))
            .expect("restore mtime");
        let events = watcher.scan_now();
        assert!(
            events
                .iter()
                .any(|event| event.path == path && event.kind == WatchKind::Changed),
            "{events:?}"
        );
    }

    /// A linked worktree's refs live in the shared git directory.
    #[test]
    fn a_change_to_the_shared_refs_of_a_linked_worktree_is_a_repository_change() {
        let (_dir, root, _) = watched("watch-refs");
        let (common, tree) = (root.join("main/.git"), root.join("tree"));
        let own = common.join("worktrees/tree");
        fs::create_dir_all(&own).expect("mkdir");
        fs::create_dir_all(&tree).expect("mkdir");
        fs::write(tree.join(".git"), format!("gitdir: {}\n", own.display())).expect("link");
        fs::write(own.join("commondir"), "../..\n").expect("commondir");
        fs::write(own.join("HEAD"), "ref: refs/heads/a\n").expect("head");
        let mut watcher = PollWatcher::new(tree);
        watcher.scan_now();
        for file in ["packed-refs", "reftable/tables.list"] {
            let path = common.join(file);
            fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            fs::write(&path, "0000 refs/heads/a\n").expect("write");
            let events = watcher.scan_now();
            assert!(
                events.iter().any(|event| event.kind == WatchKind::Repo),
                "{file}: {events:?}"
            );
        }
    }

    #[test]
    fn force_rescan_reports_changes_made_between_ticks() {
        let dir = lumen_common::testutil::TestDir::new("watch-rescan");
        let root = lumen_common::paths::canonicalize(&*dir).expect("canonical");
        let mut watcher = PollWatcher::new(root.clone());
        let _ = watcher.scan_now();
        fs::write(root.join("missed.txt"), b"y").expect("write");
        let events = watcher.force_rescan();
        assert!(
            events
                .iter()
                .any(|event| event.path == root.join("missed.txt")
                    && event.kind == WatchKind::Created)
        );
    }

    #[test]
    fn large_folder_work_is_bounded_per_tick() {
        let dir = lumen_common::testutil::TestDir::new("watch-budget");
        let root = lumen_common::paths::canonicalize(&*dir).expect("canonical");
        for index in 0..(FILE_BUDGET + 50) {
            fs::write(root.join(format!("f{index}")), b"").expect("write");
        }
        let mut watcher = PollWatcher::new(root.clone());
        let _ = watcher.scan_now();
        for index in 0..(FILE_BUDGET + 50) {
            fs::write(root.join(format!("f{index}")), b"changed content").expect("modify");
        }
        let first = watcher.scan_now();
        assert!(first.len() <= FILE_BUDGET);
        let mut total = first.len();
        for _ in 0..4 {
            total += watcher.scan_now().len();
            if total >= FILE_BUDGET + 50 {
                break;
            }
        }
        assert!(
            total >= FILE_BUDGET + 50,
            "events drained across ticks: {total}"
        );
    }
}

#[cfg(test)]
mod hot_tests {
    use super::*;

    /// A shown file is checked on every tick, so its edit does not wait for the round-robin.
    #[test]
    fn a_shown_file_is_reported_on_the_first_tick_of_a_large_workspace() {
        let dir = lumen_common::testutil::TestDir::new("watch-hot");
        let root = lumen_common::paths::canonicalize(&*dir).expect("canonical");
        for index in 0..(FILE_BUDGET * 3) {
            fs::write(root.join(format!("f{index:05}")), b"").expect("write");
        }
        let mut watcher = PollWatcher::new(root.clone());
        let _ = watcher.scan_now();
        let last = root.join(format!("f{:05}", FILE_BUDGET * 3 - 1));
        fs::write(&last, b"edited").expect("edit");
        // Without the hint the round-robin needs three ticks to reach it.
        watcher.set_hot(Vec::new(), vec![last.clone()]);
        let events = watcher.scan_now();
        assert_eq!(
            events.iter().filter(|event| event.path == last).count(),
            1,
            "{events:?}"
        );
        let mut later = Vec::new();
        for _ in 0..4 {
            later.extend(watcher.scan_now());
        }
        assert!(later.iter().all(|event| event.path != last), "{later:?}");
    }

    #[test]
    fn a_shown_folder_reports_new_files_on_the_first_tick() {
        let dir = lumen_common::testutil::TestDir::new("watch-hot-dir");
        let root = lumen_common::paths::canonicalize(&*dir).expect("canonical");
        for index in 0..(DIR_BUDGET * 3) {
            fs::create_dir(root.join(format!("d{index:04}"))).expect("mkdir");
        }
        let mut watcher = PollWatcher::new(root.clone());
        let _ = watcher.scan_now();
        let shown = root.join(format!("d{:04}", DIR_BUDGET * 3 - 1));
        fs::write(shown.join("new.txt"), b"x").expect("write");
        watcher.set_hot(vec![shown.clone()], Vec::new());
        let events = watcher.scan_now();
        assert!(
            events.iter().any(
                |event| event.path == shown.join("new.txt") && event.kind == WatchKind::Created
            ),
            "{events:?}"
        );
    }

    #[test]
    fn a_change_of_repository_state_alone_is_reported() {
        let dir = lumen_common::testutil::TestDir::new("watch-repo");
        let root = lumen_common::paths::canonicalize(&*dir).expect("canonical");
        let git = root.join("real-git-dir");
        fs::create_dir_all(git.join("logs")).expect("git dir");
        fs::write(git.join("HEAD"), b"ref: refs/heads/a\n").expect("head");
        // A linked worktree: `.git` is a file naming the real directory.
        let work = root.join("work");
        fs::create_dir(&work).expect("work");
        fs::write(work.join(".git"), b"gitdir: ../real-git-dir\n").expect("link");
        let mut watcher = PollWatcher::new(work);
        let _ = watcher.scan_now();
        assert!(watcher.scan_now().is_empty());
        fs::write(git.join("index"), b"staged").expect("index");
        let events = watcher.scan_now();
        assert!(
            events.iter().any(|event| event.kind == WatchKind::Repo),
            "{events:?}"
        );
    }
}

#[cfg(test)]
mod ref_tests {
    use super::*;

    /// Write a loose ref the way Git does: `<name>.lock`, renamed over `<name>`.
    fn update(git: &Path, name: &str, oid: char) {
        let path = git.join(name);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        let lock = git.join(format!("{name}.lock"));
        fs::write(&lock, format!("{}\n", oid.to_string().repeat(40))).expect("lock");
        fs::rename(&lock, &path).expect("rename");
    }

    fn repo_seen(events: &[WatchEvent]) -> bool {
        events.iter().any(|event| event.kind == WatchKind::Repo)
    }

    /// A git directory built by hand: branch `main` tracking `origin/main`.
    fn layout(git: &Path) {
        fs::create_dir_all(git).expect("git dir");
        fs::write(git.join("HEAD"), "ref: refs/heads/main\n").expect("head");
        fs::write(
            git.join("config"),
            "[core]\n\tbare = false\n[branch \"main\"]\n\tremote = origin\n\tmerge = refs/heads/main\n",
        )
        .expect("config");
        update(git, "refs/heads/main", '1');
        update(git, "refs/remotes/origin/main", '1');
        update(git, "logs/refs/heads/main", '1');
        fs::create_dir_all(git.join("refs/tags")).expect("tags");
    }

    fn repository(tag: &str) -> (lumen_common::testutil::TestDir, PathBuf, PollWatcher) {
        let dir = lumen_common::testutil::TestDir::new(tag);
        let root = lumen_common::paths::canonicalize(&*dir).expect("canonical");
        layout(&root.join(".git"));
        let mut watcher = PollWatcher::new(root.clone());
        let _ = watcher.scan_now();
        (dir, root.join(".git"), watcher)
    }

    #[test]
    fn an_updated_remote_tracking_ref_is_a_repository_change() {
        let (_dir, git, mut watcher) = repository("watch-push");
        update(&git, "refs/remotes/origin/main", '2');
        let events = watcher.scan_now();
        assert!(repo_seen(&events), "{events:?}");
    }

    #[test]
    fn a_new_nested_branch_is_a_repository_change_and_stays_watched() {
        let (_dir, git, mut watcher) = repository("watch-branch");
        update(&git, "refs/heads/feature/x", '2');
        let events = watcher.scan_now();
        assert!(repo_seen(&events), "{events:?}");
        update(&git, "refs/heads/feature/x", '3');
        let events = watcher.scan_now();
        assert!(repo_seen(&events), "{events:?}");
    }

    #[test]
    fn a_new_tag_is_a_repository_change() {
        let (_dir, git, mut watcher) = repository("watch-tag");
        update(&git, "refs/tags/v1", '2');
        let events = watcher.scan_now();
        assert!(repo_seen(&events), "{events:?}");
    }

    #[test]
    fn unchanged_refs_report_nothing() {
        let (_dir, _git, mut watcher) = repository("watch-quiet");
        for _ in 0..4 {
            let events = watcher.scan_now();
            assert!(!repo_seen(&events), "{events:?}");
        }
    }

    /// Coarse file clocks can leave a young directory mtime unchanged by a later rename.
    #[cfg(unix)]
    #[test]
    fn a_ref_update_that_leaves_the_directory_mtime_unchanged_is_reported() {
        let (_dir, git, mut watcher) = repository("watch-ref-coarse");
        let folder = git.join("refs/remotes/origin");
        let before = fs::metadata(&folder)
            .and_then(|meta| meta.modified())
            .expect("mtime");
        update(&git, "refs/remotes/origin/main", '2');
        fs::File::open(&folder)
            .and_then(|handle| handle.set_modified(before))
            .expect("restore mtime");
        let events = watcher.scan_now();
        assert!(repo_seen(&events), "{events:?}");
    }

    #[test]
    fn past_the_folder_cap_the_upstream_ref_is_still_checked() {
        let dir = lumen_common::testutil::TestDir::new("watch-ref-cap");
        let root = lumen_common::paths::canonicalize(&*dir).expect("canonical");
        let git = root.join(".git");
        layout(&git);
        for index in 0..300 {
            fs::create_dir_all(git.join(format!("refs/heads/team{index:03}"))).expect("mkdir");
        }
        let mut watcher = PollWatcher::new(root);
        let _ = watcher.scan_now();
        assert!(!repo_seen(&watcher.scan_now()));
        update(&git, "refs/remotes/origin/main", '2');
        let events = watcher.scan_now();
        assert!(repo_seen(&events), "{events:?}");
    }

    #[test]
    fn a_linked_worktree_sees_the_shared_refs_change() {
        let dir = lumen_common::testutil::TestDir::new("watch-ref-linked");
        let root = lumen_common::paths::canonicalize(&*dir).expect("canonical");
        let (common, tree) = (root.join("main/.git"), root.join("tree"));
        layout(&common);
        let own = common.join("worktrees/tree");
        fs::create_dir_all(&own).expect("mkdir");
        fs::create_dir_all(&tree).expect("mkdir");
        fs::write(tree.join(".git"), format!("gitdir: {}\n", own.display())).expect("link");
        fs::write(own.join("commondir"), "../..\n").expect("commondir");
        fs::write(own.join("HEAD"), "ref: refs/heads/main\n").expect("head");
        let mut watcher = PollWatcher::new(tree);
        let _ = watcher.scan_now();
        update(&common, "refs/remotes/origin/main", '2');
        let events = watcher.scan_now();
        assert!(repo_seen(&events), "{events:?}");
    }
}

#[cfg(test)]
mod thread_tests {
    use super::*;

    #[test]
    fn the_watch_thread_delivers_changes() {
        let dir = lumen_common::testutil::TestDir::new("watch-thread");
        let root = lumen_common::paths::canonicalize(&*dir).expect("canonical");
        let watcher = WatchThread::spawn(root.clone()).expect("thread");
        let mut round = 0;
        lumen_common::testutil::wait_for("a watcher event", || {
            // Keep writing: the first files may be part of the baseline.
            round += 1;
            fs::write(root.join(format!("f{round}")), b"x").expect("write");
            !watcher.poll().is_empty()
        });
        assert_eq!(watcher.root(), root.as_path());
    }
}

#[cfg(test)]
mod native_tests {
    use super::*;

    /// Every batch until `path` is reported.
    fn until(watcher: &WatchThread, path: &Path) -> Vec<WatchEvent> {
        let mut seen = Vec::new();
        lumen_common::testutil::wait_for("the change", || {
            seen.extend(watcher.poll());
            seen.iter().any(|event| event.path == path)
        });
        seen
    }

    #[test]
    fn changes_are_notified_from_shown_folders_and_not_from_build_output() {
        let dir = lumen_common::testutil::TestDir::new("watch-native");
        let root = lumen_common::paths::canonicalize(&*dir).expect("canonical");
        fs::create_dir(root.join("target")).expect("target");
        let watcher = WatchThread::spawn(root.clone()).expect("thread");
        let marker = root.join("ready");
        lumen_common::testutil::wait_for("the watch", || {
            fs::write(&marker, "x").expect("write");
            !watcher.poll().is_empty()
        });
        fs::write(root.join("target/out"), "x").expect("build output");
        fs::write(root.join("a.txt"), "x").expect("write");
        let seen = until(&watcher, &root.join("a.txt"));
        assert!(
            !seen
                .iter()
                .any(|event| event.path == root.join("target/out"))
        );

        // The root is deleted and made again: changes in the new one still arrive.
        fs::remove_dir_all(&root).expect("remove");
        fs::create_dir(&root).expect("again");
        lumen_common::testutil::wait_for("the new root", || {
            fs::write(root.join("b.txt"), "x").expect("write");
            watcher
                .poll()
                .iter()
                .any(|event| event.path == root.join("b.txt"))
        });
    }
}
