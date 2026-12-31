//! Durable terminal layout/scrollback snapshots for restore after restart.
//!
//! Snapshots live in `$data_dir/terminals.json`. Restore never fakes a live
//! PTY: a snapshot stays `"daemon"` only when its Unix socket still accepts a
//! connection; everything else becomes `"restored-stopped"` with no PID.

mod ansi;
#[cfg(unix)]
#[cfg(test)]
mod tests;

pub use ansi::strip_ansi;

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(unix)]
use std::sync::mpsc;
#[cfg(unix)]
use std::time::Duration;

const TERMINALS_FILE: &str = "terminals.json";
const MAX_SNAPSHOTS: usize = 8;
const MAX_REMOTE_SESSIONS: usize = 32;
const MAX_SCROLLBACK_LINES: usize = 500;
const MAX_LINE_CHARS: usize = 400;
const MAX_STORE_BYTES: u64 = 8 * 1024 * 1024;
/// A daemon socket that does not answer within this is treated as unreachable,
/// so one wedged daemon cannot stall startup restore.
#[cfg(unix)]
const DAEMON_PROBE_TIMEOUT: Duration = Duration::from_millis(500);

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TerminalSnapshot {
    pub tab_id: String,
    pub cwd: String,
    pub rows: u16,
    pub cols: u16,
    pub scrollback: Vec<String>,
    pub cursor: (u16, u16),
    pub source: String,
    pub pid: Option<u32>,
    pub daemon_socket: String,
    pub updated_unix: u64,
    /// Set when the terminal ran on another machine, so it is never restarted as a local shell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<RemoteTerminal>,
    /// The agent CLI the tab ran, so a stopped screen can offer to resume it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<RestoredAgent>,
}

/// Which agent a saved terminal ran.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RestoredAgent {
    /// Catalog id of the CLI.
    pub id: String,
    /// The CLI's own conversation id, when it reported one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// Status-row key of the run that ended with the app.
    pub pane_key: String,
}

/// The SSH host a terminal ran on. Only identifies a saved host; no command is stored, so a
/// restart builds it from the current settings.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemoteTerminal {
    pub host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub jump_host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    /// The session on the host that keeps the shell alive between connections.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TerminalStore {
    pub snapshots: Vec<TerminalSnapshot>,
    /// Daemon session key to the host it runs on, for tabs rejoined after a restart.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub remote_sessions: BTreeMap<String, RemoteTerminal>,
}

/// Record (or clear) the host behind the daemon session `key`.
pub fn set_remote_session(store: &mut TerminalStore, key: &str, remote: Option<&RemoteTerminal>) {
    match remote {
        Some(remote) => {
            store.remote_sessions.insert(key.to_owned(), remote.clone());
            while store.remote_sessions.len() > MAX_REMOTE_SESSIONS {
                let Some(oldest) = store
                    .remote_sessions
                    .keys()
                    .find(|other| other.as_str() != key)
                    .cloned()
                else {
                    break;
                };
                store.remote_sessions.remove(&oldest);
            }
        }
        None => {
            store.remote_sessions.remove(key);
        }
    }
}

/// Path of the persisted terminal snapshot store.
pub fn store_path(data_dir: &Path) -> PathBuf {
    data_dir.join(TERMINALS_FILE)
}

