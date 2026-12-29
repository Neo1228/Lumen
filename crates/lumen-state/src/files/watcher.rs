//! Stat-based polling watcher for the workspace tree.
//!
//! Every tick stats what the app shows (visible tree rows and open files) and the repository's
//! own state files, then a bounded slice of the rest of the workspace: directories whose mtime
//! changed are re-listed (cheap add/remove detection) and known files are stat-checked
//! round-robin for content edits. Work is capped per tick so a large repository never blocks the
//! UI thread, and a forced rescan recovers from missed events. Uses only `std::fs` metadata, so
//! it behaves the same on macOS, Linux and Windows with no extra dependency; the platform
//! change APIs (`FSEvents`, inotify, `ReadDirectoryChangesW`) need one, or `unsafe`.

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::ffi::OsString;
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
/// The gap while the window is not focused: nobody is watching the tree change.
const UNFOCUSED_INTERVAL: Duration = Duration::from_secs(2);
/// Most shown files, and most shown folders, checked on every tick (about a millisecond).
pub(crate) const HOT_BUDGET: usize = 256;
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
    /// A repository state file changed; no workspace path did.
    Repo,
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

/// Largest file whose bytes a ref listing compares: a loose ref is one object id and a newline.
const REF_CONTENT_MAX: u64 = 256;

/// A ref folder entry. Windows stamps file times from a clock that moves about every 15 ms, so
/// two same-length refs written inside one tick have equal stamps; their bytes still differ.
#[derive(Clone, Debug, PartialEq, Eq)]
struct RefEntry {
    stamp: FileStamp,
    content: Option<u64>,
}

impl RefEntry {
    fn read(path: &Path, meta: &fs::Metadata) -> Self {
        let content = (meta.is_file() && meta.len() <= REF_CONTENT_MAX)
            .then(|| fs::read(path).ok())
            .flatten()
            .map(|bytes| {
                use std::hash::{Hash, Hasher};
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                bytes.hash(&mut hasher);
                hasher.finish()
            });
        Self {
            stamp: stamp_of(meta),
            content,
        }
    }

    fn at(path: &Path) -> Option<Self> {
        fs::metadata(path).ok().map(|meta| Self::read(path, &meta))
    }
}

#[derive(Debug, Default)]
struct RefDir {
    mtime: Option<SystemTime>,
    /// See [`DirRecord::settled`].
    settled: bool,
    entries: BTreeMap<OsString, RefEntry>,
}

impl RefDir {
    /// List `dir`, leaving out Git's `*.lock` files. A missing folder lists as empty.
    fn read(dir: &Path) -> Self {
        // Before the listing, so an entry added during it changes what is compared later.
        let (mtime, settled) = fs::metadata(dir)
            .ok()
            .map_or((None, false), |meta| dir_clock(&meta));
        let entries = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| {
                Path::new(&entry.file_name())
                    .extension()
                    .is_none_or(|end| end != "lock")
            })
            .take(MAX_ENTRIES_PER_DIR)
            .filter_map(|entry| {
                let path = entry.path();
                let meta = fs::symlink_metadata(&path).ok()?;
                (!meta.is_symlink()).then(|| (entry.file_name(), RefEntry::read(&path, &meta)))
            })
            .collect();
        Self {
            mtime,
            settled,
            entries,
        }
    }

    fn folders<'a>(&'a self, dir: &'a Path) -> impl Iterator<Item = PathBuf> + 'a {
        self.entries
            .iter()
            .filter(|(_, entry)| entry.stamp.is_dir)
            .map(move |(name, _)| dir.join(name))
    }
}

/// The ref the upstream of `branch` is tracked in, from the text of a repository's config,
/// assuming the default fetch refspec.
fn upstream_ref(config: &str, branch: &str) -> Option<String> {
    let header = format!("[branch \"{branch}\"]");
    let (mut inside, mut remote, mut merge) = (false, None, None);
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == header;
        } else if inside && let Some((key, value)) = line.split_once('=') {
            let value = value.trim().trim_matches('"');
            match key.trim().to_ascii_lowercase().as_str() {
                "remote" => remote = Some(value),
                "merge" => merge = Some(value),
                _ => {}
            }
        }
    }
    let (remote, merge) = (remote?, merge?);
    if remote == "." {
        return Some(merge.to_owned());
    }
    let name = merge.strip_prefix("refs/heads/")?;
    Some(format!("refs/remotes/{remote}/{name}"))
}

