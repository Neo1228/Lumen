//! JSONL persistence under `<data>/orchestration/`.
//!
//! Layout:
//! - `config.json`: [`OrchestrationConfig`]
//! - `api.json`: loopback API endpoint + bearer token (mode 0600 while running)
//! - `runs/<run-id>/events.jsonl`: append-only run log (RunCreated, TaskAdded, TaskUpdated, ...)
//! - `.lock`: short-lived cross-process write lock
//!
//! Each line ends with `\n`; a trailing line without a newline (or one that fails to parse) is
//! dropped on replay, so a crash mid-write never corrupts the run. All writes share one lock file
//! per data directory: append + lock is enough for the CLI, the engine and the loopback API.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::error::OrchestrationError;
use crate::model::{Event, OrchestrationConfig, Run, RunMeta, RunState, apply_event};

const LOCK_TIMEOUT: Duration = Duration::from_secs(3);
/// Size a run log is kept under: a write that would pass it compacts the log first.
const MAX_LOG_BYTES: u64 = 8 * 1024 * 1024;
/// Largest log still replayed, so one written before the cap was enforced can be compacted.
const MAX_READ_BYTES: u64 = 8 * MAX_LOG_BYTES;
const MAX_CONFIG_BYTES: u64 = 1024 * 1024;
/// Replayed runs kept so a poll reads only what was appended.
const CACHED_RUNS: usize = 32;
/// Bytes before the read position checked again, to tell an appended log from a rewritten one.
const TAIL_CHECK: usize = 64;

static ID_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Seconds since the Unix epoch.
pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

/// A fresh id with the given prefix: sortable by time and unique within and across processes.
pub fn fresh_id(prefix: &str) -> String {
    let counter = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis());
    format!("{prefix}-{millis:x}-{}-{counter}", std::process::id())
}

/// An unguessable bearer token: 256 bits from the operating system's CSPRNG, hex encoded.
pub fn secure_token() -> String {
    use rand::Rng as _;
    let mut bytes = [0_u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    lumen_common::hash::hex_encode(&bytes)
}

/// Loopback API endpoint written when `lumen orchestrate serve` runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiEndpoint {
    pub url: String,
    pub token: String,
}

/// Summary row for dashboards and `lumen orchestrate list`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSummary {
    pub id: String,
    pub goal: String,
    pub state: RunState,
    pub tasks: usize,
    pub passed: usize,
    pub failed: usize,
    pub active: usize,
    pub created_at: u64,
    pub updated_at: u64,
}

