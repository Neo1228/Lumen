//! Shared registry of open desktop windows.
//!
//! Each Lumen window is its own OS process (one event loop, one `State`), so the processes
//! coordinate through `<data dir>/windows.json`: live window entries, workspace ownership, a
//! one-slot focus handoff, the startup targets of a new window, and the workspace list restored
//! on the next launch. Every write is a locked read-modify-write (see `windows.lock`) that
//! replaces the file by rename, so a reader never sees a torn file.
//!
//! Liveness is an advisory OS lock per window (`window-locks/<id>.lock`) held for the life of
//! the process. A lock that can be taken again belongs to a window that exited, so stale
//! entries are dropped the next time the registry is updated.

use std::cell::RefCell;
use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

use crate::cli_queue::CliRequest;
use lumen_core::fsutil::{FileLock, ensure_private_dir, write_private};
use lumen_core::timeutil::now_secs;
use serde::{Deserialize, Serialize};

/// File in the data directory holding the window list, workspace claims and restore set.
pub const WINDOW_REGISTRY_FILE: &str = "windows.json";
/// Lock file guarding every read-modify-write of [`WINDOW_REGISTRY_FILE`].
pub const WINDOW_REGISTRY_LOCK: &str = "windows.lock";
/// Directory holding one advisory lock per live window.
pub const WINDOW_LOCKS_DIR: &str = "window-locks";
/// Prefix of the per-process startup intent file a new window leaves for its `State`.
const WINDOW_START_PREFIX: &str = "window-start-";
/// Largest registry or startup file read into memory.
const MAX_REGISTRY_BYTES: u64 = 1024 * 1024;
/// Wait for the registry lock before giving up on a write.
const LOCK_TIMEOUT: Duration = Duration::from_secs(2);
/// How often a window looks at the registry for focus handoffs and list changes.
pub const WINDOW_POLL_INTERVAL: Duration = Duration::from_millis(750);
/// Most workspace paths kept for the next launch's window restore.
const RESTORE_LIMIT: usize = 16;
/// Scheme version written to the registry file.
const REGISTRY_VERSION: u32 = 1;

static WINDOW_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// One open desktop window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowEntry {
    pub id: String,
    pub pid: u32,
    /// Canonical workspace directory this window owns; empty while it owns none.
    #[serde(default)]
    pub workspace: String,
    /// Short label drawn in the Window menu (the workspace folder name).
    #[serde(default)]
    pub title: String,
    /// Unix seconds when the window registered.
    #[serde(default)]
    pub started: u64,
}

impl WindowEntry {
    /// Folder name of the owned workspace, `Lumen` when it owns none.
    #[must_use]
    pub fn label(&self) -> String {
        if self.title.is_empty() {
            "Lumen".to_owned()
        } else {
            self.title.clone()
        }
    }
}

/// A request for another window to come forward.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FocusRequest {
    pub target: String,
    #[serde(default)]
    pub from: String,
    #[serde(default)]
    pub at: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Registry {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub windows: Vec<WindowEntry>,
    #[serde(default)]
    pub restore: Vec<String>,
    #[serde(default)]
    pub focus_request: Option<FocusRequest>,
}

/// Path of the registry file.
#[must_use]
pub fn registry_path(data_dir: &Path) -> PathBuf {
    data_dir.join(WINDOW_REGISTRY_FILE)
}