/// Loose refs and their logs. Git replaces a ref by renaming a lock file over it, which
/// touches the folder's mtime, so one stat per folder finds the change.
#[derive(Debug)]
struct RefWatch {
    git: PathBuf,
    shared: PathBuf,
    dirs: BTreeMap<PathBuf, RefDir>,
    /// Some folder is left out because of [`MAX_REF_DIRS`].
    overflow: bool,
    /// Stamps of `HEAD` and `config` that `named` was worked out from.
    named_from: (Option<FileStamp>, Option<FileStamp>),
    /// The current branch's ref and its upstream's, checked by name after an overflow.
    named: Vec<(PathBuf, Option<RefEntry>)>,
}

impl RefWatch {
    fn new(git: PathBuf, shared: PathBuf) -> Self {
        let mut watch = Self {
            git,
            shared,
            dirs: BTreeMap::new(),
            overflow: false,
            named_from: (None, None),
            named: Vec::new(),
        };
        watch.add(watch.shared.join("refs"));
        watch.add(watch.shared.join("logs/refs"));
        watch.scan_named();
        watch
    }

    /// Record `top` and the folders below it, nearest first, up to the cap.
    fn add(&mut self, top: PathBuf) {
        let mut queue = VecDeque::from([top]);
        while let Some(dir) = queue.pop_front() {
            if self.dirs.contains_key(&dir) {
                continue;
            }
            if self.dirs.len() >= MAX_REF_DIRS {
                self.overflow = true;
                break;
            }
            let record = RefDir::read(&dir);
            queue.extend(record.folders(&dir));
            self.dirs.insert(dir, record);
        }
    }

    /// A path that shows the refs moved since the last call, if they did.
    fn scan(&mut self) -> Option<PathBuf> {
        let mut changed = None;
        let mut found = Vec::new();
        let roots = [self.shared.join("refs"), self.shared.join("logs/refs")];
        self.dirs.retain(|dir, record| {
            let (mtime, gone) = match fs::metadata(dir) {
                Ok(meta) => (meta.modified().ok(), false),
                Err(err) => (None, err.kind() == std::io::ErrorKind::NotFound),
            };
            // A folder that did not answer keeps what is known.
            if mtime.is_none() && !gone {
                return true;
            }
            if mtime == record.mtime && (record.settled || gone) {
                return true;
            }
            let now = RefDir::read(dir);
            if now.mtime != record.mtime || now.entries != record.entries {
                changed = Some(dir.clone());
                found.extend(now.folders(dir));
            }
            *record = now;
            // The two roots stay, so that their creation is seen.
            !gone || roots.contains(dir)
        });
        for dir in found {
            self.add(dir);
        }
        self.scan_named().or(changed)
    }

    fn scan_named(&mut self) -> Option<PathBuf> {
        if !self.overflow {
            return None;
        }
        let from = (
            stamp_at(&self.git.join("HEAD")),
            stamp_at(&self.shared.join("config")),
        );
        if from != self.named_from {
            self.named_from = from;
            let head = fs::read_to_string(self.git.join("HEAD")).unwrap_or_default();
            let names = head
                .trim()
                .strip_prefix("ref: ")
                .map_or_else(Vec::new, |current| {
                    let config = fs::read_to_string(self.shared.join("config")).unwrap_or_default();
                    let upstream = current
                        .strip_prefix("refs/heads/")
                        .and_then(|branch| upstream_ref(&config, branch));
                    std::iter::once(current.to_owned())
                        .chain(upstream)
                        .collect()
                });
            let known = std::mem::take(&mut self.named);
            self.named = names
                .into_iter()
                .map(|name| {
                    let path = self.shared.join(name);
                    let stamp = known
                        .iter()
                        .find(|(old, _)| *old == path)
                        .map_or_else(|| RefEntry::at(&path), |(_, stamp)| stamp.clone());
                    (path, stamp)
                })
                .collect();
        }
        let mut changed = None;
        for (path, stamp) in &mut self.named {
            let now = RefEntry::at(path);
            if now != *stamp {
                *stamp = now;
                changed = Some(path.clone());
            }
        }
        changed
    }
}