/// File-backed store rooted at `<data>/orchestration`.
#[derive(Clone, Debug)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            root: data_dir.join("orchestration"),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The Lumen data directory above `<data>/orchestration`.
    pub fn data_dir(&self) -> &Path {
        self.root.parent().unwrap_or(&self.root)
    }

    fn runs_dir(&self) -> PathBuf {
        self.root.join("runs")
    }

    /// Directory holding one run's JSONL log.
    pub fn run_dir(&self, run_id: &str) -> Result<PathBuf, OrchestrationError> {
        validate_run_id(run_id)?;
        Ok(self.runs_dir().join(run_id))
    }

    /// Path of the run's JSONL event log.
    pub fn events_path(&self, run_id: &str) -> Result<PathBuf, OrchestrationError> {
        Ok(self.run_dir(run_id)?.join("events.jsonl"))
    }

    fn config_path(&self) -> PathBuf {
        self.root.join("config.json")
    }

    fn api_path(&self) -> PathBuf {
        self.root.join("api.json")
    }

    fn lock_path(&self) -> PathBuf {
        self.root.join(".lock")
    }

    /// Run `work` while holding the store's cross-process write lock.
    pub fn with_lock<T>(
        &self,
        work: impl FnOnce(&Self) -> Result<T, OrchestrationError>,
    ) -> Result<T, OrchestrationError> {
        let lock_path = self.lock_path();
        let _guard = lumen_common::fslock::lock_file(&lock_path, LOCK_TIMEOUT).map_err(|err| {
            if err.kind() == std::io::ErrorKind::WouldBlock {
                OrchestrationError::Busy(lock_path.clone())
            } else {
                OrchestrationError::io(format!("cannot lock {}", lock_path.display()), err)
            }
        })?;
        work(self)
    }

    /// Append one event record to a run log. Callers wrap this in [`Store::with_lock`].
    pub fn append_event(&self, run_id: &str, event: &Event) -> Result<(), OrchestrationError> {
        self.append_events(run_id, std::slice::from_ref(event))
    }

    /// Append records that belong together in one write, compacting the log when it would pass
    /// its cap. Callers wrap this in [`Store::with_lock`].
    pub fn append_events(&self, run_id: &str, events: &[Event]) -> Result<(), OrchestrationError> {
        let dir = self.run_dir(run_id)?;
        fs::create_dir_all(&dir).map_err(|err| {
            OrchestrationError::io(format!("cannot create {}", dir.display()), err)
        })?;
        let path = dir.join("events.jsonl");
        let mut lines = encode(events)?;
        let size = fs::metadata(&path).map_or(0, |meta| meta.len());
        if size + lines.len() as u64 > MAX_LOG_BYTES && size > 0 {
            let compacted = self.compact(run_id)?;
            if compacted + lines.len() as u64 > MAX_LOG_BYTES {
                return Err(OrchestrationError::Full(format!(
                    "run '{run_id}' log is full ({MAX_LOG_BYTES} bytes)"
                )));
            }
        }
        let cannot = |what: &str, err| {
            OrchestrationError::io(format!("cannot {what} {}", path.display()), err)
        };
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(&path)
            .map_err(|err| cannot("open", err))?;
        // A crash can leave half a line; the next record must not be glued onto it.
        if ends_mid_line(&mut file) {
            lines.insert(0, '\n');
        }
        file.write_all(lines.as_bytes())
            .map_err(|err| cannot("write", err))?;
        let _ = file.sync_data();
        Ok(())
    }

    /// Rewrite a run log as its header and one snapshot; returns the new size.
    fn compact(&self, run_id: &str) -> Result<u64, OrchestrationError> {
        let run = self.load_run(run_id)?;
        let text = encode(&[
            Event::RunCreated {
                meta: run.meta.clone(),
            },
            Event::Snapshot { run: Box::new(run) },
        ])?;
        let path = self.events_path(run_id)?;
        lumen_core::fsutil::write_private(&path, &text).map_err(|err| {
            OrchestrationError::io(format!("cannot compact {}", path.display()), err)
        })?;
        Ok(text.len() as u64)
    }

    /// Record a cancellation where running agents look for it, apart from the log: it must work
    /// when the log cannot be written or replayed. `task` of `None` cancels the whole run.
    pub fn mark_cancelled(
        &self,
        run_id: &str,
        task: Option<&str>,
    ) -> Result<(), OrchestrationError> {
        let path = self.cancel_path(run_id, task)?;
        if !path.parent().is_some_and(Path::is_dir) {
            return Ok(());
        }
        lumen_core::fsutil::write_private(&path, b"")
            .map_err(|err| OrchestrationError::io(format!("cannot write {}", path.display()), err))
    }

    /// Forget the cancellation marks a retry of `task` has to get past: the run's and its own.
    pub fn clear_cancelled(&self, run_id: &str, task: &str) -> Result<(), OrchestrationError> {
        for mark in [None, Some(task)] {
            let path = self.cancel_path(run_id, mark)?;
            match fs::remove_file(&path) {
                Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                    let context = format!("cannot remove {}", path.display());
                    return Err(OrchestrationError::io(context, err));
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// True once the run, or this task of it, was cancelled from any process.
    #[must_use]
    pub fn cancel_requested(&self, run_id: &str, task_id: &str) -> bool {
        [None, Some(task_id)].into_iter().any(|task| {
            self.cancel_path(run_id, task)
                .is_ok_and(|path| path.exists())
        })
    }

    fn cancel_path(&self, run_id: &str, task: Option<&str>) -> Result<PathBuf, OrchestrationError> {
        let name = task.map_or_else(
            || "cancel".to_owned(),
            // Task ids are free text: hashed, they are safe file names.
            |task| format!("cancel-{}", lumen_common::hash::sha256_hex(task.as_bytes())),
        );
        Ok(self.run_dir(run_id)?.join(name))
    }

    /// Create a run by appending its RunCreated record.
    pub fn create_run(&self, meta: &RunMeta) -> Result<Run, OrchestrationError> {
        self.with_lock(|store| {
            let mut run = Run::new(meta.clone());
            store.append_event(&meta.id, &Event::RunCreated { meta: meta.clone() })?;
            run.updated_at = meta.created_at;
            Ok(run)
        })
    }

    /// Replay a run's JSONL log. A partial trailing line is ignored.
    pub fn load_run(&self, run_id: &str) -> Result<Run, OrchestrationError> {
        self.inspect_run(run_id, Run::clone)
    }

    /// Read a run without copying it, replaying only what was appended since the last read.
    pub fn inspect_run<T>(
        &self,
        run_id: &str,
        read: impl FnOnce(&Run) -> T,
    ) -> Result<T, OrchestrationError> {
        let path = self.events_path(run_id)?;
        let meta = fs::metadata(&path).map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                OrchestrationError::NotFound(format!("no orchestration run '{run_id}': {err}"))
            } else {
                OrchestrationError::io(format!("cannot read {}", path.display()), err)
            }
        })?;
        if meta.len() > MAX_READ_BYTES {
            return Err(OrchestrationError::Full(format!(
                "run '{run_id}' log is too large"
            )));
        }
        let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
        let stamp = Stamp::of(&meta);
        let cached = cache.remove(&path);
        let replayed = match cached {
            Some(cached) if cached.stamp == stamp => cached,
            cached => cached
                .and_then(|cached| cached.extend(&path, stamp))
                .map_or_else(|| Replay::full(&path, run_id, stamp), Ok)?,
        };
        let result = if replayed.created {
            Ok(read(&replayed.run))
        } else {
            // A run with no valid RunCreated record is an empty, unusable log.
            Err(OrchestrationError::Corrupt(format!(
                "run '{run_id}' has no readable header record"
            )))
        };
        if cache.len() >= CACHED_RUNS
            && let Some(other) = cache.keys().next().cloned()
        {
            cache.remove(&other);
        }
        cache.insert(path, replayed);
        result
    }

    /// Run ids present in the store, newest first.
    pub fn list_run_ids(&self) -> Result<Vec<String>, OrchestrationError> {
        let dir = self.runs_dir();
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => {
                return Err(OrchestrationError::io(
                    format!("cannot read {}", dir.display()),
                    err,
                ));
            }
        };
        let mut ids: Vec<(u64, String)> = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if validate_run_id(&name).is_err() || !entry.path().join("events.jsonl").is_file() {
                continue;
            }
            let created = self
                .inspect_run(&name, |run| run.meta.created_at)
                .unwrap_or(0);
            ids.push((created, name));
        }
        ids.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        Ok(ids.into_iter().map(|(_, id)| id).collect())
    }

    /// The newest run id, if any.
    pub fn latest_run_id(&self) -> Result<Option<String>, OrchestrationError> {
        Ok(self.list_run_ids()?.into_iter().next())
    }

    /// Summary rows for every stored run, newest first.
    pub fn list_runs(&self) -> Result<Vec<RunSummary>, OrchestrationError> {
        let ids = self.list_run_ids()?;
        Ok(ids
            .iter()
            .filter_map(|id| self.inspect_run(id, summarize).ok())
            .collect())
    }

    /// Load settings from `config.json`, falling back to defaults. A damaged file is preserved
    /// before the next save replaces it.
    pub fn load_config(&self) -> OrchestrationConfig {
        let mut config: OrchestrationConfig =
            lumen_core::fsutil::load_store(&self.config_path(), MAX_CONFIG_BYTES, |bytes| {
                serde_json::from_slice(bytes).ok()
            })
            .or_default();
        config.sanitize();
        config
    }

    /// Save settings atomically with mode 0600.
    pub fn save_config(&self, config: &OrchestrationConfig) -> Result<(), OrchestrationError> {
        let mut config = config.clone();
        config.sanitize();
        let text = serde_json::to_string_pretty(&config).map_err(|err| {
            OrchestrationError::Invalid(format!("cannot encode orchestration config: {err}"))
        })?;
        write_private(&self.config_path(), &text)
    }

    /// Remember the loopback API endpoint and token (mode 0600).
    pub fn write_api_endpoint(&self, endpoint: &ApiEndpoint) -> Result<(), OrchestrationError> {
        let text = serde_json::to_string(endpoint).map_err(|err| {
            OrchestrationError::Invalid(format!("cannot encode api endpoint: {err}"))
        })?;
        write_private(&self.api_path(), &text)
    }

    /// Read the running loopback API endpoint, if any.
    pub fn read_api_endpoint(&self) -> Option<ApiEndpoint> {
        let text = fs::read_to_string(self.api_path()).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Remove the endpoint file (called when the server stops).
    pub fn clear_api_endpoint(&self) {
        let _ = fs::remove_file(self.api_path());
    }
}

