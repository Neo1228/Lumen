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

use lumen_companion::cli_queue::CliRequest;
use lumen_core::fsutil::{FileLock, ensure_private_dir, write_private};
use lumen_core::timeutil::now_secs;
use serde::{Deserialize, Serialize};

use crate::State;
use crate::status::StatusMessage;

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
struct Registry {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    windows: Vec<WindowEntry>,
    #[serde(default)]
    restore: Vec<String>,
    #[serde(default)]
    focus_request: Option<FocusRequest>,
}

/// Path of the registry file.
#[must_use]
pub fn registry_path(data_dir: &Path) -> PathBuf {
    data_dir.join(WINDOW_REGISTRY_FILE)
}

/// Canonical key for comparing workspace paths across processes.
#[must_use]
pub fn workspace_key(path: &Path) -> String {
    std::fs::canonicalize(path)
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

fn read_registry(data_dir: &Path) -> Registry {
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
    write_private(&registry_path(data_dir), &payload)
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
    pid: u32,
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
            pid: entry.pid,
            workspace,
            title: entry.title,
        })
    }

    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    #[must_use]
    pub fn pid(&self) -> u32 {
        self.pid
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

fn take_focus_request(data_dir: &Path, id: &str) -> bool {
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

fn take_startup_requests(data_dir: &Path, pid: u32) -> Vec<CliRequest> {
    let path = startup_path(data_dir, pid);
    let Ok(meta) = std::fs::metadata(&path) else {
        return Vec::new();
    };
    if meta.len() > MAX_REGISTRY_BYTES {
        let _ = std::fs::remove_file(&path);
        return Vec::new();
    }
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
pub(crate) struct WindowsState {
    data_dir: PathBuf,
    handle: Option<WindowHandle>,
    cache: RefCell<WindowCache>,
    last_poll: Option<Instant>,
    launcher: fn(Option<&Path>) -> Result<u32, String>,
}

#[derive(Debug, Default)]
struct WindowCache {
    stamp: Option<(SystemTime, u64)>,
    entries: Vec<WindowEntry>,
}

/// Start another Lumen process for a new window. Overridable in tests so no GUI is spawned.
pub(crate) type WindowLauncher = fn(Option<&Path>) -> Result<u32, String>;

fn spawn_window_process(workspace: Option<&Path>) -> Result<u32, String> {
    let exe = std::env::current_exe()
        .map_err(|err| format!("could not find the Lumen executable: {err}"))?;
    let mut command = std::process::Command::new(exe);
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
    pub(crate) fn new(data_dir: &Path) -> Self {
        Self {
            data_dir: data_dir.to_path_buf(),
            handle: None,
            cache: RefCell::new(WindowCache::default()),
            last_poll: None,
            launcher: spawn_window_process,
        }
    }

    /// Register this state as a window owning `workspace`. Called once for a desktop state.
    pub(crate) fn register(&mut self, workspace: &Path) {
        match WindowHandle::register(&self.data_dir, Some(workspace)) {
            Ok(handle) => self.handle = Some(handle),
            Err(_) => self.handle = None,
        }
        self.refresh();
    }

    pub(crate) fn current_id(&self) -> Option<&str> {
        self.handle.as_ref().map(WindowHandle::id)
    }

    #[cfg(test)]
    pub(crate) fn set_launcher(&mut self, launcher: WindowLauncher) {
        self.launcher = launcher;
    }

    /// Refresh the cached live entry list when `windows.json` changed on disk.
    pub(crate) fn refresh(&self) -> Vec<WindowEntry> {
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

    pub(crate) fn entries(&self) -> Vec<WindowEntry> {
        self.refresh()
    }

    /// The live window (other than this one) that owns `path`.
    pub(crate) fn owner_of(&self, path: &Path) -> Option<WindowEntry> {
        let key = workspace_key(path);
        let own = self.current_id().map(str::to_owned);
        self.refresh().into_iter().find(|entry| {
            Some(entry.id.as_str()) != own.as_deref()
                && !entry.workspace.is_empty()
                && entry.workspace == key
        })
    }

    /// Workspace keys owned by other live windows.
    pub(crate) fn claimed_keys(&self) -> HashSet<String> {
        let own = self.current_id().map(str::to_owned);
        self.refresh()
            .into_iter()
            .filter(|entry| Some(entry.id.as_str()) != own.as_deref())
            .filter(|entry| !entry.workspace.is_empty())
            .map(|entry| entry.workspace)
            .collect()
    }

    /// Update this window's claim after a workspace switch.
    pub(crate) fn set_workspace(&mut self, path: &Path) {
        if let Some(handle) = self.handle.as_mut() {
            handle.set_workspace(Some(path));
            self.last_poll = None;
            self.refresh();
        }
    }

    /// Drop this window's workspace claim while it is handed to another window.
    pub(crate) fn release_workspace(&mut self) {
        if let Some(handle) = self.handle.as_mut() {
            handle.set_workspace(None);
            self.refresh();
        }
    }

    pub(crate) fn request_focus(&self, target: &str) -> Result<(), String> {
        if self.current_id() == Some(target) {
            return Ok(());
        }
        let own = self.current_id().unwrap_or("window");
        request_focus(&self.data_dir, target, own)
    }

    /// Consume a pending focus request aimed at this window; true when the host should raise it.
    fn take_focus(&self) -> bool {
        self.current_id()
            .is_some_and(|id| take_focus_request(&self.data_dir, id))
    }

    fn launcher(&self) -> WindowLauncher {
        self.launcher
    }
}

impl State {
    pub(crate) fn apply_window_startup_requests(&mut self) {
        for request in take_startup_requests(&self.data_dir, std::process::id()) {
            self.apply_cli_request(request);
        }
    }

    /// Live window list for the Window menu, oldest first.
    #[must_use]
    pub fn window_entries(&self) -> Vec<WindowEntry> {
        self.windows.entries()
    }

    /// This window's registry id, when the state is a desktop window.
    #[must_use]
    pub fn current_window_id(&self) -> Option<String> {
        self.windows.current_id().map(str::to_owned)
    }

    /// Consume a pending focus request aimed at this window and raise it.
    pub(crate) fn windows_tick(&mut self) -> bool {
        if self.windows.handle.is_none() {
            return false;
        }
        let due = self
            .windows
            .last_poll
            .is_none_or(|at| self.store.clock.since(at) >= WINDOW_POLL_INTERVAL);
        if !due {
            return false;
        }
        self.windows.last_poll = Some(self.store.clock.now());
        if self.windows.take_focus() {
            self.request_window_command(lumen_input::WindowCommand::Raise);
            return true;
        }
        false
    }

    /// Ask another window to come forward; the target raises itself on its next registry poll.
    pub fn focus_window(&mut self, id: &str) {
        if self.windows.current_id() == Some(id) {
            return;
        }
        match self.windows.request_focus(id) {
            Ok(()) => {
                self.status = StatusMessage::info(crate::i18n::tr("state.window.brought_forward"));
                self.windows.refresh();
            }
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.window.focus_failed",
                    &[("err", crate::i18n::Arg::Str(&err.to_string()))],
                ));
            }
        }
    }

    /// Open the first workspace another live window does not own (home, then the current
    /// folder's parent, then recent workspaces).
    fn free_workspace_for_new_window(&self) -> Option<PathBuf> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        candidates.extend(self.recent_workspaces.iter().map(PathBuf::from));
        if let Some(parent) = self.cwd.parent() {
            candidates.push(parent.to_path_buf());
        }
        if let Some(home) = crate::util::home_dir() {
            candidates.push(home);
        }
        let own = workspace_key(&self.cwd);
        let claimed = self.windows.claimed_keys();
        let own_id = self.windows.current_id().map(str::to_owned);
        let entries = self.windows.entries();
        candidates.into_iter().find(|path| {
            if !path.is_dir() {
                return false;
            }
            let key = workspace_key(path);
            key != own
                && !claimed.contains(&key)
                && !entries.iter().any(|entry| {
                    Some(entry.id.as_str()) != own_id.as_deref() && entry.workspace == key
                })
        })
    }

    fn launch_window(&mut self, workspace: &Path) -> Result<u32, String> {
        let launcher = self.windows.launcher();
        launcher(Some(workspace))
    }

    /// Open a fresh window in another free workspace, each window its own OS process.
    pub fn new_window(&mut self) {
        if !self.feature_enabled(crate::FeatureFlag::MultiWindow) {
            self.status = StatusMessage::info(crate::i18n::tr("state.window.multi_off"));
            return;
        }
        let Some(workspace) = self.free_workspace_for_new_window() else {
            self.status = StatusMessage::info(crate::i18n::tr("state.window.no_free_workspace"));
            return;
        };
        match self.launch_window(&workspace) {
            Ok(pid) => {
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "state.window.opened",
                    &[
                        (
                            "workspace",
                            crate::i18n::Arg::Str(&workspace.display().to_string()),
                        ),
                        ("pid", crate::i18n::Arg::Str(&pid.to_string())),
                    ],
                ));
            }
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.window.open_failed",
                    &[("err", crate::i18n::Arg::Str(&err.to_string()))],
                ));
            }
        }
    }

    /// Hand this window's workspace to a new window process and close this one.
    pub fn move_workspace_to_new_window(&mut self) {
        if !self.feature_enabled(crate::FeatureFlag::MultiWindow) {
            self.status = StatusMessage::info(crate::i18n::tr("state.window.multi_off"));
            return;
        }
        let workspace = self.cwd.clone();
        self.windows.release_workspace();
        match self.launch_window(&workspace) {
            Ok(pid) => {
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "state.window.moved",
                    &[
                        (
                            "workspace",
                            crate::i18n::Arg::Str(&workspace.display().to_string()),
                        ),
                        ("pid", crate::i18n::Arg::Str(&pid.to_string())),
                    ],
                ));
                self.request_window_command(lumen_input::WindowCommand::Close);
            }
            Err(err) => {
                self.windows.set_workspace(&workspace);
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.window.move_failed",
                    &[("err", crate::i18n::Arg::Str(&err.to_string()))],
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static LAUNCHED: Mutex<Vec<Option<PathBuf>>> = Mutex::new(Vec::new());
    static LAUNCH_OK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

    fn record_launch(workspace: Option<&Path>) -> Result<u32, String> {
        if !LAUNCH_OK.load(Ordering::Relaxed) {
            return Err("spawn refused".into());
        }
        if let Ok(mut log) = LAUNCHED.lock() {
            log.push(workspace.map(Path::to_path_buf));
        }
        Ok(4242)
    }

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(tag: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "lumen-windows-{tag}-{}-{}",
                std::process::id(),
                WINDOW_SEQUENCE.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = std::fs::remove_dir_all(&path);
            let _ = std::fs::create_dir_all(&path);
            Self(std::fs::canonicalize(&path).unwrap_or(path))
        }

        fn dir(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            let _ = std::fs::create_dir_all(&path);
            path
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn state(data: &Path, workspace: &Path) -> State {
        let mut state = State::new_with_data_dir(data.to_path_buf());
        state.set_workspace(workspace);
        state
    }

    #[test]
    fn two_windows_register_own_workspaces_and_prune_on_drop() {
        let scratch = Scratch::new("register");
        let data = scratch.dir("data");
        let first_ws = scratch.dir("one");
        let second_ws = scratch.dir("two");
        let first = state(&data, &first_ws);
        let second = state(&data, &second_ws);
        assert!(first.current_window_id().is_some());
        assert_ne!(first.current_window_id(), second.current_window_id());
        let live = live_windows(&data);
        assert_eq!(live.len(), 2);
        let keys: HashSet<String> = live.iter().map(|entry| entry.workspace.clone()).collect();
        assert!(keys.contains(&workspace_key(&first_ws)));
        assert!(keys.contains(&workspace_key(&second_ws)));
        assert_eq!(
            workspace_owner(&data, &first_ws).map(|entry| entry.id),
            first.current_window_id()
        );
        drop(first);
        let after = live_windows(&data);
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].id, second.current_window_id().unwrap_or_default());
        drop(second);
        assert!(live_windows(&data).is_empty());
    }

    #[test]
    fn second_window_cannot_switch_into_an_owned_workspace_and_focuses_owner() {
        let scratch = Scratch::new("ownership");
        let data = scratch.dir("data");
        let first_ws = scratch.dir("one");
        let second_ws = scratch.dir("two");
        let mut first = state(&data, &first_ws);
        let mut second = state(&data, &second_ws);
        second.set_workspace(&first_ws);
        assert_eq!(workspace_key(&second.cwd), workspace_key(&second_ws));
        let request = read_registry(&data).focus_request;
        assert_eq!(
            request.as_ref().map(|request| request.target.as_str()),
            first.current_window_id().as_deref()
        );
        first.store.clock.freeze();
        first.store.clock.advance(WINDOW_POLL_INTERVAL);
        assert!(first.windows_tick());
        assert_eq!(
            first.take_window_command(),
            Some(lumen_input::WindowCommand::Raise)
        );
        assert!(read_registry(&data).focus_request.is_none());
        // Releasing the first window frees the workspace for the second.
        drop(first);
        second.set_workspace(&first_ws);
        assert_eq!(workspace_key(&second.cwd), workspace_key(&first_ws));
    }

    #[test]
    fn workspace_list_marks_workspaces_owned_by_another_window() {
        let scratch = Scratch::new("claimed");
        let data = scratch.dir("data");
        let first_ws = scratch.dir("one");
        let second_ws = scratch.dir("two");
        let _first = state(&data, &first_ws);
        let second = state(&data, &second_ws);
        let claimed = second.windows.claimed_keys();
        assert!(claimed.contains(&workspace_key(&first_ws)));
        assert!(!claimed.contains(&workspace_key(&second_ws)));
    }

    #[test]
    fn startup_requests_are_taken_once_by_their_pid() {
        let scratch = Scratch::new("startup");
        let data = scratch.dir("data");
        let workspace = scratch.dir("ws");
        let requests = vec![CliRequest::OpenWorkspace {
            path: workspace.to_string_lossy().into_owned(),
        }];
        write_startup_requests(&data, &requests).expect("write startup");
        let path = startup_path(&data, std::process::id());
        assert!(path.is_file());
        let taken = take_startup_requests(&data, std::process::id());
        assert_eq!(taken, requests);
        assert!(!path.exists());
        assert!(take_startup_requests(&data, std::process::id()).is_empty());
    }

    #[test]
    fn new_window_launches_in_a_free_workspace_and_notice_reports_failure() {
        let scratch = Scratch::new("launch");
        let data = scratch.dir("data");
        let first = scratch.dir("one");
        let sibling = scratch.dir("two");
        let mut state = state(&data, &sibling.join(".."));
        state.set_workspace(&first);
        state.windows.set_launcher(record_launch);
        if let Ok(mut log) = LAUNCHED.lock() {
            log.clear();
        }
        LAUNCH_OK.store(true, Ordering::Relaxed);
        state.recent_workspaces = vec![sibling.to_string_lossy().into_owned()];
        state.new_window();
        let launched = LAUNCHED.lock().map(|log| log.clone()).unwrap_or_default();
        assert_eq!(launched, vec![Some(sibling.clone())]);
        LAUNCH_OK.store(false, Ordering::Relaxed);
        state.new_window();
        assert!(state.status.text().contains("Could not open a new window"));
        LAUNCH_OK.store(true, Ordering::Relaxed);
    }

    #[test]
    fn moving_the_workspace_hands_ownership_over_and_closes_this_window() {
        let scratch = Scratch::new("move");
        let data = scratch.dir("data");
        let first = scratch.dir("one");
        let mut state = state(&data, &first);
        state.windows.set_launcher(record_launch);
        if let Ok(mut log) = LAUNCHED.lock() {
            log.clear();
        }
        state.move_workspace_to_new_window();
        let launched = LAUNCHED.lock().map(|log| log.clone()).unwrap_or_default();
        assert_eq!(launched, vec![Some(first.clone())]);
        assert!(
            state
                .windows
                .handle
                .as_ref()
                .is_some_and(|handle| handle.workspace().is_empty())
        );
        assert_eq!(
            state.take_window_command(),
            Some(lumen_input::WindowCommand::Close)
        );
        // The released workspace is immediately free for the moved window.
        assert!(workspace_owner(&data, &first).is_none());
    }

    #[test]
    fn restore_lists_every_open_window_workspace_once() {
        let scratch = Scratch::new("restore");
        let data = scratch.dir("data");
        let first_ws = scratch.dir("one");
        let second_ws = scratch.dir("two");
        let first = state(&data, &first_ws);
        let second = state(&data, &second_ws);
        drop(first);
        drop(second);
        let restored = take_restore_workspaces(&data);
        assert_eq!(restored.len(), 2);
        assert!(restored.contains(&PathBuf::from(workspace_key(&first_ws))));
        assert!(restored.contains(&PathBuf::from(workspace_key(&second_ws))));
        assert!(take_restore_workspaces(&data).is_empty());
    }

    #[test]
    fn startup_workspace_request_opens_in_the_new_state() {
        let scratch = Scratch::new("startup-state");
        let data = scratch.dir("data");
        let workspace = scratch.dir("target");
        let requests = vec![CliRequest::OpenWorkspace {
            path: workspace.to_string_lossy().into_owned(),
        }];
        write_startup_requests(&data, &requests).expect("write startup");
        let state = State::new_with_data_dir(data.clone());
        assert_eq!(workspace_key(&state.cwd), workspace_key(&workspace));
        assert_eq!(
            workspace_owner(&data, &workspace).map(|entry| entry.id),
            state.current_window_id()
        );
    }

    #[test]
    fn menu_keymap_and_palette_expose_new_window_and_window_list() {
        let scratch = Scratch::new("menu");
        let data = scratch.dir("data");
        let first_ws = scratch.dir("alpha");
        let second_ws = scratch.dir("beta");
        let mut first = state(&data, &first_ws);
        let second = state(&data, &second_ws);
        // Keymap + palette entries.
        assert!(
            !first.shortcut_label("window.new").is_empty(),
            "window.new needs a shortcut label"
        );
        let palette_ids: Vec<&str> = first
            .filtered_palette_commands()
            .into_iter()
            .map(|command| command.id)
            .collect();
        assert!(palette_ids.contains(&"window_new"));
        assert!(palette_ids.contains(&"window_move_workspace"));
        // File > New Window and Window > Open Windows list both live windows.
        let file = first.app_menu_items(crate::AppMenuId::File);
        let new_window = file.iter().find(|item| item.label == "New Window");
        assert!(new_window.is_some(), "File menu has New Window");
        let window_menu = first.app_menu_items(crate::AppMenuId::Window);
        let open_index = window_menu
            .iter()
            .position(|item| item.label == "Open Windows")
            .expect("Window menu has Open Windows");
        let open = &window_menu[open_index];
        assert!(open.submenu);
        assert_eq!(open.children.len(), 2);
        let current = first.current_window_id().unwrap_or_default();
        let other_index = open
            .children
            .iter()
            .position(|child| child.enabled && !child.label.contains("(Current Window)"))
            .expect("the other window row");
        assert!(
            open.children
                .iter()
                .any(|child| child.label.contains("(Current Window)")
                    && !child.enabled
                    && child.label.starts_with("alpha"))
        );
        assert!(open.children[other_index].label.starts_with("beta"));
        assert!(second.current_window_id().is_some());
        // Activating the other window's row writes a focus request aimed at it.
        first.toggle_app_menu_title(crate::AppMenuId::Window);
        first.app_menu_open_submenu(open_index);
        first.app_menu_click(&[open_index, other_index]);
        let request = read_registry(&data).focus_request;
        assert_eq!(
            request.as_ref().map(|request| request.from.as_str()),
            Some(current.as_str())
        );
        assert_eq!(
            request.as_ref().map(|request| request.target.as_str()),
            second.current_window_id().as_deref()
        );
    }

    #[test]
    fn focus_request_to_a_closed_window_reports_an_error() {
        let scratch = Scratch::new("missing");
        let data = scratch.dir("data");
        let first = scratch.dir("one");
        let _state = state(&data, &first);
        assert!(request_focus(&data, "w-gone", "test").is_err());
    }

    #[test]
    fn window_list_uses_unique_ids_and_owner_labels() {
        let scratch = Scratch::new("labels");
        let data = scratch.dir("data");
        let first_ws = scratch.dir("alpha");
        let second_ws = scratch.dir("beta");
        let first = state(&data, &first_ws);
        let second = state(&data, &second_ws);
        let entries = second.window_entries();
        let labels: Vec<String> = entries.iter().map(WindowEntry::label).collect();
        assert!(labels.contains(&"alpha".to_owned()));
        assert!(labels.contains(&"beta".to_owned()));
        assert_ne!(first.current_window_id(), second.current_window_id());
    }
}