/// Canonical key for comparing workspace paths across processes.
#[must_use]
pub fn workspace_key(path: &Path) -> String {
    lumen_common::paths::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

fn title_for(workspace: &str) -> String {
    Path::new(workspace)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .map_or_else(|| "Lumen".to_owned(), str::to_owned)
}

pub fn read_registry(data_dir: &Path) -> Registry {
    let path = registry_path(data_dir);
    if std::fs::metadata(&path).is_ok_and(|meta| meta.len() > MAX_REGISTRY_BYTES) {
        return Registry::default();
    }
    let Ok(bytes) = std::fs::read(&path) else {
        return Registry::default();
    };
    let Ok(mut registry) = serde_json::from_slice::<Registry>(&bytes) else {
        return Registry::default();
    };
    if registry.version == 0 {
        registry.version = REGISTRY_VERSION;
    }
    registry
}

fn write_registry(data_dir: &Path, registry: &Registry) -> Result<(), String> {
    ensure_private_dir(data_dir)
        .map_err(|err| format!("io: could not create {}: {err}", data_dir.display()))?;
    let payload = serde_json::to_vec_pretty(registry)
        .map_err(|err| format!("serialize: could not encode windows: {err}"))?;
    let path = registry_path(data_dir);
    // The other windows read the file again whenever it is written.
    if std::fs::read(&path).is_ok_and(|known| known == payload) {
        return Ok(());
    }
    write_private(&path, &payload)
        .map_err(|err| format!("io: could not replace windows.json: {err}"))
}

/// Locked read-modify-write of the registry. The closure returns `Err` to abort without writing.
fn update_registry<T>(
    data_dir: &Path,
    change: impl FnOnce(&mut Registry) -> Result<T, String>,
) -> Result<T, String> {
    ensure_private_dir(data_dir)
        .map_err(|err| format!("io: could not create {}: {err}", data_dir.display()))?;
    let lock_path = data_dir.join(WINDOW_REGISTRY_LOCK);
    let _lock = FileLock::acquire(&lock_path, LOCK_TIMEOUT)
        .ok_or_else(|| format!("io: timed out waiting for {}", lock_path.display()))?;
    let mut registry = read_registry(data_dir);
    registry.version = REGISTRY_VERSION;
    let result = change(&mut registry)?;
    write_registry(data_dir, &registry)?;
    Ok(result)
}

fn window_lock_path(data_dir: &Path, id: &str) -> PathBuf {
    data_dir.join(WINDOW_LOCKS_DIR).join(format!("{id}.lock"))
}

fn open_window_lock(path: &Path) -> Result<File, String> {
    if let Some(parent) = path.parent() {
        ensure_private_dir(parent)
            .map_err(|err| format!("io: could not create {}: {err}", parent.display()))?;
    }
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(path)
        .map_err(|err| format!("io: could not open {}: {err}", path.display()))
}

/// Whether the process that registered `id` still holds its advisory lock.
fn window_alive(data_dir: &Path, id: &str) -> bool {
    let path = window_lock_path(data_dir, id);
    let Ok(file) = OpenOptions::new().read(true).write(true).open(&path) else {
        return false;
    };
    match file.try_lock() {
        Ok(()) => {
            let _ = file.unlock();
            // The lock is free, so the previous holder is gone; remove the orphaned file.
            drop(file);
            let _ = std::fs::remove_file(&path);
            false
        }
        Err(std::fs::TryLockError::WouldBlock) => true,
        Err(std::fs::TryLockError::Error(_)) => false,
    }
}

fn prune_dead(data_dir: &Path, registry: &mut Registry) {
    registry
        .windows
        .retain(|entry| window_alive(data_dir, &entry.id));
}

fn live_entries(data_dir: &Path, registry: &Registry) -> Vec<WindowEntry> {
    registry
        .windows
        .iter()
        .filter(|entry| window_alive(data_dir, &entry.id))
        .cloned()
        .collect()
}

/// The live window entries, newest registration last.
fn refresh_restore(registry: &mut Registry) {
    let mut restore = Vec::new();
    for entry in &registry.windows {
        if !entry.workspace.is_empty() && !restore.contains(&entry.workspace) {
            restore.push(entry.workspace.clone());
            if restore.len() >= RESTORE_LIMIT {
                break;
            }
        }
    }
    registry.restore = restore;
}

fn allocate_id(registry: &Registry) -> String {
    let pid = std::process::id();
    loop {
        let seq = WINDOW_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let id = format!("w-{pid}-{seq}");
        if !registry.windows.iter().any(|entry| entry.id == id) {
            return id;
        }
    }
}

/// A held per-window lock and registry entry. Dropping it removes the window from the registry.
#[derive(Debug)]
pub struct WindowHandle {
    data_dir: PathBuf,
    id: String,
    lock: Option<File>,
    lock_path: PathBuf,
    workspace: String,
    title: String,
}

impl WindowHandle {
    /// Register a window that owns `workspace`. The caller keeps the handle for the life of the
    /// window; its lock proves liveness to the other processes.
    pub fn register(data_dir: &Path, workspace: Option<&Path>) -> Result<Self, String> {
        ensure_private_dir(data_dir)
            .map_err(|err| format!("io: could not create {}: {err}", data_dir.display()))?;
        ensure_private_dir(&data_dir.join(WINDOW_LOCKS_DIR))
            .map_err(|err| format!("io: could not create window locks: {err}"))?;
        // Reserve an id outside the registry lock, then claim it with the OS lock.
        let probe = read_registry(data_dir);
        let id = allocate_id(&probe);
        let lock_path = window_lock_path(data_dir, &id);
        let mut lock = open_window_lock(&lock_path)?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => {
                return Err("io: a window with this id is already running".into());
            }
            Err(std::fs::TryLockError::Error(err)) => {
                return Err(format!("io: could not lock {}: {err}", lock_path.display()));
            }
        }
        {
            use std::io::Write;
            let _ = lock.set_len(0);
            let _ = lock.write_all(format!("{}\n", std::process::id()).as_bytes());
            let _ = lock.flush();
        }
        let workspace = workspace.map(workspace_key).unwrap_or_default();
        let entry = WindowEntry {
            id: id.clone(),
            pid: std::process::id(),
            title: title_for(&workspace),
            workspace: workspace.clone(),
            started: now_secs(),
        };
        let result = update_registry(data_dir, |registry| {
            prune_dead(data_dir, registry);
            registry.windows.push(entry.clone());
            refresh_restore(registry);
            Ok(())
        });
        if let Err(err) = result {
            let _ = lock.unlock();
            drop(lock);
            let _ = std::fs::remove_file(&lock_path);
            return Err(err);
        }
        Ok(Self {
            data_dir: data_dir.to_path_buf(),
            id,
            lock: Some(lock),
            lock_path,
            workspace,
            title: entry.title,
        })
    }

    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    #[must_use]
    pub fn workspace(&self) -> &str {
        &self.workspace
    }

    /// Replace this window's workspace claim and update the restore snapshot.
    pub fn set_workspace(&mut self, workspace: Option<&Path>) {
        let key = workspace.map(workspace_key).unwrap_or_default();
        if key == self.workspace {
            return;
        }
        self.workspace = key.clone();
        self.title = title_for(&key);
        let id = self.id.clone();
        let title = self.title.clone();
        let _ = update_registry(&self.data_dir, |registry| {
            prune_dead(&self.data_dir, registry);
            // A window with no folder is between two of them or about to close. It stays listed,
            // and so counted as open, until its handle drops: a close can still be cancelled.
            if let Some(entry) = registry.windows.iter_mut().find(|entry| entry.id == id) {
                entry.workspace = key;
                entry.title = title;
            }
            refresh_restore(registry);
            Ok(())
        });
    }
}