fn ends_mid_line(file: &mut File) -> bool {
    let mut last = [0_u8];
    file.seek(SeekFrom::End(-1)).is_ok() && file.read_exact(&mut last).is_ok() && last != *b"\n"
}

/// Summary counters of a run.
pub fn summarize(run: &Run) -> RunSummary {
    use crate::model::TaskState;
    let passed = run
        .tasks
        .iter()
        .filter(|task| task.state == TaskState::Passed)
        .count();
    let failed = run
        .tasks
        .iter()
        .filter(|task| task.state == TaskState::Failed)
        .count();
    let active = run
        .tasks
        .iter()
        .filter(|task| task.state.is_active())
        .count();
    RunSummary {
        id: run.meta.id.clone(),
        goal: run.meta.goal.clone(),
        state: run.state,
        tasks: run.tasks.len(),
        passed,
        failed,
        active,
        created_at: run.meta.created_at,
        updated_at: run.updated_at,
    }
}

/// Reject run ids that could escape the runs directory.
pub fn validate_run_id(run_id: &str) -> Result<(), OrchestrationError> {
    if run_id.is_empty()
        || run_id.len() > 96
        || !run_id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
    {
        return Err(OrchestrationError::Invalid(format!(
            "invalid run id '{run_id}'"
        )));
    }
    Ok(())
}

