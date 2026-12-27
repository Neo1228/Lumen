//! Small filesystem helpers shared by the JSON-backed stores.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// Path of the copy kept for an unreadable store (`automations.json` -> `automations.json.corrupt`).
pub fn corrupt_copy_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".corrupt");
    path.with_file_name(name)
}

/// Keep an unreadable store aside before an empty default overwrites it on the
/// next save. The first copy wins, so repeated loads never churn the backup.
pub fn preserve_corrupt(path: &Path) {
    let copy = corrupt_copy_path(path);
    if !copy.exists() {
        let _ = std::fs::copy(path, copy);
    }
}

/// What a store file held. A damaged file never reads like a missing one: the next save would
/// overwrite it.
#[derive(Debug, PartialEq, Eq)]
pub enum Loaded<T> {
    Missing,
    Ok(T),
    /// Unreadable, over the size cap or not parsable. A copy was kept beside the file
    /// (see [`corrupt_copy_path`]).
    Corrupt,
}

impl<T: Default> Loaded<T> {
    /// The stored value, or the empty one when there is none to use.
    #[must_use]
    pub fn or_default(self) -> T {
        match self {
            Self::Ok(value) => value,
            Self::Missing | Self::Corrupt => T::default(),
        }
    }
}

/// Read the store at `path`, at most `cap` bytes, through `parse`; a damaged file is preserved.
pub fn load_store<T>(path: &Path, cap: u64, parse: impl FnOnce(&[u8]) -> Option<T>) -> Loaded<T> {
    use std::io::Read as _;
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Loaded::Missing,
        Err(_) => {
            preserve_corrupt(path);
            return Loaded::Corrupt;
        }
    };
    let mut bytes = Vec::new();
    let read = file.take(cap.saturating_add(1)).read_to_end(&mut bytes);
    let value = (read.is_ok() && bytes.len() as u64 <= cap)
        .then(|| parse(&bytes))
        .flatten();
    if let Some(value) = value {
        Loaded::Ok(value)
    } else {
        preserve_corrupt(path);
        Loaded::Corrupt
    }
}

/// Unique sibling temp path so concurrent writers never share a temp file.
fn unique_tmp_path(target: &Path) -> PathBuf {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(format!(
        ".tmp-{}-{}",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    target.with_file_name(name)
}

/// Write `contents` to a unique sibling temp file, flush it to disk, rename it over `target`
/// and flush the directory entry, so a crash leaves either the old or the new file and never a
/// torn one. An existing target keeps its permission bits (a script stays executable); a new
/// file gets the default mode. For files other users must not read, use [`write_private`].
///
/// The temp file is removed when any step fails.
pub fn write_atomic(target: &Path, contents: impl AsRef<[u8]>) -> std::io::Result<()> {
    write_durably(target, contents.as_ref(), false)
}

/// Whether the file at `path` can be run as a program; always false where files carry no mode.
#[must_use]
pub fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::metadata(path)
            .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        false
    }
}

/// Let whoever may read the file at `path` also run it; does nothing where files carry no mode.
pub fn set_executable(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mut permissions = std::fs::metadata(path)?.permissions();
        let mode = permissions.mode();
        permissions.set_mode(mode | ((mode & 0o444) >> 2));
        std::fs::set_permissions(path, permissions)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

/// [`write_atomic`] for application data (sessions, tokens, state): the file is owner-only
/// (`0600` on Unix) from the moment it exists, never briefly world-readable.
pub fn write_private(target: &Path, contents: impl AsRef<[u8]>) -> std::io::Result<()> {
    write_durably(target, contents.as_ref(), true)
}

/// [`write_private`] for content produced piece by piece: `fill` writes into the temp file (wrap
/// it in a `BufWriter`), so a large store never has to exist in memory as one string. Same
/// guarantees as [`write_private`]; when `fill` fails the temp file is removed and `target` is
/// untouched.
pub fn write_private_with(
    target: &Path,
    fill: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    write_durably_with(target, true, fill)
}

fn write_durably(target: &Path, contents: &[u8], private: bool) -> std::io::Result<()> {
    write_durably_with(target, private, |file| file.write_all(contents))
}

fn write_durably_with(
    target: &Path,
    private: bool,
    fill: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let tmp = unique_tmp_path(target);
    let result = (|| {
        let mut file = create_tmp(&tmp, private)?;
        fill(&mut file)?;
        if !private && let Ok(meta) = std::fs::metadata(target) {
            // Best effort: keep the mode of the file being replaced.
            let _ = file.set_permissions(meta.permissions());
        }
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, target)?;
        sync_parent(target);
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

#[cfg(unix)]
fn create_tmp(path: &Path, private: bool) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    if private {
        options.mode(0o600);
    }
    options.open(path)
}

#[cfg(not(unix))]
fn create_tmp(path: &Path, _private: bool) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
}

/// Flush the directory entry of a renamed file (Unix; elsewhere the rename is already durable
/// enough and a directory cannot be opened).
fn sync_parent(target: &Path) {
    #[cfg(unix)]
    if let Some(parent) = target.parent()
        && let Ok(dir) = std::fs::File::open(if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        })
    {
        let _ = dir.sync_all();
    }
    #[cfg(not(unix))]
    let _ = target;
}