/// Folders found and lost while listing, applied after the slice.
#[derive(Default)]
struct DirDelta {
    new: Vec<PathBuf>,
    removed: HashSet<PathBuf>,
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
    hot_dirs: Vec<PathBuf>,
    hot_files: Vec<PathBuf>,
    /// Repository state files and the stamp last seen for each.
    repo_files: Vec<(PathBuf, Option<FileStamp>)>,
    /// Loose refs; `None` without a repository or with reftable, whose table list is above.
    refs: Option<RefWatch>,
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
            hot_dirs: Vec::new(),
            hot_files: Vec::new(),
            repo_files: Vec::new(),
            refs: None,
        }
    }

    /// Check these folders and files on every tick, ahead of the round-robin.
    pub(crate) fn set_hot(&mut self, dirs: Vec<PathBuf>, files: Vec<PathBuf>) {
        self.hot_dirs = dirs;
        self.hot_files = files;
    }

    /// Poll at the focused or the background cadence; regaining focus ticks at once.
    pub(crate) fn set_focused(&mut self, focused: bool) {
        self.interval = if focused {
            self.last_tick = None;
            POLL_INTERVAL
        } else {
            UNFOCUSED_INTERVAL
        };
    }

    fn baseline_repo(&mut self) {
        self.repo_files = Vec::new();
        self.refs = None;
        let Some(dir) = git_dir(&self.root) else {
            return;
        };
        let shared = fs::read_to_string(dir.join("commondir"))
            .map_or_else(|_| dir.clone(), |to| dir.join(to.trim()));
        let mut paths: Vec<PathBuf> = REPO_STATE_FILES.iter().map(|name| dir.join(name)).collect();
        for name in SHARED_STATE_FILES {
            let path = shared.join(name);
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
        self.repo_files = paths
            .into_iter()
            .map(|path| {
                let stamp = stamp_at(&path);
                (path, stamp)
            })
            .collect();
        if !shared.join("reftable/tables.list").exists() {
            self.refs = Some(RefWatch::new(dir, shared));
        }
    }

    fn scan_repo(&mut self, events: &mut Vec<WatchEvent>) {
        for (path, stamp) in &mut self.repo_files {
            let now = stamp_at(path);
            if now != *stamp {
                *stamp = now;
                events.push(WatchEvent {
                    path: path.clone(),
                    kind: WatchKind::Repo,
                });
            }
        }
        if let Some(path) = self.refs.as_mut().and_then(RefWatch::scan) {
            events.push(WatchEvent {
                path,
                kind: WatchKind::Repo,
            });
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
            self.baseline_repo();
            self.baseline_step(DIR_BUDGET);
            return events;
        }
        self.scan_repo(&mut events);
        self.scan_hot(&mut events);
        self.scan_dirs(&mut events);
        self.scan_files(&mut events);
        // `git init` while watching: start following the new repository's state.
        if self.repo_files.is_empty() && events.iter().any(|event| event.path.ends_with(".git")) {
            self.baseline_repo();
        }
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
        self.baseline_repo();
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

    /// The shown folders and files, every tick.
    fn scan_hot(&mut self, events: &mut Vec<WatchEvent>) {
        let mut delta = DirDelta::default();
        let dirs = std::mem::take(&mut self.hot_dirs);
        for dir in &dirs {
            if self.dirs.contains_key(dir) {
                self.scan_dir(dir, events, &mut delta);
            }
        }
        self.hot_dirs = dirs;
        self.apply_delta(delta, events);
        let files = std::mem::take(&mut self.hot_files);
        for path in &files {
            self.check_file(path, events);
        }
        self.hot_files = files;
    }

    fn scan_dirs(&mut self, events: &mut Vec<WatchEvent>) {
        let total = self.dir_order.len();
        if total == 0 {
            return;
        }
        let mut visited = 0;
        let start_cursor = self.dir_cursor;
        let mut delta = DirDelta::default();
        while visited < DIR_BUDGET && visited < total {
            let index = (start_cursor + visited) % total;
            visited += 1;
            let dir = self.dir_order[index].clone();
            self.scan_dir(&dir, events, &mut delta);
        }
        self.dir_cursor = (start_cursor + visited) % total;
        self.apply_delta(delta, events);
    }

    /// Re-list `dir` when its mtime does not prove the listing current.
    fn scan_dir(&mut self, dir: &Path, events: &mut Vec<WatchEvent>, delta: &mut DirDelta) {
        let meta = match fs::metadata(dir) {
            Ok(meta) => meta,
            // The directory vanished: every known path under it is gone.
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) =>
            {
                delta.removed.insert(dir.to_path_buf());
                return;
            }
            // A mount that did not answer this time: what is known stays.
            Err(_) => return,
        };
        let (mtime, settled) = dir_clock(&meta);
        let recorded = self.dirs.get(dir);
        let same_mtime = mtime.is_some() && recorded.is_some_and(|record| record.mtime == mtime);
        if same_mtime && recorded.is_some_and(|record| record.settled) {
            // Directory mtime shortcut: no entry add/remove/rename happened.
            return;
        }
        let mut current: BTreeMap<String, FileStamp> = BTreeMap::new();
        let Ok(read) = fs::read_dir(dir) else {
            return;
        };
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
                delta.new.push(path.clone());
            }
            current.insert(name, stamp_of(&meta));
        }
        if let Some(previous) = self.dirs.get(dir).map(|record| &record.entries) {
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
                    // is left to the file checks, which report it within their budget.
                    Some(old) if same_mtime && !old.is_dir && !stamp.is_dir => {
                        *stamp = old.clone();
                    }
                    Some(old) if old != stamp => {
                        let path = dir.join(name);
                        if old.is_dir && !stamp.is_dir {
                            // The folder of this name goes; the file that took it stays.
                            delta.removed.insert(path.clone());
                            self.files.push(path.clone());
                        } else if stamp.is_dir && !old.is_dir {
                            self.files.retain(|known| known != &path);
                        }
                        events.push(WatchEvent {
                            path,
                            kind: WatchKind::Changed,
                        });
                    }
                    Some(_) => {}
                }
            }
            for (name, old) in previous {
                if !current.contains_key(name) {
                    let path = dir.join(name);
                    if old.is_dir {
                        delta.removed.insert(path.clone());
                    } else {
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
            dir.to_path_buf(),
            DirRecord {
                mtime,
                settled,
                entries: current,
            },
        );
    }

    /// Drop vanished folders from the round-robin and record newly found ones.
    fn apply_delta(&mut self, delta: DirDelta, events: &mut Vec<WatchEvent>) {
        if !delta.removed.is_empty() {
            // Everything below a lost folder goes with it. `starts_with` is case-sensitive, so
            // `Src` renamed to `src` is lost too, though the old name still answers on some
            // volumes.
            let lost = |path: &Path| delta.removed.iter().any(|gone| path.starts_with(gone));
            self.dirs.retain(|dir, record| {
                let keep = !lost(dir);
                if !keep {
                    events.extend(record.entries.keys().map(|name| WatchEvent {
                        path: dir.join(name),
                        kind: WatchKind::Removed,
                    }));
                }
                keep
            });
            self.dir_order.retain(|dir| !lost(dir));
            self.files
                .retain(|file| delta.removed.contains(file) || !lost(file));
            self.dir_cursor = self
                .dir_cursor
                .checked_rem(self.dir_order.len())
                .unwrap_or(0);
            self.file_cursor = self.file_cursor.checked_rem(self.files.len()).unwrap_or(0);
        }
        let mut queue: VecDeque<PathBuf> = delta.new.into();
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

    /// Compare one known file with its recorded stamp. A failed stat changes nothing: the
    /// parent's listing decides what is gone, so a file missed once is still checked.
    fn check_file(&mut self, path: &Path, events: &mut Vec<WatchEvent>) {
        let (Some(parent), Some(name)) = (
            path.parent(),
            path.file_name().and_then(|name| name.to_str()),
        ) else {
            return;
        };
        let Some(record) = self.dirs.get_mut(parent) else {
            return;
        };
        let Some(recorded) = record.entries.get_mut(name) else {
            return;
        };
        if let Ok(meta) = fs::metadata(path) {
            let stamp = stamp_of(&meta);
            if stamp != *recorded {
                *recorded = stamp;
                events.push(WatchEvent {
                    path: path.to_path_buf(),
                    kind: WatchKind::Changed,
                });
            }
        }
    }

    fn scan_files(&mut self, events: &mut Vec<WatchEvent>) {
        let total = self.files.len();
        if total == 0 {
            return;
        }
        let mut checked = 0;
        while checked < FILE_BUDGET && checked < total {
            let index = self.file_cursor % total;
            self.file_cursor = (index + 1) % total;
            checked += 1;
            let path = self.files[index].clone();
            self.check_file(&path, events);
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

/// What the app tells the watch thread.
enum Command {
    Hot {
        dirs: Vec<PathBuf>,
        files: Vec<PathBuf>,
    },
    Focused(bool),
}

/// A [`PollWatcher`] on its own thread: the stat walk never runs on the UI thread. Dropping the
/// handle ends the thread and discards what it had not delivered.
#[derive(Debug)]
pub(crate) struct WatchThread {
    root: PathBuf,
    events: Receiver<Vec<WatchEvent>>,
    commands: Sender<Command>,
    /// Shown folders and files last sent to the thread.
    hot: (Vec<PathBuf>, Vec<PathBuf>),
    /// When the shown set was last collected.
    hot_at: Option<Instant>,
    focused: bool,
}

/// Minimum gap between two collections of the shown set.
const HOT_REFRESH: Duration = Duration::from_millis(250);

impl WatchThread {
    /// Watch `root`; `None` when no thread could be started.
    pub(crate) fn spawn(root: PathBuf) -> Option<Self> {
        // One batch of room: the walk waits for the app instead of queueing without bound.
        let (events_tx, events) = mpsc::sync_channel(1);
        let (commands, told) = mpsc::channel::<Command>();
        let mut watcher = PollWatcher::new(root.clone());
        std::thread::Builder::new()
            .name("file-watcher".to_owned())
            .spawn(move || {
                loop {
                    let batch = watcher.poll(Instant::now());
                    if !batch.is_empty() {
                        if events_tx.send(batch).is_err() {
                            break;
                        }
                        lumen_core::jobs::notify_completion();
                    }
                    match told.recv_timeout(watcher.interval) {
                        Ok(Command::Hot { dirs, files }) => watcher.set_hot(dirs, files),
                        Ok(Command::Focused(focused)) => watcher.set_focused(focused),
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
            })
            .ok()?;
        Some(Self {
            root,
            events,
            commands,
            hot: (Vec::new(), Vec::new()),
            hot_at: None,
            focused: true,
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

    /// Follow the window's focus: a background window is polled less often.
    pub(crate) fn set_focused(&mut self, focused: bool) {
        if self.focused != focused {
            self.focused = focused;
            let _ = self.commands.send(Command::Focused(focused));
        }
    }

    /// True when the shown set is old enough to collect again.
    pub(crate) fn hot_due(&self) -> bool {
        self.hot_at.is_none_or(|at| at.elapsed() >= HOT_REFRESH)
    }

    /// The folders and files the app shows now, checked on every tick.
    pub(crate) fn set_hot(&mut self, mut dirs: Vec<PathBuf>, mut files: Vec<PathBuf>) {
        self.hot_at = Some(Instant::now());
        dirs.truncate(HOT_BUDGET);
        files.truncate(HOT_BUDGET);
        if self.hot.0 == dirs && self.hot.1 == files {
            return;
        }
        self.hot = (dirs.clone(), files.clone());
        let _ = self.commands.send(Command::Hot { dirs, files });
    }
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
