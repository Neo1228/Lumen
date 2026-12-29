//! What a recorded turn leaves behind: the evidence ledger and the restore points.
//!
//! [`ProviderRegistry::send_recorded`](crate::ProviderRegistry::send_recorded) writes both for
//! hosts that have no desktop app watching the turn (bots, orchestration workers, headless
//! runs). A ledger is `<data dir>/evidence/<session>.jsonl`, the same files and record shapes
//! the app's Evidence page reads. A restore point is `<data dir>/restore/<session>/<when>/` with
//! the bytes each changed file had before the turn.
//!
//! Free text is redacted by the host's redactor ([`set_ledger_redactor`]); without one it is not
//! written at all.

use std::cell::Cell;
use std::io::{Read as _, Seek as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::types::{FileChange, FileContent};

/// Largest one ledger grows before its oldest records are dropped.
const LEDGER_MAX_BYTES: u64 = 8 * 1024 * 1024;
/// Most restore points kept per session.
const RESTORE_POINTS: usize = 20;
/// How long a restore point is kept.
const RESTORE_MAX_AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// Most bytes all restore points together hold; the oldest go first.
const RESTORE_MAX_BYTES: u64 = 512 * 1024 * 1024;
const LEDGER_LOCK_TIMEOUT: Duration = Duration::from_secs(5);
/// What stands for text that may not be written.
const HIDDEN: &str = "[hidden]";

static REDACTOR: OnceLock<fn(&str) -> String> = OnceLock::new();

/// Install the function that strips secrets and home paths from text before it is recorded.
/// The first one installed stays.
pub fn set_ledger_redactor(redact: fn(&str) -> String) {
    let _ = REDACTOR.set(redact);
}

thread_local! {
    static ANSWERED_BY: Cell<Option<&'static str>> = const { Cell::new(None) };
}

/// Say who is answering the approval request being asked on this thread (`chat`, `phone`,
/// `timeout`, ...). An approval hook calls it before it returns, and the ledger row of that
/// answer keeps it.
pub fn answered_by(who: &'static str) {
    ANSWERED_BY.set(Some(who));
}

pub(crate) fn take_answered_by() -> Option<&'static str> {
    ANSWERED_BY.take()
}

/// Redacted and bounded text for a record.
pub(crate) fn clean(text: &str, limit: usize) -> String {
    match REDACTOR.get() {
        Some(redact) => crate::head_tail(&redact(text), limit),
        None if text.is_empty() => String::new(),
        None => HIDDEN.to_owned(),
    }
}

/// How one turn is recorded. The default records nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recording {
    /// Lumen's data folder; `None` records nothing.
    pub data_dir: Option<PathBuf>,
    /// The ledger the records go to: a chat, bot conversation or run name.
    pub session: String,
    /// Keep what the changed files held before, so the turn can be undone.
    pub restore_point: bool,
}

/// One file a recorded turn changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnFile {
    pub change: FileChange,
    /// Found by comparing the folder before and after the turn: the file changed while the turn
    /// ran, but no tool reported writing it, so another program may have. Never restored.
    pub during_turn: bool,
}

/// What a recorded turn did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnRecord {
    pub files: Vec<TurnFile>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_input_tokens: u64,
    /// Prompt tokens written to the provider cache (included in `input_tokens`).
    pub cache_write_tokens: u64,
    pub cost_usd: f64,
    /// Pass to [`restore_turn`]; `None` when the turn changed nothing or none was asked for.
    pub restore_point: Option<PathBuf>,
}

fn file_name(session: &str) -> String {
    session
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
                ch
            } else {
                '_'
            }
        })
        .collect()
}

/// Where the ledger of `session` is stored.
#[must_use]
pub fn ledger_path(data_dir: &Path, session: &str) -> PathBuf {
    data_dir
        .join("evidence")
        .join(format!("{}.jsonl", file_name(session)))
}

/// The user turned the evidence ledger off in Settings.
pub(crate) fn ledger_off(data_dir: &Path) -> bool {
    std::fs::read_to_string(data_dir.join("pane_prefs.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|prefs| prefs.get("evidence_ledger").and_then(Value::as_bool))
        == Some(false)
}

fn private_options() -> std::fs::OpenOptions {
    #[cfg_attr(not(unix), allow(unused_mut, reason = "mode is set only on Unix"))]
    let mut options = std::fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options
}

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    private_options()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)?
        .write_all(bytes)
}

/// The lock every writer of the ledger at `path` holds while it appends or trims; the same file
/// as `lumen_orchestration::ledger::lock_path`.
fn ledger_lock(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".lock");
    path.with_file_name(".locks").join(name)
}

