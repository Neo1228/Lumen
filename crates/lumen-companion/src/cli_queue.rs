//! File-backed queue connecting scriptable CLI calls to a running desktop app.
//!
//! Requests are stored as a JSON array in `<data_dir>/cli-queue.json`. Writers take a
//! lock file around a read-modify-write that replaces the file by rename; consumers take the
//! same lock and atomically claim the file with a rename before reading.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use lumen_core::fsutil::{FileLock, ensure_private_dir, write_private};

const MAX_QUEUED: usize = 32;
/// A queue file larger than this is treated as corrupt rather than read into memory.
const MAX_QUEUE_BYTES: u64 = 4 * 1024 * 1024;
const QUEUE_FILE: &str = "cli-queue.json";
const LOCK_FILE: &str = "cli-queue.lock";
const LOCK_TIMEOUT: Duration = Duration::from_secs(2);

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CliRequest {
    /// Record what a workspace is doing: the comment and status its cards show.
    SetCheckpoint {
        workspace: String,
        #[serde(default)]
        comment: Option<String>,
        #[serde(default)]
        status: Option<String>,
    },
    OpenFile {
        path: String,
    },
    SendPrompt {
        text: String,
        #[serde(default)]
        workspace: Option<String>,
        #[serde(default)]
        session: Option<String>,
    },
    OpenSession {
        id: String,
    },
    /// A prompt from a paired phone. It never moves the desktop: the turn runs in the
    /// session's own workspace (or `workspace` for a new session) without switching to it or
    /// selecting the session. The desktop reports the outcome under `request` in
    /// `companion-state.json`.
    RemotePrompt {
        request: String,
        text: String,
        /// Empty starts a new session.
        #[serde(default)]
        session: String,
        /// Folder for a new session; empty means the workspace the desktop has open.
        #[serde(default)]
        workspace: String,
    },
    /// Stop the reply running in this session; ignored when another session owns the turn.
    StopTurn {
        session: String,
    },
    OpenWorkspace {
        path: String,
    },
    /// A routed `lumen://` link (share, bot, connector, plugin or settings), already validated
    /// by [`crate::deep_link::parse`].
    OpenLink {
        url: String,
    },
}

pub fn queue_path(data_dir: &Path) -> PathBuf {
    data_dir.join(QUEUE_FILE)
}

fn temp_path(data_dir: &Path, tag: &str) -> PathBuf {
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    data_dir.join(format!("cli-queue.{tag}.{pid}.{counter}.tmp"))
}

/// Read queued requests, skipping entries this build could not parse (such as a
/// newer CLI queueing a request kind the running app does not know yet).
fn read_requests(path: &Path) -> Vec<CliRequest> {
    if std::fs::metadata(path).is_ok_and(|meta| meta.len() > MAX_QUEUE_BYTES) {
        return Vec::new();
    }
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    let Ok(entries) = serde_json::from_slice::<Vec<serde_json::Value>>(&bytes) else {
        return Vec::new();
    };
    entries
        .into_iter()
        .filter_map(|entry| serde_json::from_value::<CliRequest>(entry).ok())
        .collect()
}

fn acquire_lock(data_dir: &Path) -> Result<FileLock, String> {
    let path = data_dir.join(LOCK_FILE);
    FileLock::acquire(&path, LOCK_TIMEOUT)
        .ok_or_else(|| format!("io: timed out waiting for {}", path.display()))
}

/// Enqueue one request, dropping the oldest when over the 32-request cap.
pub fn enqueue(data_dir: &Path, request: CliRequest) -> Result<PathBuf, String> {
    ensure_private_dir(data_dir)
        .map_err(|err| format!("io: could not create {}: {err}", data_dir.display()))?;
    let _lock = acquire_lock(data_dir)?;
    let path = queue_path(data_dir);
    let mut requests = read_requests(&path);
    requests.push(request);
    if requests.len() > MAX_QUEUED {
        let overflow = requests.len() - MAX_QUEUED;
        requests.drain(0..overflow);
    }
    let payload = serde_json::to_vec_pretty(&requests)
        .map_err(|err| format!("serialize: could not encode queue: {err}"))?;
    write_private(&path, &payload)
        .map_err(|err| format!("io: could not replace {}: {err}", path.display()))?;
    Ok(path)
}

