//! Stat-based polling watcher for the workspace tree.
//!
//! Every tick stats a bounded slice of the workspace: directories whose mtime changed are
//! re-listed (cheap add/remove detection) and known files are stat-checked round-robin for
//! content edits. Work is capped per tick so a large repository never blocks the UI thread,
//! and a forced rescan recovers from missed events. Uses only `std::fs` metadata, so it
//! behaves the same on macOS, Linux and Windows with no extra dependency.

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime};

/// Directories statted per tick.
pub(crate) const DIR_BUDGET: usize = 128;
/// Files stat-checked per tick.
pub(crate) const FILE_BUDGET: usize = 800;
/// Minimum gap between automatic ticks.
pub(crate) const POLL_INTERVAL: Duration = Duration::from_millis(400);
/// Most events returned by one tick; the rest wait for the next one.
pub(crate) const MAX_EVENTS: usize = 256;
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
pub(crate) enum WatchKind {
    Created,
    Changed,
    Removed,
}

/// One observed filesystem change, workspace-relative when possible.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct WatchEvent {
    pub path: PathBuf,
    pub kind: WatchKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileStamp {
    is_dir: bool,
    len: u64,
    modified: Option<SystemTime>,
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
    }
}

#[derive(Debug)]
struct DirRecord {
    mtime: Option<SystemTime>,
    /// An equal `mtime` means no entry was added or removed since the listing ([`dir_clock`]).
    settled: bool,
    entries: BTreeMap<String, FileStamp>,
}

/// Bounded stat-poll maintenance over a workspace root.
#[derive(Debug)]
pub(crate) struct PollWatcher {
    root: PathBuf,
    dirs: BTreeMap<PathBuf, DirRecord>,
    dir_order: Vec<PathBuf>,
    files: Vec<PathBuf>,
    file_cursor: usize,
    dir_cursor: usize,
    pending_events: VecDeque<WatchEvent>,
    last_tick: Option<Instant>,
    interval: Duration,
    baseline_queue: VecDeque<PathBuf>,
    baseline_active: bool,
    baseline_entries: usize,
}

impl PollWatcher {
    /// Watch `root`; the first tick records a baseline and reports nothing.
    #[must_use]
    pub(crate) fn new(root: PathBuf) -> Self {
        Self {
            root,
            dirs: BTreeMap::new(),
            dir_order: Vec::new(),
            files: Vec::new(),
            file_cursor: 0,
            dir_cursor: 0,
            pending_events: VecDeque::new(),
            last_tick: None,
            interval: POLL_INTERVAL,
            baseline_queue: VecDeque::new(),
            baseline_active: false,
            baseline_entries: 0,
        }
    }

    /// Override the minimum gap between automatic ticks (tests use a short gap).
    #[cfg(test)]
    pub(crate) fn set_interval(&mut self, interval: Duration) {
        self.interval = interval;
    }

    /// Number of directories currently watched.
    #[must_use]
    #[cfg(test)]
    pub(crate) fn watched_dirs(&self) -> usize {
        self.dirs.len()
    }

    /// Automatic tick: honour [`Self::interval`], then run a bounded poll step.
    pub(crate) fn poll(&mut self, now: Instant) -> Vec<WatchEvent> {
        if let Some(last) = self.last_tick
            && now.saturating_duration_since(last) < self.interval
        {
            return Vec::new();
        }
        self.last_tick = Some(now);
        self.scan_step()
    }

    /// One bounded poll step regardless of the interval.
    #[cfg(test)]
    pub(crate) fn scan_now(&mut self) -> Vec<WatchEvent> {
        if !self.dirs.contains_key(Path::new(&self.root)) {
            self.baseline_full();
            return Vec::new();
        }
        self.scan_step()
    }

    fn scan_step(&mut self) -> Vec<WatchEvent> {
        let mut events: Vec<WatchEvent> = Vec::new();
        if self.baseline_active {
            self.baseline_step(DIR_BUDGET);
            return events;
        }
        if !self.dirs.contains_key(Path::new(&self.root)) {
            // Baseline pass: record the current tree without reporting it, a slice per tick.
            self.baseline_queue.clear();
            self.baseline_queue.push_back(self.root.clone());
            self.baseline_active = true;
            self.baseline_entries = 0;
            self.dirs.clear();
            self.dir_order.clear();
            self.files.clear();
            self.baseline_step(DIR_BUDGET);
            return events;
        }
        self.scan_dirs(&mut events);
        self.scan_files(&mut events);
        while let Some(event) = self.pending_events.pop_front() {
            if events.len() >= MAX_EVENTS {
                self.pending_events.push_front(event);
                break;
            }
            events.push(event);
        }
        events
    }