/// Append whole record lines (each ending in a newline, already redacted) to the ledger at
/// `path`, readable only by the user. A full ledger keeps its newest three quarters.
///
/// Writers in this and other processes take turns through a lock file, and a trimmed ledger
/// replaces the full one by rename, so a reader sees one or the other and no append is lost.
///
/// # Errors
/// The ledger or its folder cannot be written, or another writer held it too long.
pub fn append_ledger(path: &Path, lines: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let _lock = lumen_common::fslock::lock_file(&ledger_lock(path), LEDGER_LOCK_TIMEOUT)?;
    let len = std::fs::metadata(path).map_or(0, |meta| meta.len());
    if len.saturating_add(lines.len() as u64) > LEDGER_MAX_BYTES && len > 0 {
        // Where the rename is refused (another program holds the file open on Windows) the
        // ledger stays long until the next record: better than losing one.
        let _ = trim_ledger(path);
    }
    let mut file = private_options()
        .create(true)
        .read(true)
        .append(true)
        .open(path)?;
    // A crash or a full disk can leave half a line; the next record must not be glued to it.
    if ends_mid_line(&mut file)? {
        file.write_all(b"\n")?;
    }
    file.write_all(lines.as_bytes())
}

fn ends_mid_line(file: &mut std::fs::File) -> std::io::Result<bool> {
    if file.metadata()?.len() == 0 {
        return Ok(false);
    }
    file.seek(std::io::SeekFrom::End(-1))?;
    let mut last = [0_u8; 1];
    file.read_exact(&mut last)?;
    Ok(last[0] != b'\n')
}

fn trim_ledger(path: &Path) -> std::io::Result<()> {
    let bytes = std::fs::read(path)?;
    let from = bytes
        .len()
        .saturating_sub(LEDGER_MAX_BYTES as usize / 4 * 3);
    let start = bytes[from..]
        .iter()
        .position(|byte| *byte == b'\n')
        .map_or(bytes.len(), |at| from + at + 1);
    replace_private(path, &bytes[start..])
}

/// Swap `bytes` in for the file at `path`: written beside it, then renamed over it, which is
/// atomic on POSIX and replaces the target on Windows.
fn replace_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(
        ".{}-{}.tmp",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    let next = path.with_file_name(name);
    let written = private_options()
        .write(true)
        .create_new(true)
        .open(&next)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&next, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&next);
    }
    written
}

/// Seconds since 1970.
pub(crate) fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Append one record, stamped now. A ledger that cannot be written never fails a turn.
pub(crate) fn append_record(path: &Path, mut record: Value) {
    if let Some(object) = record.as_object_mut() {
        object.insert("ts".to_owned(), json!(now_secs()));
    }
    let _ = append_ledger(path, &format!("{record}\n"));
}