impl Drop for WindowHandle {
    fn drop(&mut self) {
        if let Some(file) = self.lock.take() {
            let _ = file.unlock();
            drop(file);
        }
        let _ = std::fs::remove_file(&self.lock_path);
        let id = self.id.clone();
        let _ = update_registry(&self.data_dir, |registry| {
            registry.windows.retain(|entry| entry.id != id);
            if registry
                .focus_request
                .as_ref()
                .is_some_and(|request| request.target == id)
            {
                registry.focus_request = None;
            }
            // The restore list keeps the last set of open workspaces: removing one closed
            // window while others stay open must not drop it from a later multi-window restore.
            Ok(())
        });
    }
}

/// Live window entries, oldest registration first.
#[must_use]
pub fn live_windows(data_dir: &Path) -> Vec<WindowEntry> {
    live_entries(data_dir, &read_registry(data_dir))
}

/// The live window that owns `workspace`, if any.
#[must_use]
pub fn workspace_owner(data_dir: &Path, workspace: &Path) -> Option<WindowEntry> {
    let key = workspace_key(workspace);
    live_entries(data_dir, &read_registry(data_dir))
        .into_iter()
        .find(|entry| !entry.workspace.is_empty() && entry.workspace == key)
}

/// Ask `target` to come forward. `from` is the requesting window id (or `launcher`).
pub fn request_focus(data_dir: &Path, target: &str, from: &str) -> Result<(), String> {
    update_registry(data_dir, |registry| {
        prune_dead(data_dir, registry);
        if !registry.windows.iter().any(|entry| entry.id == target) {
            return Err("window is no longer open".into());
        }
        registry.focus_request = Some(FocusRequest {
            target: target.to_owned(),
            from: from.to_owned(),
            at: now_secs(),
        });
        Ok(())
    })
}