    #[cfg(test)]
    fn baseline_full(&mut self) {
        self.baseline_queue.clear();
        self.baseline_queue.push_back(self.root.clone());
        self.baseline_active = true;
        self.baseline_entries = 0;
        self.dirs.clear();
        self.dir_order.clear();
        self.files.clear();
        while self.baseline_active {
            self.baseline_step(usize::MAX);
        }
        self.dir_cursor = 0;
        self.file_cursor = 0;
    }

    fn baseline_step(&mut self, budget: usize) {
        let mut processed = 0usize;
        while processed < budget && !self.baseline_queue.is_empty() {
            processed += 1;
            if self.dirs.len() >= MAX_WATCHED_DIRS || self.baseline_entries >= MAX_WATCHED_ENTRIES {
                break;
            }
            let Some(dir) = self.baseline_queue.pop_front() else {
                break;
            };
            let Ok(meta) = fs::metadata(&dir) else {
                continue;
            };
            let (mtime, settled) = dir_clock(&meta);
            let mut entries = BTreeMap::new();
            let mut files = Vec::new();
            if let Ok(read) = fs::read_dir(&dir) {
                for entry in read.flatten() {
                    if entries.len() >= MAX_ENTRIES_PER_DIR
                        || self.baseline_entries >= MAX_WATCHED_ENTRIES
                    {
                        break;
                    }
                    let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                        continue;
                    };
                    let path = entry.path();
                    let Ok(meta) = fs::symlink_metadata(&path) else {
                        continue;
                    };
                    if meta.is_symlink() {
                        continue;
                    }
                    self.baseline_entries += 1;
                    let stamp = stamp_of(&meta);
                    let is_dir = stamp.is_dir;
                    entries.insert(name.clone(), stamp);
                    if is_dir {
                        if !SKIP_DIRS.contains(&name.as_str()) {
                            self.baseline_queue.push_back(path.clone());
                        }
                    } else {
                        files.push(path);
                    }
                }
            }
            self.dirs.insert(
                dir.clone(),
                DirRecord {
                    mtime,
                    settled,
                    entries,
                },
            );
            self.files.extend(files);
            self.dir_order.push(dir);
        }
        if self.baseline_queue.is_empty()
            || self.dirs.len() >= MAX_WATCHED_DIRS
            || self.baseline_entries >= MAX_WATCHED_ENTRIES
        {
            self.baseline_active = false;
            self.baseline_queue.clear();
            self.dir_cursor = 0;
            self.file_cursor = 0;
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one linear sequence of steps; splitting would hide the order"
    )]
    fn scan_dirs(&mut self, events: &mut Vec<WatchEvent>) {
        let total = self.dir_order.len();
        if total == 0 {
            return;
        }
        let mut visited = 0;
        let start_cursor = self.dir_cursor;
        let mut new_dirs: Vec<PathBuf> = Vec::new();
        let mut removed_dirs: HashSet<PathBuf> = HashSet::new();
        while visited < DIR_BUDGET && visited < total {
            let index = (start_cursor + visited) % total;
            visited += 1;
            let dir = self.dir_order[index].clone();
            let Ok(meta) = fs::metadata(&dir) else {
                // The directory vanished: every known path under it is gone.
                if let Some(record) = self.dirs.remove(&dir) {
                    for name in record.entries.keys() {
                        events.push(WatchEvent {
                            path: dir.join(name),
                            kind: WatchKind::Removed,
                        });
                    }
                }
                removed_dirs.insert(dir);
                continue;
            };
            let (mtime, settled) = dir_clock(&meta);
            let recorded = self.dirs.get(&dir);
            let same_mtime =
                mtime.is_some() && recorded.is_some_and(|record| record.mtime == mtime);
            if same_mtime && recorded.is_some_and(|record| record.settled) {
                // Directory mtime shortcut: no entry add/remove/rename happened.
                continue;
            }
            let mut current: BTreeMap<String, FileStamp> = BTreeMap::new();
            if let Ok(read) = fs::read_dir(&dir) {
                for entry in read.flatten() {
                    if current.len() >= MAX_ENTRIES_PER_DIR {
                        break;
                    }
                    let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                        continue;
                    };
                    let path = entry.path();
                    let Ok(meta) = fs::symlink_metadata(&path) else {
                        continue;
                    };
                    if meta.is_symlink() {
                        continue;
                    }
                    if meta.is_dir()
                        && !SKIP_DIRS.contains(&name.as_str())
                        && !self.dirs.contains_key(&path)
                    {
                        new_dirs.push(path.clone());
                    }
                    current.insert(name, stamp_of(&meta));
                }
            }
            let previous = self.dirs.get(&dir).map(|record| record.entries.clone());
            if let Some(previous) = &previous {
                for (name, stamp) in &mut current {
                    match previous.get(name) {
                        None => {
                            if !stamp.is_dir {
                                self.files.push(dir.join(name));
                            }
                            events.push(WatchEvent {
                                path: dir.join(name),
                                kind: WatchKind::Created,
                            });
                        }
                        // Listed again only because the mtime was young: a content edit
                        // is left to `scan_files`, which reports it within its budget.
                        Some(old) if same_mtime && !old.is_dir && !stamp.is_dir => {
                            *stamp = old.clone();
                        }
                        Some(old) if old != stamp => events.push(WatchEvent {
                            path: dir.join(name),
                            kind: WatchKind::Changed,
                        }),
                        Some(_) => {}
                    }
                }
                for (name, old) in previous {
                    if !current.contains_key(name) {
                        let path = dir.join(name);
                        if !old.is_dir {
                            self.files.retain(|known| known != &path);
                        }
                        events.push(WatchEvent {
                            path,
                            kind: WatchKind::Removed,
                        });
                    }
                }
            }
            self.dirs.insert(
                dir,
                DirRecord {
                    mtime,
                    settled,
                    entries: current,
                },
            );
        }
        self.dir_cursor = if self.dir_order.is_empty() {
            0
        } else {
            (start_cursor + visited) % self.dir_order.len()
        };
        if !removed_dirs.is_empty() {
            self.dir_order.retain(|dir| !removed_dirs.contains(dir));
            if self.dir_order.is_empty() {
                self.dir_cursor = 0;
            } else {
                self.dir_cursor %= self.dir_order.len();
            }
        }
        let mut queue: VecDeque<PathBuf> = new_dirs.into();
        while let Some(dir) = queue.pop_front() {
            if self.dirs.contains_key(&dir) {
                continue;
            }
            if self.dirs.len() >= MAX_WATCHED_DIRS || self.dir_order.len() >= MAX_WATCHED_DIRS {
                break;
            }
            // Before the listing, so an entry added during it changes what is compared later.
            let (mtime, settled) = fs::metadata(&dir)
                .ok()
                .map_or((None, false), |meta| dir_clock(&meta));
            let mut entries = BTreeMap::new();
            if let Ok(read) = fs::read_dir(&dir) {
                for entry in read.flatten() {
                    if entries.len() >= MAX_ENTRIES_PER_DIR {
                        break;
                    }
                    let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                        continue;
                    };
                    let path = entry.path();
                    let Ok(meta) = fs::symlink_metadata(&path) else {
                        continue;
                    };
                    if meta.is_symlink() {
                        continue;
                    }
                    if meta.is_dir() && !SKIP_DIRS.contains(&name.as_str()) {
                        queue.push_back(path.clone());
                    }
                    if !meta.is_dir() {
                        self.files.push(path);
                    }
                    entries.insert(name, stamp_of(&meta));
                }
            }
            self.dirs.insert(
                dir.clone(),
                DirRecord {
                    mtime,
                    settled,
                    entries,
                },
            );
            self.dir_order.push(dir);
        }
    }

    fn scan_files(&mut self, events: &mut Vec<WatchEvent>) {
        let total = self.files.len();
        if total == 0 {
            return;
        }
        let mut checked = 0;
        let mut vanished: Vec<PathBuf> = Vec::new();
        while checked < FILE_BUDGET && checked < total {
            let index = self.file_cursor % total;
            self.file_cursor = (index + 1) % total;
            checked += 1;
            let path = self.files[index].clone();
            let parent = match path.parent() {
                Some(parent) => parent.to_path_buf(),
                None => continue,
            };
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let recorded = self
                .dirs
                .get(&parent)
                .and_then(|record| record.entries.get(name))
                .cloned();
            match (fs::metadata(&path), recorded) {
                (Ok(meta), Some(old)) => {
                    let stamp = stamp_of(&meta);
                    if stamp != old {
                        if let Some(record) = self.dirs.get_mut(&parent) {
                            record.entries.insert(name.to_owned(), stamp);
                        }
                        events.push(WatchEvent {
                            path,
                            kind: WatchKind::Changed,
                        });
                    }
                }
                (Err(_), Some(_)) => vanished.push(path),
                _ => {}
            }
        }
        if !vanished.is_empty() {
            self.files.retain(|path| !vanished.contains(path));
            if self.files.is_empty() {
                self.file_cursor = 0;
            } else {
                self.file_cursor %= self.files.len();
            }
        }
    }

    /// Force a full re-list of the root, emitting events for what differs from the recorded
    /// state. Recovers from events lost while the app was busy or asleep.
    #[cfg(test)]
    pub(crate) fn force_rescan(&mut self) -> Vec<WatchEvent> {
        let mut events = Vec::new();
        let previous = std::mem::take(&mut self.dirs);
        let old_order = std::mem::take(&mut self.dir_order);
        let old_files = std::mem::take(&mut self.files);
        self.baseline_full();
        for dir in old_order.iter().chain(self.dir_order.iter()) {
            let old_entries = previous.get(dir).map(|record| &record.entries);
            let new_entries = self.dirs.get(dir).map(|record| &record.entries);
            match (old_entries, new_entries) {
                (Some(old), Some(new)) => {
                    for (name, stamp) in new {
                        match old.get(name) {
                            None => events.push(WatchEvent {
                                path: dir.join(name),
                                kind: WatchKind::Created,
                            }),
                            Some(prior) if prior != stamp => events.push(WatchEvent {
                                path: dir.join(name),
                                kind: WatchKind::Changed,
                            }),
                            Some(_) => {}
                        }
                    }
                    for name in old.keys() {
                        if !new.contains_key(name) {
                            events.push(WatchEvent {
                                path: dir.join(name),
                                kind: WatchKind::Removed,
                            });
                        }
                    }
                }
                (Some(old), None) => {
                    for name in old.keys() {
                        events.push(WatchEvent {
                            path: dir.join(name),
                            kind: WatchKind::Removed,
                        });
                    }
                }
                (None, Some(new)) => {
                    for name in new.keys() {
                        events.push(WatchEvent {
                            path: dir.join(name),
                            kind: WatchKind::Created,
                        });
                    }
                }
                (None, None) => {}
            }
        }
        let _ = old_files;
        events.retain(|event| !event.path.ends_with(".git"));
        events.truncate(MAX_EVENTS);
        events
    }
}