/// Load terminal snapshots. Missing or corrupt JSON yields an empty store; an
/// unparsable file is first copied to `terminals.json.corrupt` so the next save
/// does not silently destroy it.
pub fn load(data_dir: &Path) -> TerminalStore {
    let path = store_path(data_dir);
    let Ok(file) = fs::File::open(&path) else {
        return TerminalStore::default();
    };
    let mut bytes = Vec::new();
    if file
        .take(MAX_STORE_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.len() as u64 > MAX_STORE_BYTES
    {
        return TerminalStore::default();
    }
    let Ok(text) = String::from_utf8(bytes) else {
        lumen_core::fsutil::preserve_corrupt(&path);
        return TerminalStore::default();
    };
    let Ok(mut store) = serde_json::from_str::<TerminalStore>(&text) else {
        lumen_core::fsutil::preserve_corrupt(&path);
        return TerminalStore::default();
    };
    normalize_store(&mut store);
    store
}

/// Create the temp file readable by the owner only: scrollback may hold secrets,
/// so it must never exist with the default umask, not even briefly.
fn create_private(path: &Path) -> std::io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

/// Persist snapshots atomically as pretty-printed JSON.
///
/// Caps applied to the persisted copy: newest 8 snapshots, last 500 scrollback
/// lines per snapshot (oldest lines dropped), and 400 chars per line.
pub fn save(store: &TerminalStore, data_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(data_dir)
        .map_err(|err| format!("failed to create {}: {err}", data_dir.display()))?;
    let mut normalized = store.clone();
    normalize_store(&mut normalized);
    let mut body = serde_json::to_string_pretty(&normalized)
        .map_err(|err| format!("failed to serialize terminals: {err}"))?;
    body.push('\n');
    let path = store_path(data_dir);
    let sequence = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
    let tmp = data_dir.join(format!(
        ".{TERMINALS_FILE}.tmp-{}-{sequence}",
        std::process::id()
    ));
    let write_result = create_private(&tmp).and_then(|mut file| {
        file.write_all(body.as_bytes())?;
        file.sync_all()
    });
    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp);
        return Err(format!("failed to write {}: {err}", tmp.display()));
    }
    if let Err(err) = fs::rename(&tmp, &path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("failed to replace {}: {err}", path.display()));
    }
    Ok(())
}

/// What [`upsert_live`] records about one running terminal tab.
#[derive(Clone, Copy, Debug)]
pub struct LiveTerminal<'a> {
    pub tab_id: &'a str,
    pub cwd: &'a str,
    pub rows: u16,
    pub cols: u16,
    /// Visible and scrollback lines, oldest first; sanitized before they are stored.
    pub lines: &'a [String],
    /// Cursor `(row, column)`.
    pub cursor: (u16, u16),
    pub pid: Option<u32>,
    pub now_unix: u64,
    /// The host the terminal runs on, `None` for a local one.
    pub remote: Option<&'a RemoteTerminal>,
    pub agent: Option<&'a RestoredAgent>,
}

/// Record or refresh a live terminal snapshot for `live.tab_id`.
pub fn upsert_live(store: &mut TerminalStore, live: LiveTerminal<'_>) {
    let snapshot = TerminalSnapshot {
        tab_id: live.tab_id.to_string(),
        cwd: live.cwd.to_string(),
        rows: live.rows,
        cols: live.cols,
        scrollback: sanitize_lines(live.lines),
        cursor: live.cursor,
        source: "live".to_string(),
        pid: live.pid,
        daemon_socket: String::new(),
        updated_unix: live.now_unix,
        remote: live.remote.cloned(),
        agent: live.agent.cloned(),
    };
    store
        .snapshots
        .retain(|existing| existing.tab_id != snapshot.tab_id);
    store.snapshots.push(snapshot);
    cap_snapshots(&mut store.snapshots);
}

/// Record that the live terminal `tab_id` is held by the terminal daemon behind `socket`, so a
/// restart attaches to it instead of showing a stopped screen (or clear it with `""`). Does
/// nothing when `tab_id` has no snapshot.
pub fn set_daemon_socket(store: &mut TerminalStore, tab_id: &str, socket: &str) {
    if let Some(snapshot) = store
        .snapshots
        .iter_mut()
        .find(|snapshot| snapshot.tab_id == tab_id)
    {
        snapshot.daemon_socket = socket.to_owned();
    }
}

/// Mark a snapshot as stopped after restore. Scrollback, cursor and cwd stay.
pub fn mark_restored_stopped(snapshot: &mut TerminalSnapshot) {
    snapshot.source = "restored-stopped".to_string();
    snapshot.pid = None;
    snapshot.daemon_socket.clear();
}

/// Load snapshots and resolve honest restore state.
///
/// Only a non-empty daemon socket that accepts a connection stays `"daemon"`.
/// All other snapshots become `"restored-stopped"`. The cleaned store is saved
/// back on a best-effort basis; with nothing to restore nothing is written, so a data folder
/// that went meanwhile is not made again.
pub fn restore_all(data_dir: &Path) -> Vec<TerminalSnapshot> {
    let mut store = load(data_dir);
    for snapshot in &mut store.snapshots {
        if !snapshot.daemon_socket.trim().is_empty()
            && daemon_reachable(data_dir, &snapshot.daemon_socket)
        {
            snapshot.source = "daemon".to_string();
        } else {
            mark_restored_stopped(snapshot);
        }
    }
    if !store.snapshots.is_empty() {
        let _ = save(&store, data_dir);
    }
    store.snapshots
}