pub fn take_focus_request(data_dir: &Path, id: &str) -> bool {
    let registry = read_registry(data_dir);
    if registry
        .focus_request
        .as_ref()
        .is_none_or(|request| request.target != id)
    {
        return false;
    }
    let mut fired = false;
    let _ = update_registry(data_dir, |registry| {
        if registry
            .focus_request
            .as_ref()
            .is_some_and(|request| request.target == id)
        {
            registry.focus_request = None;
            fired = true;
        }
        Ok(())
    });
    fired
}

fn startup_path(data_dir: &Path, pid: u32) -> PathBuf {
    data_dir.join(format!("{WINDOW_START_PREFIX}{pid}.json"))
}

/// Write the open requests a new window process applies once its `State` starts.
pub fn write_startup_requests(data_dir: &Path, requests: &[CliRequest]) -> Result<(), String> {
    ensure_private_dir(data_dir)
        .map_err(|err| format!("io: could not create {}: {err}", data_dir.display()))?;
    let payload = serde_json::to_vec(requests)
        .map_err(|err| format!("serialize: could not encode startup targets: {err}"))?;
    let path = startup_path(data_dir, std::process::id());
    write_private(&path, payload)
        .map_err(|err| format!("io: could not write {}: {err}", path.display()))
}

pub fn take_startup_requests(data_dir: &Path, pid: u32) -> Vec<CliRequest> {
    let path = startup_path(data_dir, pid);
    let Ok(meta) = std::fs::metadata(&path) else {
        return Vec::new();
    };
    if meta.len() > MAX_REGISTRY_BYTES {
        let _ = std::fs::remove_file(&path);
        return Vec::new();
    }
    // lossy-read: one-shot requests, removed once read.
    let bytes = std::fs::read(&path).unwrap_or_default();
    let _ = std::fs::remove_file(&path);
    serde_json::from_slice::<Vec<CliRequest>>(&bytes).unwrap_or_default()
}

/// Take and clear the workspace list restored on the next normal launch.
#[must_use]
pub fn take_restore_workspaces(data_dir: &Path) -> Vec<PathBuf> {
    let registry = read_registry(data_dir);
    if registry.restore.is_empty() {
        return Vec::new();
    }
    let paths: Vec<PathBuf> = registry
        .restore
        .iter()
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
        .collect();
    let _ = update_registry(data_dir, |registry| {
        registry.restore.clear();
        Ok(())
    });
    paths
}

/// What a window process knows about the shared registry.
#[derive(Debug)]
pub struct WindowsState {
    data_dir: PathBuf,
    pub handle: Option<WindowHandle>,
    cache: RefCell<WindowCache>,
    pub last_poll: Option<Instant>,
    launcher: fn(Option<&Path>) -> Result<u32, String>,
    /// This window's folder is handed to another one and its close is not settled yet.
    released: bool,
}

#[derive(Debug, Default)]
struct WindowCache {
    stamp: Option<(SystemTime, u64)>,
    entries: Vec<WindowEntry>,
}

/// Start another Lumen process for a new window. Overridable in tests so no GUI is spawned.
pub type WindowLauncher = fn(Option<&Path>) -> Result<u32, String>;

fn spawn_window_process(workspace: Option<&Path>) -> Result<u32, String> {
    let exe = std::env::current_exe()
        .map_err(|err| format!("could not find the Lumen executable: {err}"))?;
    let mut command = lumen_common::proc::command(exe);
    command.arg("--new-window");
    if let Some(workspace) = workspace {
        command.arg(workspace);
    }
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    command
        .spawn()
        .map(|child| child.id())
        .map_err(|err| format!("could not start a new Lumen process: {err}"))
}

