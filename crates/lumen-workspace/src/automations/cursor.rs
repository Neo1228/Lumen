//! Persisted scheduling state shared by every Lumen process that uses the same data directory.
//!
//! * `automations.cursor.json`: per automation, the scheduled instant (unix seconds) up to which runs have
//!   been dispatched. Missed-run catch-up counts from here, so a restart does not forget what ran, and a
//!   second window sees the first window's runs.
//! * `automations.leases/<id>`: a run in progress. Starting a run takes the lease (`create_new`, atomic);
//!   a second start while it is live fails, in this process or another. Finishing releases it; a lease
//!   older than [`LEASE_TTL_SECS`] (crash, killed precheck) is stale and taken over.
//!
//! Both are inert for a store without a data directory (in-memory tests).

use crate::error::WorkspaceError;
use lumen_core::fsutil::{FileLock, write_atomic, write_private};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

const CURSOR_FILE: &str = "automations.cursor.json";
const LEASE_DIR: &str = "automations.leases";
/// Longest a run may hold its lease: well past the 5 s precheck bound.
pub(crate) const LEASE_TTL_SECS: u64 = 120;
const MAX_CURSOR_BYTES: u64 = 256 * 1024;
const LOCK_WAIT: Duration = Duration::from_secs(2);

type Cursors = BTreeMap<String, u64>;

fn usable(data_dir: &Path) -> bool {
    !data_dir.as_os_str().is_empty()
}

fn read_cursors(data_dir: &Path) -> Cursors {
    let Ok(file) = fs::File::open(data_dir.join(CURSOR_FILE)) else {
        return Cursors::new();
    };
    let mut text = String::new();
    if file
        .take(MAX_CURSOR_BYTES)
        .read_to_string(&mut text)
        .is_err()
    {
        return Cursors::new();
    }
    serde_json::from_str(&text).unwrap_or_default()
}

/// The scheduled instant up to which `id` has been dispatched.
pub(crate) fn cursor(data_dir: &Path, id: &str) -> Option<u64> {
    if !usable(data_dir) {
        return None;
    }
    read_cursors(data_dir).get(id).copied()
}

/// Every cursor, read once.
pub(crate) fn cursors(data_dir: &Path) -> Cursors {
    if usable(data_dir) {
        read_cursors(data_dir)
    } else {
        Cursors::new()
    }
}

fn update(data_dir: &Path, change: impl FnOnce(&mut Cursors)) -> Result<(), WorkspaceError> {
    if !usable(data_dir) {
        return Ok(());
    }
    fs::create_dir_all(data_dir)
        .map_err(|err| format!("failed to create {}: {err}", data_dir.display()))?;
    let lock = FileLock::acquire(&data_dir.join(format!("{CURSOR_FILE}.lock")), LOCK_WAIT)
        .ok_or("another Lumen process holds the automation cursor lock")?;
    let mut all = read_cursors(data_dir);
    change(&mut all);
    let body = serde_json::to_string_pretty(&all)
        .map_err(|err| format!("failed to serialize automation cursors: {err}"))?;
    let path = data_dir.join(CURSOR_FILE);
    let result = write_private(&path, body)
        .map_err(|err| format!("failed to write {}: {err}", path.display()));
    drop(lock);
    Ok(result?)
}

/// Record that runs scheduled up to `unix` are dispatched (never moves backwards by itself: a larger
/// stored value wins unless `force` is set, e.g. when arming after a clock jump).
pub(crate) fn set_cursor(
    data_dir: &Path,
    id: &str,
    unix: u64,
    force: bool,
) -> Result<(), WorkspaceError> {
    update(data_dir, |all| {
        let slot = all.entry(id.to_string()).or_insert(unix);
        if force || unix > *slot {
            *slot = unix;
        }
    })
}

pub(crate) fn forget_cursor(data_dir: &Path, id: &str) -> Result<(), WorkspaceError> {
    update(data_dir, |all| {
        all.remove(id);
    })
}

fn lease_path(data_dir: &Path, id: &str) -> PathBuf {
    // Ids are slugs, but a hand-edited store may hold anything: keep the file name inert.
    let safe: String = id
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    data_dir.join(LEASE_DIR).join(safe)
}

fn lease_started(path: &Path) -> Option<u64> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// Is a run of `id` in progress (a lease younger than the TTL)?
pub(crate) fn lease_live(data_dir: &Path, id: &str, now: u64) -> bool {
    if !usable(data_dir) {
        return false;
    }
    let path = lease_path(data_dir, id);
    // An unreadable or garbled lease is treated as stale: it must not block the automation forever.
    lease_started(&path).is_some_and(|started| now.saturating_sub(started) < LEASE_TTL_SECS)
}

/// Take the lease for `id`, or say that it is held. The check and the write happen under a file lock,
/// so two racing starters (threads or windows) cannot both see "free" and cannot steal a fresh lease
/// while taking over a stale one.
pub(crate) fn take_lease(data_dir: &Path, id: &str, now: u64) -> Result<(), WorkspaceError> {
    if !usable(data_dir) {
        return Ok(());
    }
    let path = lease_path(data_dir, id);
    let parent = path
        .parent()
        .ok_or_else(|| format!("bad lease path {}", path.display()))?;
    fs::create_dir_all(parent)
        .map_err(|err| format!("failed to create {}: {err}", parent.display()))?;
    let lock = FileLock::acquire(&path.with_extension("lock"), LOCK_WAIT)
        .ok_or_else(|| format!("automation {id}: another Lumen process holds its lease lock"))?;
    let result = if lease_live(data_dir, id, now) {
        Err(format!(
            "automation {id} is already running (started by another run or window)"
        ))
    } else {
        write_atomic(&path, now.to_string())
            .map_err(|err| format!("failed to write {}: {err}", path.display()))
    };
    drop(lock);
    Ok(result?)
}

pub(crate) fn release_lease(data_dir: &Path, id: &str) {
    if usable(data_dir) {
        let _ = fs::remove_file(lease_path(data_dir, id));
    }
}
