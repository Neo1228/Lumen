//! The polling watcher and its directory scans.

use super::*;

/// Folders found and lost while listing, applied after the slice.
#[derive(Default)]
pub(super) struct DirDelta {
    pub(super) new: Vec<PathBuf>,
    pub(super) removed: HashSet<PathBuf>,
}

#[derive(Debug)]
pub(super) struct DirRecord {
    pub(super) mtime: Option<SystemTime>,
    /// An equal `mtime` means no entry was added or removed since the listing ([`dir_clock`]).
    pub(super) settled: bool,
    pub(super) entries: BTreeMap<String, FileStamp>,
}

/// Bounded stat-poll maintenance over a workspace root.
#[derive(Debug)]
pub struct PollWatcher {
    pub(super) root: PathBuf,
    pub(super) dirs: BTreeMap<PathBuf, DirRecord>,
    pub(super) dir_order: Vec<PathBuf>,
    pub(super) files: Vec<PathBuf>,
    pub(super) file_cursor: usize,
    pub(super) dir_cursor: usize,
    pub(super) pending_events: VecDeque<WatchEvent>,
    pub(super) last_tick: Option<Instant>,
    pub(super) interval: Duration,
    /// Off beside system notifications: only the repository's state is checked then.
    pub(super) walk_tree: bool,
    pub(super) baseline_queue: VecDeque<PathBuf>,
    pub(super) baseline_active: bool,
    pub(super) baseline_entries: usize,
    pub(super) hot_dirs: Vec<PathBuf>,
    pub(super) hot_files: Vec<PathBuf>,
    /// Repository state files and the stamp last seen for each.
    pub(super) repo_files: Vec<(PathBuf, Option<FileStamp>)>,
    /// Loose refs; `None` without a repository or with reftable, whose table list is above.
    pub(super) refs: Option<RefWatch>,
}

impl PollWatcher {
    /// Watch `root`; the first tick records a baseline and reports nothing.
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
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
            walk_tree: true,
            baseline_queue: VecDeque::new(),
            baseline_active: false,
            baseline_entries: 0,
            hot_dirs: Vec::new(),
            hot_files: Vec::new(),
            repo_files: Vec::new(),
            refs: None,
        }
    }

    /// Whether ticks walk the tree, or only check the repository's state.
    pub(super) fn walk_tree(&mut self, walk: bool) {
        self.walk_tree = walk;
        if !walk {
            self.baseline_repo();
        }
    }

    /// Check these folders and files on every tick, ahead of the round-robin.
    pub fn set_hot(&mut self, dirs: Vec<PathBuf>, files: Vec<PathBuf>) {
        self.hot_dirs = dirs;
        self.hot_files = files;
    }

    /// Poll at the focused or the background cadence; regaining focus ticks at once.
    pub fn set_focused(&mut self, focused: bool) {
        self.interval = if focused {
            self.last_tick = None;
            POLL_INTERVAL
        } else {
            UNFOCUSED_INTERVAL
        };
    }

    pub(super) fn baseline_repo(&mut self) {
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

    pub(super) fn scan_repo(&mut self, events: &mut Vec<WatchEvent>) {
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
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_interval(&mut self, interval: Duration) {
        self.interval = interval;
    }

    /// Number of directories currently watched.
    #[must_use]
    #[cfg(any(test, feature = "test-support"))]
    pub fn watched_dirs(&self) -> usize {
        self.dirs.len()
    }

    /// Automatic tick: honour the poll interval, then run a bounded poll step.
    pub fn poll(&mut self, now: Instant) -> Vec<WatchEvent> {
        if let Some(last) = self.last_tick
            && now.saturating_duration_since(last) < self.interval
        {
            return Vec::new();
        }
        self.last_tick = Some(now);
        self.scan_step()
    }

    /// One bounded poll step regardless of the interval.
    #[cfg(any(test, feature = "test-support"))]
    pub fn scan_now(&mut self) -> Vec<WatchEvent> {
        if !self.dirs.contains_key(Path::new(&self.root)) {
            self.baseline_full();
            return Vec::new();
        }
        self.scan_step()
    }

    pub(super) fn scan_step(&mut self) -> Vec<WatchEvent> {
        let mut events: Vec<WatchEvent> = Vec::new();
        if !self.walk_tree {
            self.scan_repo(&mut events);
            // `git init` while watching: start following the new repository's state.
            if self.repo_files.is_empty() && self.root.join(".git").exists() {
                self.baseline_repo();
            }
            return events;
        }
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

    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn baseline_full(&mut self) {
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

    pub(super) fn baseline_step(&mut self, budget: usize) {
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
                            self.baseline_queue.push_back(path);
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
    pub(super) fn scan_hot(&mut self, events: &mut Vec<WatchEvent>) {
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

    pub(super) fn scan_dirs(&mut self, events: &mut Vec<WatchEvent>) {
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
    pub(super) fn scan_dir(
        &mut self,
        dir: &Path,
        events: &mut Vec<WatchEvent>,
        delta: &mut DirDelta,
    ) {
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
                delta.new.push(path);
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
    pub(super) fn apply_delta(&mut self, delta: DirDelta, events: &mut Vec<WatchEvent>) {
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
    pub(super) fn check_file(&mut self, path: &Path, events: &mut Vec<WatchEvent>) {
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

    pub(super) fn scan_files(&mut self, events: &mut Vec<WatchEvent>) {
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
    #[cfg(any(test, feature = "test-support"))]
    pub fn force_rescan(&mut self) -> Vec<WatchEvent> {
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