/// Create `dir` (and its parents) owner-only (`0700` on Unix) and tighten an existing one that
/// is open to group or others. For directories the application owns, such as its data dir.
pub fn ensure_private_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        let meta = std::fs::metadata(dir)?;
        if meta.permissions().mode() & 0o077 != 0 {
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }
    #[cfg(not(unix))]
    std::fs::create_dir_all(dir)
}

/// Exclusive cross-process lock: an OS file lock on `path`. The operating system releases it when
/// the holder drops it, exits or crashes, so no holder is ever judged stale and none can be
/// robbed. The file itself stays: removing it would let two holders lock two files of one name.
#[derive(Debug)]
pub struct FileLock {
    _file: std::fs::File,
}

impl FileLock {
    /// Wait up to `timeout` for the lock. `None` means the timeout elapsed or the file cannot be
    /// opened.
    pub fn acquire(path: &Path, timeout: Duration) -> Option<Self> {
        lumen_common::fslock::lock_file(path, timeout)
            .ok()
            .map(|file| Self { _file: file })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> crate::testutil::TestDir {
        crate::testutil::TestDir::with_prefix("lumen-fsutil", tag)
    }

    #[cfg(unix)]
    fn mode_of(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[cfg(unix)]
    #[test]
    fn private_files_and_dirs_are_owner_only() {
        let root = temp("private");
        let dir = root.join("data/nested");
        ensure_private_dir(&dir).unwrap();
        assert_eq!(mode_of(&dir), 0o700);
        assert_eq!(mode_of(&root.join("data")), 0o700);
        let file = dir.join("sessions.json");
        write_private(&file, "{}").unwrap();
        assert_eq!(mode_of(&file), 0o600);
        // Replacing keeps it private, and no temp file is left behind.
        write_private(&file, "{\"a\":1}").unwrap();
        assert_eq!(mode_of(&file), 0o600);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        // An existing open directory is tightened.
        let loose = root.join("loose");
        std::fs::create_dir(&loose).unwrap();
        std::fs::set_permissions(&loose, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        ensure_private_dir(&loose).unwrap();
        assert_eq!(mode_of(&loose), 0o700);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn write_atomic_keeps_the_mode_of_the_file_it_replaces() {
        let dir = temp("mode");
        let script = dir.join("run.sh");
        std::fs::write(&script, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        write_atomic(&script, "#!/bin/sh\necho hi\n").unwrap();
        assert_eq!(mode_of(&script), 0o755);
        // A new file is an ordinary one, not owner-only.
        let fresh = dir.join("notes.txt");
        write_atomic(&fresh, "x").unwrap();
        assert_ne!(
            mode_of(&fresh) & 0o044,
            0,
            "readable by the group/others as usual"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_write_leaves_the_old_file_and_no_temp_file() {
        let dir = temp("atomic");
        let target = dir.join("store.json");
        write_atomic(&target, "old").unwrap();
        // The target is a directory now: the rename fails after the temp file was written.
        let blocked = dir.join("blocked");
        std::fs::create_dir(&blocked).unwrap();
        assert!(write_atomic(&blocked, "new").is_err());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "old");
        let names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(
            names.iter().all(|name| !name.contains(".tmp-")),
            "{names:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lock_is_exclusive_and_released_on_drop() {
        let dir = temp("excl");
        let path = dir.join("x.lock");
        let first = FileLock::acquire(&path, Duration::from_millis(50));
        assert!(first.is_some());
        assert!(FileLock::acquire(&path, Duration::from_millis(40)).is_none());
        drop(first);
        assert!(FileLock::acquire(&path, Duration::from_millis(50)).is_some());
    }

    #[test]
    fn a_leftover_file_is_free_and_a_held_lock_is_never_taken_over_however_old() {
        use std::time::{Duration, SystemTime};
        let dir = temp("old");
        let path = dir.join("x.lock");
        std::fs::write(&path, "4294967295:0:0").unwrap();
        let held = FileLock::acquire(&path, Duration::from_millis(50)).expect("nobody holds it");
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(3600))
            .unwrap();
        assert!(FileLock::acquire(&path, Duration::from_millis(40)).is_none());
        drop(held);
    }

    #[test]
    fn a_damaged_store_is_kept_aside_and_is_not_a_missing_one() {
        let dir = temp("loaded");
        let path = dir.join("store.json");
        let parse = |bytes: &[u8]| std::str::from_utf8(bytes).ok()?.parse::<u32>().ok();
        assert_eq!(load_store(&path, 16, parse), Loaded::Missing);
        std::fs::write(&path, "7").unwrap();
        assert_eq!(load_store(&path, 16, parse), Loaded::Ok(7));
        std::fs::write(&path, "seven").unwrap();
        assert_eq!(load_store(&path, 16, parse), Loaded::Corrupt);
        assert_eq!(
            std::fs::read_to_string(corrupt_copy_path(&path)).unwrap(),
            "seven"
        );
        std::fs::write(&path, "1".repeat(32)).unwrap();
        assert_eq!(load_store(&path, 16, parse), Loaded::Corrupt);
    }
}