/// Keep the bytes `files` (absolute path, change) held before the turn. Returns the folder of
/// the restore point, after dropping the oldest ones of the session.
pub(crate) fn save_restore_point(
    data_dir: &Path,
    session: &str,
    files: &[(PathBuf, TurnFile)],
) -> std::io::Result<PathBuf> {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let dir = data_dir.join("restore").join(file_name(session));
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let point = dir.join(format!(
        "{nanos:024}-{:06}",
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(&point)?;
    let mut entries = Vec::with_capacity(files.len());
    for (index, (path, file)) in files.iter().enumerate() {
        let before = match &file.change.before {
            FileContent::Absent => "absent".to_owned(),
            FileContent::Unknown => "unknown".to_owned(),
            FileContent::Bytes(bytes) => {
                let blob = format!("{index}.before");
                write_private(&point.join(&blob), bytes)?;
                blob
            }
        };
        let after = match &file.change.after {
            FileContent::Absent => "absent".to_owned(),
            FileContent::Unknown => "unknown".to_owned(),
            FileContent::Bytes(bytes) => lumen_common::hash::sha256_hex(bytes),
        };
        entries.push(json!({
            "path": path,
            "during_turn": file.during_turn,
            "before": before,
            "after": after,
            "executable": file.change.executable,
        }));
    }
    write_private(
        &point.join("manifest.json"),
        json!({ "files": entries }).to_string().as_bytes(),
    )?;
    let mut points: Vec<PathBuf> = std::fs::read_dir(&dir)?
        .flatten()
        .map(|entry| entry.path())
        .collect();
    points.sort();
    let surplus = points.len().saturating_sub(RESTORE_POINTS);
    for old in points.into_iter().take(surplus) {
        let _ = std::fs::remove_dir_all(old);
    }
    prune_restore_points(data_dir);
    Ok(point)
}

/// The folder name of the restore points of `session`, under `<data dir>/restore`.
#[must_use]
pub fn restore_dir_name(session: &str) -> String {
    file_name(session)
}

/// Remove every restore point of the sessions whose folder name `matches`: the session they
/// belong to is gone, and they hold the bytes of its files.
pub fn purge_restore_points(data_dir: &Path, matches: impl Fn(&str) -> bool) {
    let Ok(sessions) = std::fs::read_dir(data_dir.join("restore")) else {
        return;
    };
    for session in sessions.flatten() {
        if session.file_name().to_str().is_some_and(&matches) {
            let _ = std::fs::remove_dir_all(session.path());
        }
    }
}

/// Retention: drop restore points older than 30 days, then the oldest ones while all together
/// hold more than 512 MiB.
pub fn prune_restore_points(data_dir: &Path) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    prune_restore_to(
        data_dir,
        now.saturating_sub(RESTORE_MAX_AGE).as_nanos(),
        RESTORE_MAX_BYTES,
    );
}

/// [`prune_restore_points`] dropping points taken before `oldest` (nanoseconds since 1970).
fn prune_restore_to(data_dir: &Path, oldest: u128, max_bytes: u64) {
    let Ok(sessions) = std::fs::read_dir(data_dir.join("restore")) else {
        return;
    };
    // Point folders are named after the time they were taken, so their names sort by age.
    let mut points: Vec<(u128, u64, PathBuf)> = Vec::new();
    for session in sessions.flatten() {
        let Ok(taken) = std::fs::read_dir(session.path()) else {
            continue;
        };
        for point in taken.flatten() {
            let name = point.file_name();
            let Some(at) = name
                .to_str()
                .and_then(|name| name.split('-').next())
                .and_then(|nanos| nanos.parse::<u128>().ok())
            else {
                continue;
            };
            let bytes = std::fs::read_dir(point.path())
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|file| file.metadata().ok())
                .map(|meta| meta.len())
                .sum();
            points.push((at, bytes, point.path()));
        }
    }
    points.sort();
    let mut total: u64 = points.iter().map(|point| point.1).sum();
    for (at, bytes, path) in points {
        if at >= oldest && total <= max_bytes {
            break;
        }
        if std::fs::remove_dir_all(&path).is_ok() {
            total = total.saturating_sub(bytes);
        }
        // Only when this was the session's last one.
        if let Some(session) = path.parent() {
            let _ = std::fs::remove_dir(session);
        }
    }
}

/// What [`restore_turn`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RestoreOutcome {
    /// Files put back to what they held before the turn.
    pub restored: Vec<PathBuf>,
    /// Files left alone: changed by something else during or after the turn, or their earlier
    /// bytes were not kept.
    pub skipped: Vec<PathBuf>,
}

/// Put back the files of one restore point. A file only goes back when a tool of the turn wrote
/// it and it still holds what that tool left.
///
/// # Errors
/// The restore point cannot be read, or a file cannot be written.
pub fn restore_turn(point: &Path) -> Result<RestoreOutcome, String> {
    let manifest: Value = std::fs::read(point.join("manifest.json"))
        .map_err(|err| err.to_string())
        .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|err| err.to_string()))?;
    let mut outcome = RestoreOutcome::default();
    for entry in manifest
        .get("files")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let text = |key: &str| entry.get(key).and_then(Value::as_str).unwrap_or_default();
        let path = PathBuf::from(text("path"));
        let during_turn = entry.get("during_turn").and_then(Value::as_bool) != Some(false);
        let linked = std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_symlink());
        let as_left = match (std::fs::read(&path), text("after")) {
            (Err(err), "absent") => err.kind() == std::io::ErrorKind::NotFound,
            (Ok(bytes), hash) => lumen_common::hash::sha256_hex(&bytes) == hash,
            (Err(_), _) => false,
        };
        let before = text("before");
        if during_turn || linked || !as_left || before == "unknown" || before.is_empty() {
            outcome.skipped.push(path);
            continue;
        }
        let written = if before == "absent" {
            std::fs::remove_file(&path)
        } else {
            std::fs::read(point.join(before)).and_then(|bytes| {
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(&path, bytes)?;
                #[cfg(unix)]
                if entry.get("executable").and_then(Value::as_bool) == Some(true) {
                    use std::os::unix::fs::PermissionsExt as _;
                    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
                }
                Ok(())
            })
        };
        written.map_err(|err| format!("{}: {err}", path.display()))?;
        outcome.restored.push(path);
    }
    Ok(outcome)
}

#[cfg(test)]
#[path = "record_tests.rs"]
mod tests;