impl WindowsState {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            data_dir: data_dir.to_path_buf(),
            handle: None,
            cache: RefCell::new(WindowCache::default()),
            last_poll: None,
            launcher: spawn_window_process,
            released: false,
        }
    }

    /// Register this state as a window owning `workspace`. Called once for a desktop state.
    pub fn register(&mut self, workspace: &Path) {
        match WindowHandle::register(&self.data_dir, Some(workspace)) {
            Ok(handle) => self.handle = Some(handle),
            Err(_) => self.handle = None,
        }
        self.refresh();
    }

    pub fn current_id(&self) -> Option<&str> {
        self.handle.as_ref().map(WindowHandle::id)
    }

    pub fn set_launcher(&mut self, launcher: WindowLauncher) {
        self.launcher = launcher;
    }

    /// Refresh the cached live entry list when `windows.json` changed on disk.
    pub fn refresh(&self) -> Vec<WindowEntry> {
        let path = registry_path(&self.data_dir);
        let stamp = std::fs::metadata(&path)
            .ok()
            .and_then(|meta| meta.modified().ok().map(|at| (at, meta.len())));
        {
            let cache = self.cache.borrow();
            if cache.stamp == stamp {
                return cache.entries.clone();
            }
        }
        let registry = read_registry(&self.data_dir);
        let entries = live_entries(&self.data_dir, &registry);
        self.cache.borrow_mut().stamp = stamp;
        self.cache.borrow_mut().entries = entries.clone();
        entries
    }

    pub fn entries(&self) -> Vec<WindowEntry> {
        self.refresh()
    }

    /// The live window (other than this one) that owns `path`.
    pub fn owner_of(&self, path: &Path) -> Option<WindowEntry> {
        let key = workspace_key(path);
        let own = self.current_id().map(str::to_owned);
        self.refresh().into_iter().find(|entry| {
            Some(entry.id.as_str()) != own.as_deref()
                && !entry.workspace.is_empty()
                && entry.workspace == key
        })
    }

    /// Workspace keys owned by other live windows.
    pub fn claimed_keys(&self) -> HashSet<String> {
        let own = self.current_id().map(str::to_owned);
        self.refresh()
            .into_iter()
            .filter(|entry| Some(entry.id.as_str()) != own.as_deref())
            .filter(|entry| !entry.workspace.is_empty())
            .map(|entry| entry.workspace)
            .collect()
    }

    /// Update this window's claim after a workspace switch.
    pub fn set_workspace(&mut self, path: &Path) {
        self.released = false;
        if let Some(handle) = self.handle.as_mut() {
            handle.set_workspace(Some(path));
            self.last_poll = None;
            self.refresh();
        }
    }

    /// Drop this window's workspace claim while it is handed to another window.
    pub fn release_workspace(&mut self) {
        if let Some(handle) = self.handle.as_mut() {
            handle.set_workspace(None);
            self.released = true;
            self.refresh();
        }
    }

    pub fn request_focus(&self, target: &str) -> Result<(), String> {
        if self.current_id() == Some(target) {
            return Ok(());
        }
        let own = self.current_id().unwrap_or("window");
        request_focus(&self.data_dir, target, own)
    }

    /// Consume a pending focus request aimed at this window; true when the host should raise it.
    pub fn take_focus(&self) -> bool {
        self.current_id()
            .is_some_and(|id| take_focus_request(&self.data_dir, id))
    }

    /// Whether the folder is handed away and the window has not closed or taken it back.
    #[must_use]
    pub fn released(&self) -> bool {
        self.released
    }

    pub fn launcher(&self) -> WindowLauncher {
        self.launcher
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_common::fs_atomic::files_written_for_tests;

    #[test]
    fn the_list_is_written_once_for_a_change_and_not_at_all_without_one() {
        // In a process of its own, where the count is that of this test alone.
        if lumen_common::testutil::rerun_with_env(
            module_path!(),
            "the_list_is_written_once_for_a_change_and_not_at_all_without_one",
            &[],
        ) {
            return;
        }
        let dir = lumen_common::testutil::TestDir::new("window-writes");
        let mut handle = WindowHandle::register(&dir, Some(&dir)).expect("registered");
        let before = files_written_for_tests();
        assert!(update_registry(&dir, |_| Ok(())).is_ok());
        assert_eq!(files_written_for_tests() - before, 0, "nothing changed");
        // A window hands its folder to a new one and closes.
        handle.set_workspace(None);
        handle.set_workspace(None);
        assert_eq!(files_written_for_tests() - before, 1, "handed over");
        assert_eq!(read_registry(&dir).windows.len(), 1, "still open");
        drop(handle);
        assert_eq!(files_written_for_tests() - before, 2, "closed");
        assert!(read_registry(&dir).windows.is_empty());
    }
}
