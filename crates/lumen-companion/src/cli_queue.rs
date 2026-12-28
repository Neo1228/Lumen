//! File-backed queue connecting scriptable CLI calls to a running desktop app.
//!
//! Requests are stored as a JSON array in `<data_dir>/cli-queue.json`. Writers take a
//! lock file around a read-modify-write that replaces the file by rename; consumers take the
//! same lock and atomically claim the file with a rename before reading.

use std::path::{Path, PathBuf};
use std::time::Duration;

use lumen_core::fsutil::{FileLock, ensure_private_dir, write_private};

const MAX_QUEUED: usize = 32;
/// A queue file larger than this is treated as corrupt rather than read into memory.
const MAX_QUEUE_BYTES: u64 = 4 * 1024 * 1024;
const QUEUE_FILE: &str = "cli-queue.json";
const LOCK_FILE: &str = "cli-queue.lock";
const LOCK_TIMEOUT: Duration = Duration::from_secs(2);
/// How long a request nobody claimed waits for the process it is meant for. Desktops look
/// every 750 ms.
const UNCLAIMED_SECS: u64 = 3;
/// Set on an entry the first time a consumer leaves it.
const UNTIL: &str = "until";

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

/// The queued entries as written; a missing, oversized or corrupt file has none.
fn read_entries(path: &Path) -> Vec<serde_json::Value> {
    if std::fs::metadata(path).is_ok_and(|meta| meta.len() > MAX_QUEUE_BYTES) {
        return Vec::new();
    }
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// An entry as a request; `None` for one this build cannot parse (such as a newer CLI
/// queueing a kind the running app does not know yet).
fn request_of(entry: &serde_json::Value) -> Option<CliRequest> {
    serde_json::from_value(entry.clone()).ok()
}

fn write_entries(path: &Path, entries: &[serde_json::Value]) -> Result<(), String> {
    let payload = serde_json::to_vec_pretty(entries)
        .map_err(|err| format!("serialize: could not encode queue: {err}"))?;
    write_private(path, &payload)
        .map_err(|err| format!("io: could not replace {}: {err}", path.display()))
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
    let mut entries = read_entries(&path);
    entries.retain(|entry| request_of(entry).is_some());
    entries.push(
        serde_json::to_value(request)
            .map_err(|err| format!("serialize: could not encode queue: {err}"))?,
    );
    if entries.len() > MAX_QUEUED {
        let overflow = entries.len() - MAX_QUEUED;
        entries.drain(0..overflow);
    }
    write_entries(&path, &entries)?;
    Ok(path)
}

/// Claim and drain every queued request; see [`take_where`].
pub fn take_all(data_dir: &Path) -> Vec<CliRequest> {
    take_where(data_dir, |_| true)
}

/// Claim the queued requests `mine` names, each exactly once. The others stay a few seconds
/// for the process they are meant for. Missing or corrupt files yield empty.
pub fn take_where(data_dir: &Path, mine: impl Fn(&CliRequest) -> bool) -> Vec<CliRequest> {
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
    let now = lumen_core::timeutil::now_secs();
    let before = read_entries(&path);
    let mut taken = Vec::new();
    let mut kept = Vec::new();
    for mut entry in before.clone() {
        let Some(request) = request_of(&entry) else {
            continue;
        };
        if mine(&request) {
            taken.push(request);
        } else if let Some(fields) = entry.as_object_mut() {
            let until = fields
                .entry(UNTIL)
                .or_insert_with(|| (now + UNCLAIMED_SECS).into());
            if until.as_u64().is_some_and(|until| until > now) {
                kept.push(entry);
            }
        }
    }
    let written = if kept.is_empty() {
        std::fs::remove_file(&path).is_ok()
    } else {
        kept == before || write_entries(&path, &kept).is_ok()
    };
    // A queue that cannot be rewritten is read again at the next poll: nothing runs twice.
    if written { taken } else { Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir::TestDir as TempDir;

    #[test]
    fn enqueue_take_roundtrip() -> Result<(), String> {
        let dir = TempDir::new("roundtrip")?;
        let file = enqueue(
            &dir,
            CliRequest::OpenFile {
                path: "/tmp/a.rs".into(),
            },
        )?;
        if file != queue_path(&dir) {
            return Err("queue path mismatch".into());
        }
        enqueue(
            &dir,
            CliRequest::SendPrompt {
                text: "hi".into(),
                workspace: Some("/tmp".into()),
                session: Some("s1".into()),
            },
        )?;
        let taken = take_all(&dir);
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
        if !take_all(&dir).is_empty() {
            return Err("queue not cleared".into());
        }
        Ok(())
    }

    #[test]
    fn enqueue_caps_at_32_dropping_oldest() -> Result<(), String> {
        let dir = TempDir::new("cap")?;
        for index in 0..40 {
            enqueue(
                &dir,
                CliRequest::OpenFile {
                    path: format!("/tmp/{index}.rs"),
                },
            )?;
        }
        let taken = take_all(&dir);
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
        let root = &dir;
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
        let taken = take_all(&dir);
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

    #[test]
    fn an_unclaimed_request_waits_briefly_for_its_process() -> Result<(), String> {
        let dir = TempDir::new("unclaimed")?;
        let stop = CliRequest::StopTurn {
            session: "s1".into(),
        };
        enqueue(&dir, stop.clone())?;
        assert!(take_where(&dir, |_| false).is_empty());
        enqueue(&dir, CliRequest::OpenSession { id: "s2".into() })?;
        assert_eq!(
            take_where(&dir, |request| *request == stop),
            std::slice::from_ref(&stop)
        );
        assert_eq!(take_all(&dir).len(), 1);
        // Nobody came for it in time.
        write_entries(
            &queue_path(&dir),
            &[serde_json::json!({"kind": "stop_turn", "session": "s1", "until": 1})],
        )?;
        assert!(take_where(&dir, |_| false).is_empty());
        assert!(!queue_path(&dir).exists());
        Ok(())
    }
}
