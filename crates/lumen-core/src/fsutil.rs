//! Small filesystem helpers shared by the JSON-backed stores.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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

/// How long a lock file may exist before it is treated as abandoned, even when
/// its owner pid cannot be checked.
const LOCK_STALE_AFTER: Duration = Duration::from_secs(15);
/// A lock whose owner is gone is only reclaimed after this grace period, so a
/// freshly created lock is never judged on a half-written pid.
const LOCK_PID_CHECK_AFTER: Duration = Duration::from_millis(250);
const LOCK_POLL: Duration = Duration::from_millis(5);

/// Advisory cross-process lock backed by an exclusively created file.
///
/// Holders write `<pid>:<seq>:<nanos>` into the file. Waiters poll until the
/// file is gone. A lock is stale when it is older than `LOCK_STALE_AFTER`, or
/// when it is older than `LOCK_PID_CHECK_AFTER` and its owner pid no longer
/// exists (Unix only; elsewhere age is the only signal). A stale lock is
/// claimed by renaming it to a unique name first, so only one waiter wins the
/// takeover. The lock file is removed on drop only when it still carries this
/// holder's token.
#[derive(Debug)]
pub struct FileLock {
    path: PathBuf,
    token: String,
}

static LOCK_SEQUENCE: AtomicU64 = AtomicU64::new(0);

impl FileLock {
    /// Wait up to `timeout` for the lock. `None` means the timeout elapsed.
    pub fn acquire(path: &Path, timeout: Duration) -> Option<Self> {
        // `Instant + Duration` panics on overflow; an unbounded wait saturates instead.
        let deadline = Instant::now()
            .checked_add(timeout)
            .unwrap_or_else(|| Instant::now() + Duration::from_secs(60 * 60 * 24 * 365));
        let token = format!(
            "{}:{}:{}",
            std::process::id(),
            LOCK_SEQUENCE.fetch_add(1, Ordering::Relaxed),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        );
        loop {
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
            {
                Ok(mut file) => {
                    let _ = file.write_all(token.as_bytes());
                    return Some(Self {
                        path: path.to_path_buf(),
                        token,
                    });
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                    if Self::reclaim_if_stale(path) {
                        continue;
                    }
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    // The parent directory is missing: nothing can contend for it.
                    if let Some(parent) = path.parent()
                        && std::fs::create_dir_all(parent).is_ok()
                    {
                        continue;
                    }
                    return None;
                }
                Err(_) => return None,
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(LOCK_POLL);
        }
    }

    /// True when the caller should retry creating the lock immediately.
    fn reclaim_if_stale(path: &Path) -> bool {
        let Ok(meta) = std::fs::metadata(path) else {
            // Released between the failed create and now.
            return true;
        };
        let age = meta
            .modified()
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .unwrap_or_default();
        let owner = std::fs::read_to_string(path).unwrap_or_default();
        let owner_pid = owner
            .split(':')
            .next()
            .and_then(|pid| pid.parse::<u32>().ok());
        let stale = age >= LOCK_STALE_AFTER
            || (age >= LOCK_PID_CHECK_AFTER
                && owner_pid.is_some_and(|pid| pid != std::process::id() && !pid_alive(pid)));
        if !stale {
            return false;
        }
        let claimed = path.with_file_name(format!(
            ".lock-stale-{}-{}",
            std::process::id(),
            LOCK_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        if std::fs::rename(path, &claimed).is_err() {
            return true;
        }
        // The claimed file must be the lock we judged; if a live holder slipped in between
        // the check and the rename, give it back instead of discarding it.
        let claimed_owner = std::fs::read_to_string(&claimed).unwrap_or_default();
        if claimed_owner != owner && std::fs::hard_link(&claimed, path).is_ok() {
            let _ = std::fs::remove_file(&claimed);
            return false;
        }
        let _ = std::fs::remove_file(&claimed);
        true
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        if std::fs::read_to_string(&self.path).is_ok_and(|owner| owner == self.token) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(unix)]
fn pid_alive(pid: u32) -> bool {
    if pid == 0 || i32::try_from(pid).is_err() {
        return false;
    }
    std::process::Command::new("kill")
        .arg("-0")
        .arg(pid.to_string())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(not(unix))]
fn pid_alive(_pid: u32) -> bool {
    true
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
        assert!(!path.exists());
        assert!(FileLock::acquire(&path, Duration::from_millis(50)).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lock_of_dead_owner_is_reclaimed() {
        let dir = temp("dead");
        let path = dir.join("x.lock");
        // pid u32::MAX never exists; backdate so the grace period has passed.
        std::fs::write(&path, "4294967295:0:0").unwrap();
        let old = SystemTime::now() - Duration::from_secs(2);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(old)
            .unwrap();
        let lock = FileLock::acquire(&path, Duration::from_secs(2));
        if cfg!(unix) {
            assert!(lock.is_some(), "lock of a dead pid must be reclaimed");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lock_older_than_stale_limit_is_reclaimed() {
        let dir = temp("old");
        let path = dir.join("x.lock");
        std::fs::write(&path, format!("{}:0:0", std::process::id() + 1)).unwrap();
        let old = SystemTime::now() - LOCK_STALE_AFTER - Duration::from_secs(1);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(old)
            .unwrap();
        assert!(FileLock::acquire(&path, Duration::from_secs(2)).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lock_serializes_threads() {
        let dir = temp("threads");
        let path = dir.join("x.lock");
        let counter = dir.join("n");
        std::fs::write(&counter, "0").unwrap();
        std::thread::scope(|scope| {
            for _ in 0..6 {
                let (path, counter) = (&path, &counter);
                scope.spawn(move || {
                    for _ in 0..20 {
                        let _guard = FileLock::acquire(path, Duration::from_secs(10));
                        let n: u32 = std::fs::read_to_string(counter).unwrap().parse().unwrap();
                        std::fs::write(counter, (n + 1).to_string()).unwrap();
                    }
                });
            }
        });
        assert_eq!(std::fs::read_to_string(&counter).unwrap(), "120");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_copy_is_kept_once() {
        let dir = std::env::temp_dir().join(format!("lumen-fsutil-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let store = dir.join("store.json");
        let _ = std::fs::write(&store, "{broken");
        preserve_corrupt(&store);
        let _ = std::fs::write(&store, "{broken again");
        preserve_corrupt(&store);
        let kept = std::fs::read_to_string(corrupt_copy_path(&store)).unwrap_or_default();
        assert_eq!(kept, "{broken");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn acquire_with_an_unbounded_timeout_does_not_overflow() {
        let dir = temp("unbounded");
        let lock = FileLock::acquire(&dir.join("x.lock"), Duration::MAX);
        assert!(lock.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
