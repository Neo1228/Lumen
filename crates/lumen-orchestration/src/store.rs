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

use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::model::{Event, OrchestrationConfig, Run, RunMeta, RunState, apply_event};

const LOCK_TIMEOUT: Duration = Duration::from_secs(3);
const STALE_LOCK_AGE: Duration = Duration::from_secs(30);
const MAX_EVENT_BYTES: u64 = 8 * 1024 * 1024;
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
    pub fn run_dir(&self, run_id: &str) -> Result<PathBuf, String> {
        validate_run_id(run_id)?;
        Ok(self.runs_dir().join(run_id))
    }

    /// Path of the run's JSONL event log.
    pub fn events_path(&self, run_id: &str) -> Result<PathBuf, String> {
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
    pub fn with_lock<T>(&self, work: impl FnOnce(&Self) -> Result<T, String>) -> Result<T, String> {
        fs::create_dir_all(&self.root)
            .map_err(|err| format!("cannot create {}: {err}", self.root.display()))?;
        let lock_path = self.lock_path();
        let deadline = Instant::now() + LOCK_TIMEOUT;
        let _guard = loop {
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&lock_path)
            {
                Ok(mut file) => {
                    let _ = writeln!(file, "{}", std::process::id());
                    break LockGuard {
                        path: lock_path.clone(),
                    };
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                    let stale = fs::metadata(&lock_path)
                        .and_then(|meta| meta.modified())
                        .ok()
                        .and_then(|modified| modified.elapsed().ok())
                        .is_some_and(|age| age > STALE_LOCK_AGE);
                    if stale {
                        let _ = fs::remove_file(&lock_path);
                        continue;
                    }
                    if Instant::now() >= deadline {
                        return Err(format!(
                            "orchestration store is locked: {}",
                            lock_path.display()
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(err) => {
                    return Err(format!("cannot lock {}: {err}", lock_path.display()));
                }
            }
        };
        work(self)
    }

    /// Append one event record to a run log. Callers wrap this in [`Store::with_lock`] when
    /// read-modify-write consistency matters.
    pub fn append_event(&self, run_id: &str, event: &Event) -> Result<(), String> {
        let dir = self.run_dir(run_id)?;
        fs::create_dir_all(&dir)
            .map_err(|err| format!("cannot create {}: {err}", dir.display()))?;
        let path = dir.join("events.jsonl");
        let mut line = serde_json::to_string(event)
            .map_err(|err| format!("cannot encode orchestration event: {err}"))?;
        line.push('\n');
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(&path)
            .map_err(|err| format!("cannot open {}: {err}", path.display()))?;
        // A crash can leave half a line; the next record must not be glued onto it.
        if ends_mid_line(&mut file) {
            line.insert(0, '\n');
        }
        file.write_all(line.as_bytes())
            .map_err(|err| format!("cannot write {}: {err}", path.display()))?;
        let _ = file.sync_data();
        Ok(())
    }

    /// Create a run by appending its RunCreated record.
    pub fn create_run(&self, meta: &RunMeta) -> Result<Run, String> {
        self.with_lock(|store| {
            let mut run = Run::new(meta.clone());
            store.append_event(&meta.id, &Event::RunCreated { meta: meta.clone() })?;
            run.updated_at = meta.created_at;
            Ok(run)
        })
    }

    /// Replay a run's JSONL log. A partial trailing line is ignored.
    pub fn load_run(&self, run_id: &str) -> Result<Run, String> {
        validate_run_id(run_id)?;
        let path = self.events_path(run_id)?;
        let meta =
            fs::metadata(&path).map_err(|err| format!("no orchestration run '{run_id}': {err}"))?;
        if meta.len() > MAX_EVENT_BYTES {
            return Err(format!("run '{run_id}' log is too large"));
        }
        let bytes =
            fs::read(&path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
        let text = String::from_utf8_lossy(&bytes);
        let complete = text.rsplit_once('\n').map_or("", |(head, _tail)| head);
        let mut run = Run::new(RunMeta {
            id: run_id.to_owned(),
            goal: String::new(),
            repo: None,
            base_branch: None,
            workspace: String::new(),
            created_at: 0,
            depth: 0,
            config: OrchestrationConfig::default(),
        });
        let mut seen_created = false;
        for line in complete.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Ok(event) = serde_json::from_str::<Event>(line) else {
                continue;
            };
            if matches!(event, Event::RunCreated { .. }) {
                seen_created = true;
            }
            apply_event(&mut run, event);
        }
        if !seen_created {
            // A run with no valid RunCreated record is an empty, unusable log.
            return Err(format!("run '{run_id}' has no readable header record"));
        }
        Ok(run)
    }

    /// Run ids present in the store, newest first.
    pub fn list_run_ids(&self) -> Result<Vec<String>, String> {
        let dir = self.runs_dir();
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(format!("cannot read {}: {err}", dir.display())),
        };
        let mut ids: Vec<(u64, String)> = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if validate_run_id(&name).is_err() || !entry.path().join("events.jsonl").is_file() {
                continue;
            }
            let created = self.load_run(&name).map_or(0, |run| run.meta.created_at);
            ids.push((created, name));
        }
        ids.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        Ok(ids.into_iter().map(|(_, id)| id).collect())
    }

    /// The newest run id, if any.
    pub fn latest_run_id(&self) -> Result<Option<String>, String> {
        Ok(self.list_run_ids()?.into_iter().next())
    }

    /// Summary rows for every stored run, newest first.
    pub fn list_runs(&self) -> Result<Vec<RunSummary>, String> {
        let mut out = Vec::new();
        for id in self.list_run_ids()? {
            let Ok(run) = self.load_run(&id) else {
                continue;
            };
            out.push(summarize(&run));
        }
        Ok(out)
    }

    /// Load settings from `config.json`, falling back to defaults.
    pub fn load_config(&self) -> OrchestrationConfig {
        let Ok(text) = fs::read_to_string(self.config_path()) else {
            return OrchestrationConfig::default();
        };
        let mut config: OrchestrationConfig = serde_json::from_str(&text).unwrap_or_default();
        config.sanitize();
        config
    }

    /// Save settings atomically with mode 0600.
    pub fn save_config(&self, config: &OrchestrationConfig) -> Result<(), String> {
        let mut config = config.clone();
        config.sanitize();
        let text = serde_json::to_string_pretty(&config)
            .map_err(|err| format!("cannot encode orchestration config: {err}"))?;
        write_private(&self.config_path(), &text)
    }

    /// Remember the loopback API endpoint and token (mode 0600).
    pub fn write_api_endpoint(&self, endpoint: &ApiEndpoint) -> Result<(), String> {
        let text = serde_json::to_string(endpoint)
            .map_err(|err| format!("cannot encode api endpoint: {err}"))?;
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

fn ends_mid_line(file: &mut fs::File) -> bool {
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
pub fn validate_run_id(run_id: &str) -> Result<(), String> {
    if run_id.is_empty()
        || run_id.len() > 96
        || !run_id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
    {
        return Err(format!("invalid run id '{run_id}'"));
    }
    Ok(())
}

/// Write a private (0600 on Unix) file atomically.
pub fn write_private(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("cannot create {}: {err}", parent.display()))?;
    }
    let tmp = path.with_extension("tmp");
    {
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&tmp)
            .map_err(|err| format!("cannot write {}: {err}", tmp.display()))?;
        file.write_all(text.as_bytes())
            .map_err(|err| format!("cannot write {}: {err}", tmp.display()))?;
        let _ = file.sync_data();
    }
    fs::rename(&tmp, path).map_err(|err| format!("cannot replace {}: {err}", path.display()))
}

struct LockGuard {
    path: PathBuf,
}

impl Drop for LockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}