/// Atomically claim and drain queued requests. Missing or corrupt files yield empty.
pub fn take_all(data_dir: &Path) -> Vec<CliRequest> {
    let path = queue_path(data_dir);
    if !path.exists() {
        return Vec::new();
    }
    let Ok(_lock) = acquire_lock(data_dir) else {
        return Vec::new();
    };
    if !path.exists() {
        return Vec::new();
    }
    let claimed = temp_path(data_dir, "take");
    if std::fs::rename(&path, &claimed).is_err() {
        return Vec::new();
    }
    let requests = read_requests(&claimed);
    let _ = std::fs::remove_file(&claimed);
    requests
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Result<Self, String> {
            let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "lumen-cli-queue-{tag}-{}-{counter}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
            Ok(Self(path))
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn enqueue_take_roundtrip() -> Result<(), String> {
        let dir = TempDir::new("roundtrip")?;
        let file = enqueue(
            &dir.0,
            CliRequest::OpenFile {
                path: "/tmp/a.rs".into(),
            },
        )?;
        if file != queue_path(&dir.0) {
            return Err("queue path mismatch".into());
        }
        enqueue(
            &dir.0,
            CliRequest::SendPrompt {
                text: "hi".into(),
                workspace: Some("/tmp".into()),
                session: Some("s1".into()),
            },
        )?;
        let taken = take_all(&dir.0);
        if taken.len() != 2 {
            return Err(format!("expected 2 requests, got {}", taken.len()));
        }
        if taken[1]
            != (CliRequest::SendPrompt {
                text: "hi".into(),
                workspace: Some("/tmp".into()),
                session: Some("s1".into()),
            })
        {
            return Err("second request mismatch".into());
        }
        if !take_all(&dir.0).is_empty() {
            return Err("queue not cleared".into());
        }
        Ok(())
    }

    #[test]
    fn enqueue_caps_at_32_dropping_oldest() -> Result<(), String> {
        let dir = TempDir::new("cap")?;
        for index in 0..40 {
            enqueue(
                &dir.0,
                CliRequest::OpenFile {
                    path: format!("/tmp/{index}.rs"),
                },
            )?;
        }
        let taken = take_all(&dir.0);
        if taken.len() != 32 {
            return Err(format!("expected 32, got {}", taken.len()));
        }
        if taken[0]
            != (CliRequest::OpenFile {
                path: "/tmp/8.rs".into(),
            })
        {
            return Err("oldest requests not dropped".into());
        }
        Ok(())
    }

    #[test]
    fn concurrent_enqueue_loses_no_requests() -> Result<(), String> {
        let dir = TempDir::new("concurrent")?;
        let root = &dir.0;
        std::thread::scope(|scope| -> Result<(), String> {
            let handles: Vec<_> = (0..4)
                .map(|thread_index| {
                    scope.spawn(move || -> Result<(), String> {
                        for item in 0..6 {
                            enqueue(
                                root,
                                CliRequest::OpenFile {
                                    path: format!("/tmp/{thread_index}-{item}.rs"),
                                },
                            )?;
                        }
                        Ok(())
                    })
                })
                .collect();
            for handle in handles {
                handle
                    .join()
                    .map_err(|_panic| "thread panicked".to_string())??;
            }
            Ok(())
        })?;
        let taken = take_all(&dir.0);
        if taken.len() != 24 {
            return Err(format!("expected 24 requests, got {}", taken.len()));
        }
        let mut unique: Vec<String> = taken
            .into_iter()
            .map(|request| match request {
                CliRequest::OpenFile { path } => path,
                other => format!("unexpected:{other:?}"),
            })
            .collect();
        unique.sort();
        unique.dedup();
        if unique.len() != 24 {
            return Err("duplicate requests found".into());
        }
        Ok(())
    }
}