/// Sanitize scrollback lines: strip ANSI/CR noise, cap each line to 400 chars,
/// and keep only the newest 500 non-dropped lines (oldest dropped).
pub fn sanitize_lines(lines: &[String]) -> Vec<String> {
    let start = lines.len().saturating_sub(MAX_SCROLLBACK_LINES);
    lines
        .get(start..)
        .unwrap_or(&[])
        .iter()
        .map(|line| lumen_core::textutil::head(&strip_ansi(line), MAX_LINE_CHARS).to_owned())
        .collect()
}

/// Run `probe` on a helper thread and give up after `timeout` (the thread is
/// left to finish on its own). `None` means the probe did not answer in time.
#[cfg(unix)]
fn within<T: Send + 'static>(
    timeout: Duration,
    probe: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (sender, receiver) = mpsc::channel();
    std::thread::Builder::new()
        .name("lumen-daemon-probe".into())
        .spawn(move || {
            let _ = sender.send(probe());
        })
        .ok()?;
    receiver.recv_timeout(timeout).ok()
}

/// Whether a daemon still accepts connections on `socket`. A blocking Unix
/// `connect` waits forever on a full accept backlog, hence the bounded probe.
fn daemon_reachable(data_dir: &Path, socket: &str) -> bool {
    if socket.trim().is_empty() {
        return false;
    }
    #[cfg(unix)]
    {
        if !socket_is_trusted(data_dir, Path::new(socket)) {
            return false;
        }
        let socket = socket.to_owned();
        within(DAEMON_PROBE_TIMEOUT, move || {
            std::os::unix::net::UnixStream::connect(socket).is_ok()
        })
        .unwrap_or(false)
    }
    #[cfg(windows)]
    {
        Path::new(socket) == crate::daemon::socket_path(data_dir)
            && crate::daemon::running(data_dir)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = data_dir;
        false
    }
}

/// A daemon socket is a filesystem capability: anyone who can create the path can answer it.
/// Trust it only when it is a real socket, owned by the same user as the private data directory,
/// and not writable by group/other (on Linux a socket's write bit is what allows a connect).
#[cfg(unix)]
pub(crate) fn socket_is_trusted(data_dir: &Path, socket: &Path) -> bool {
    use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};

    let (Ok(dir), Ok(meta)) = (fs::metadata(data_dir), fs::symlink_metadata(socket)) else {
        return false;
    };
    meta.file_type().is_socket()
        && meta.uid() == dir.uid()
        && meta.permissions().mode() & 0o022 == 0
}

fn normalize_store(store: &mut TerminalStore) {
    for snapshot in &mut store.snapshots {
        snapshot.scrollback = sanitize_lines(&snapshot.scrollback);
    }
    let old = std::mem::take(&mut store.snapshots);
    let mut positions: HashMap<String, usize> = HashMap::new();
    let mut deduped: Vec<TerminalSnapshot> = Vec::with_capacity(old.len());
    for snapshot in old {
        if snapshot.tab_id.trim().is_empty() {
            continue;
        }
        match positions.get(&snapshot.tab_id).copied() {
            Some(index) => {
                if let Some(slot) = deduped.get_mut(index)
                    && snapshot.updated_unix >= slot.updated_unix
                {
                    *slot = snapshot;
                }
            }
            None => {
                positions.insert(snapshot.tab_id.clone(), deduped.len());
                deduped.push(snapshot);
            }
        }
    }
    store.snapshots = deduped;
    cap_snapshots(&mut store.snapshots);
}

fn cap_snapshots(snapshots: &mut Vec<TerminalSnapshot>) {
    snapshots.sort_by_key(|snapshot| snapshot.updated_unix);
    if snapshots.len() > MAX_SNAPSHOTS {
        let overflow = snapshots.len() - MAX_SNAPSHOTS;
        snapshots.drain(..overflow);
    }
}