/// Write a private (0600 on Unix) file atomically.
pub fn write_private(path: &Path, text: &str) -> Result<(), OrchestrationError> {
    let cannot = |err| OrchestrationError::io(format!("cannot write {}", path.display()), err);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(cannot)?;
    }
    lumen_core::fsutil::write_private(path, text).map_err(cannot)
}

fn encode(events: &[Event]) -> Result<String, OrchestrationError> {
    let mut lines = String::new();
    for event in events {
        let line = serde_json::to_string(event).map_err(|err| {
            OrchestrationError::Invalid(format!("cannot encode orchestration event: {err}"))
        })?;
        lines.push_str(&line);
        lines.push('\n');
    }
    Ok(lines)
}

/// What tells one version of a log file from another without reading it.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
    /// The file's identity (inode): compaction replaces the file.
    file: u64,
}

impl Stamp {
    fn of(meta: &fs::Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt as _;
        #[cfg(unix)]
        let file = meta.ino();
        #[cfg(not(unix))]
        let file = 0;
        Self {
            len: meta.len(),
            modified: meta.modified().ok(),
            file,
        }
    }
}

/// A replayed log and how far into it the replay got.
struct Replay {
    stamp: Stamp,
    /// End of the last complete line applied.
    offset: u64,
    tail: Vec<u8>,
    created: bool,
    run: Run,
}

static CACHE: LazyLock<Mutex<HashMap<PathBuf, Replay>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

impl Replay {
    fn full(path: &Path, run_id: &str, stamp: Stamp) -> Result<Self, OrchestrationError> {
        let bytes = fs::read(path).map_err(|err| {
            OrchestrationError::io(format!("cannot read {}", path.display()), err)
        })?;
        let mut replay = Self {
            stamp,
            offset: 0,
            tail: Vec::new(),
            created: false,
            run: Run::new(RunMeta {
                id: run_id.to_owned(),
                goal: String::new(),
                repo: None,
                base_branch: None,
                workspace: String::new(),
                created_at: 0,
                depth: 0,
                config: OrchestrationConfig::default(),
            }),
        };
        replay.apply(&bytes);
        Ok(replay)
    }

    /// Apply what was appended. `None` when the file was rewritten and needs a full replay.
    fn extend(mut self, path: &Path, stamp: Stamp) -> Option<Self> {
        if stamp.file != self.stamp.file || stamp.len < self.offset || stamp.len == self.stamp.len {
            return None;
        }
        let mut file = File::open(path).ok()?;
        file.seek(SeekFrom::Start(self.offset - self.tail.len() as u64))
            .ok()?;
        let mut bytes = Vec::new();
        file.take(MAX_READ_BYTES).read_to_end(&mut bytes).ok()?;
        if !bytes.starts_with(&self.tail) {
            return None;
        }
        let known = self.tail.len();
        self.apply(&bytes[known..]);
        self.stamp = stamp;
        Some(self)
    }

    /// Apply the complete lines of `bytes`, which start at `offset`.
    fn apply(&mut self, bytes: &[u8]) {
        let complete = bytes
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(0, |end| end + 1);
        for line in bytes[..complete].split(|byte| *byte == b'\n') {
            let Ok(event) = serde_json::from_slice::<Event>(line) else {
                continue;
            };
            if matches!(event, Event::RunCreated { .. }) {
                self.created = true;
            }
            apply_event(&mut self.run, event);
        }
        self.offset += complete as u64;
        let mut seen = std::mem::take(&mut self.tail);
        seen.extend_from_slice(&bytes[..complete]);
        self.tail = seen.split_off(seen.len().saturating_sub(TAIL_CHECK));
    }
}