/// A [`PollWatcher`] on its own thread: the stat walk never runs on the UI thread. Dropping the
/// handle ends the thread and discards what it had not delivered.
#[derive(Debug)]
pub(crate) struct WatchThread {
    root: PathBuf,
    events: Receiver<Vec<WatchEvent>>,
    _stop: Sender<()>,
}

impl WatchThread {
    /// Watch `root`; `None` when no thread could be started.
    pub(crate) fn spawn(root: PathBuf) -> Option<Self> {
        // One batch of room: the walk waits for the app instead of queueing without bound.
        let (events_tx, events) = mpsc::sync_channel(1);
        let (stop, stopped) = mpsc::channel::<()>();
        let mut watcher = PollWatcher::new(root.clone());
        std::thread::Builder::new()
            .name("file-watcher".to_owned())
            .spawn(move || {
                loop {
                    let batch = watcher.poll(Instant::now());
                    if !batch.is_empty() && events_tx.send(batch).is_err() {
                        break;
                    }
                    if stopped.recv_timeout(POLL_INTERVAL) != Err(RecvTimeoutError::Timeout) {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self {
            root,
            events,
            _stop: stop,
        })
    }

    /// Workspace root this watcher covers.
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// The next delivered batch, without waiting.
    pub(crate) fn poll(&self) -> Vec<WatchEvent> {
        self.events.try_recv().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baseline_then_create_modify_delete_events() {
        let dir = lumen_core::testutil::TestDir::new("watch-basic");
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
        let dir = lumen_core::testutil::TestDir::new("watch-coarse");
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
        let dir = lumen_core::testutil::TestDir::new("watch-nested");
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
        let dir = lumen_core::testutil::TestDir::new("watch-interval");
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

    #[test]
    fn force_rescan_reports_changes_made_between_ticks() {
        let dir = lumen_core::testutil::TestDir::new("watch-rescan");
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
        let dir = lumen_core::testutil::TestDir::new("watch-budget");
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
mod thread_tests {
    use super::*;

    #[test]
    fn the_watch_thread_delivers_changes() {
        let dir = lumen_core::testutil::TestDir::new("watch-thread");
        let root = lumen_common::paths::canonicalize(&*dir).expect("canonical");
        let watcher = WatchThread::spawn(root.clone()).expect("thread");
        let mut round = 0;
        lumen_core::testutil::wait_for("a watcher event", || {
            // Keep writing: the first files may be part of the baseline.
            round += 1;
            fs::write(root.join(format!("f{round}")), b"x").expect("write");
            !watcher.poll().is_empty()
        });
        assert_eq!(watcher.root(), root.as_path());
    }
}
