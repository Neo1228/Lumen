//! Crash-safe file replacement: unique sibling temp file, fsync, rename, directory fsync.
//! `lumen_core::fsutil` re-exports these for the stores.

use std::collections::BTreeSet;
use std::io::{Read as _, Seek as _, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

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

/// [`write_private`], creating the missing parent folders first.
///
/// # Errors
/// Whatever creating the folders or writing the file reports.
pub fn write_private_with_parents(
    target: &Path,
    contents: impl AsRef<[u8]>,
) -> std::io::Result<()> {
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    write_private(target, contents)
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
    write_steps(target, private, fill).map_err(|failed| failed.error)
}

/// Where a replacement failed, for callers whose error text names the step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Creating the temp file.
    Create,
    /// Filling the temp file.
    Write,
    /// Flushing it to disk.
    Flush,
    /// Renaming it over the target.
    Rename,
}

/// A failed replacement; the temp file is already removed.
#[derive(Debug)]
pub struct StepError {
    /// The step that failed.
    pub step: Step,
    /// The temp file that step worked on.
    pub temp: PathBuf,
    /// The operating system's reason.
    pub error: std::io::Error,
}

/// [`write_atomic`] that also says which step failed.
///
/// # Errors
/// [`StepError`] for the first step that failed; `target` is then untouched.
pub fn write_atomic_steps(target: &Path, contents: &[u8]) -> Result<(), StepError> {
    write_steps(target, false, |file| file.write_all(contents))
}

/// [`write_private`] that also says which step failed.
///
/// # Errors
/// [`StepError`] for the first step that failed; `target` is then untouched.
pub fn write_private_steps(target: &Path, contents: &[u8]) -> Result<(), StepError> {
    write_steps(target, true, |file| file.write_all(contents))
}

/// Flush `file` to disk. macOS `sync_all` asks the drive to flush (`F_FULLFSYNC`), which SMB, NFS
/// and some external disks refuse; a plain `fsync` is used there, as Go and SQLite do.
///
/// # Errors
///
/// The data could not be flushed. A filesystem that cannot flush at all is not an error: the
/// write itself succeeded.
pub fn sync_file(file: &std::fs::File) -> std::io::Result<()> {
    if flush_skipped() {
        return Ok(());
    }
    sync_with(|| file.sync_all(), || plain_sync(file))
}

#[cfg(any(test, feature = "test-support"))]
static SKIP_FLUSH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Test builds only: from now on [`sync_file`] and the directory flush after a rename return at
/// once in this process. For tests that never depend on what survives a power cut; the temporary
/// file, its permissions, the rename and every other error path stay. Off until called.
#[cfg(any(test, feature = "test-support"))]
pub fn skip_flush_for_tests() {
    SKIP_FLUSH.store(true, Ordering::Relaxed);
}

/// Always `false` in a shipped build, which contains no way to change it.
fn flush_skipped() -> bool {
    #[cfg(any(test, feature = "test-support"))]
    return SKIP_FLUSH.load(Ordering::Relaxed);
    #[cfg(not(any(test, feature = "test-support")))]
    false
}

fn sync_with(
    full: impl FnOnce() -> std::io::Result<()>,
    plain: impl FnOnce() -> std::io::Result<()>,
) -> std::io::Result<()> {
    match full() {
        Err(err) if unsupported(&err) => match plain() {
            Err(err) if unsupported(&err) => Ok(()),
            other => other,
        },
        other => other,
    }
}

/// `ENOTSUP` (SMB, NFS), `ENOTTY` (external block devices) and `EINVAL`.
fn unsupported(err: &std::io::Error) -> bool {
    #[cfg(unix)]
    {
        use rustix::io::Errno;
        [Errno::NOTSUP, Errno::OPNOTSUPP, Errno::NOTTY, Errno::INVAL]
            .iter()
            .any(|errno| err.raw_os_error() == Some(errno.raw_os_error()))
    }
    #[cfg(not(unix))]
    {
        err.kind() == std::io::ErrorKind::Unsupported
    }
}

#[cfg(unix)]
fn plain_sync(file: &std::fs::File) -> std::io::Result<()> {
    rustix::fs::fsync(file).map_err(std::io::Error::from)
}

#[cfg(not(unix))]
fn plain_sync(file: &std::fs::File) -> std::io::Result<()> {
    file.sync_data()
}

/// Files whose content could neither be read nor copied aside, so nothing may replace them.
static HELD: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// Refuse every replacement of `path` by this module until [`release`].
pub fn hold(path: &Path) {
    HELD.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(path.to_path_buf());
}

/// `path` was read or copied aside after all.
pub fn release(path: &Path) {
    HELD.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(path);
}

fn is_held(path: &Path) -> bool {
    HELD.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .contains(path)
}

fn write_steps(
    target: &Path,
    private: bool,
    fill: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> Result<(), StepError> {
    let tmp = unique_tmp_path(target);
    let at = |step| {
        let temp = tmp.clone();
        move |error| StepError { step, temp, error }
    };
    if is_held(target) {
        let why = format!(
            "{} was not saved: what it holds could not be read or copied aside",
            target.display()
        );
        return Err(at(Step::Create)(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            why,
        )));
    }
    let result = (|| {
        let mut file = create_tmp(&tmp, private).map_err(at(Step::Create))?;
        fill(&mut file).map_err(at(Step::Write))?;
        if !private && let Ok(meta) = std::fs::metadata(target) {
            // Best effort: keep the mode of the file being replaced.
            let _ = file.set_permissions(meta.permissions());
        }
        sync_file(&file).map_err(at(Step::Flush))?;
        drop(file);
        std::fs::rename(&tmp, target).map_err(at(Step::Rename))?;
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
    if !flush_skipped()
        && let Some(parent) = target.parent()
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

/// Whether a line-based log ends in a partial line, so the next record needs a newline first.
///
/// # Errors
/// Reading the length or the last byte failed.
pub fn ends_mid_line(file: &mut std::fs::File) -> std::io::Result<bool> {
    if file.metadata()?.len() == 0 {
        return Ok(false);
    }
    file.seek(SeekFrom::End(-1))?;
    let mut last = [0_u8];
    file.read_exact(&mut last)?;
    Ok(last != *b"\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_share_that_refuses_the_full_flush_gets_a_plain_one() {
        let failing = |errno: rustix::io::Errno| Err(std::io::Error::from(errno));
        let mut plain = 0;
        let done = sync_with(
            || failing(rustix::io::Errno::NOTSUP),
            || {
                plain += 1;
                Ok(())
            },
        );
        assert!(done.is_ok() && plain == 1);
        let neither = sync_with(
            || failing(rustix::io::Errno::NOTTY),
            || failing(rustix::io::Errno::INVAL),
        );
        assert!(neither.is_ok());
        let broken = sync_with(|| failing(rustix::io::Errno::IO), || Ok(()));
        assert!(broken.is_err());
    }
    use crate::testutil::TestDir;

    /// `test-support` compiles [`skip_flush_for_tests`], so no build that ships may reach it: it is
    /// enabled by dev-dependencies only, and forwarded only by another `test-support` feature.
    #[test]
    fn no_shipped_dependency_enables_test_support() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut manifests = vec![root.join("Cargo.toml")];
        for group in ["apps", "crates"] {
            for entry in std::fs::read_dir(root.join(group)).unwrap() {
                let manifest = entry.unwrap().path().join("Cargo.toml");
                if manifest.is_file() {
                    manifests.push(manifest);
                }
            }
        }
        assert!(manifests.len() > 20, "{} manifests", manifests.len());
        for manifest in manifests {
            let text = std::fs::read_to_string(&manifest).unwrap();
            let (mut section, mut key) = ("", "");
            for line in text.lines().map(str::trim) {
                if line.starts_with('#') {
                    continue;
                }
                if line.starts_with('[') {
                    section = line;
                    continue;
                }
                if let Some((name, _)) = line.split_once('=') {
                    key = name.trim();
                }
                if !line.contains("test-support") {
                    continue;
                }
                let allowed = if section == "[features]" {
                    key == "test-support" || !line.contains("/test-support")
                } else {
                    section.contains("dev-dependencies")
                };
                assert!(
                    allowed,
                    "{}: {section} enables test-support: {line}",
                    manifest.display()
                );
            }
        }
    }

    #[test]
    fn a_failed_replacement_names_its_step() {
        let dir = TestDir::new("fs-atomic-step");
        let blocked = dir.join("blocked");
        std::fs::create_dir(&blocked).unwrap();
        let failed = write_private_steps(&blocked, b"x").unwrap_err();
        assert_eq!(failed.step, Step::Rename);
        let missing = dir.join("missing").join("file");
        let failed = write_private_steps(&missing, b"x").unwrap_err();
        assert_eq!(failed.step, Step::Create);
    }

    #[test]
    fn missing_parents_are_created() {
        let dir = TestDir::new("fs-atomic-parents");
        let target = dir.join("a/b/file");
        write_private_with_parents(&target, b"x").unwrap();
        assert_eq!(std::fs::read(target).unwrap(), b"x");
    }

    #[test]
    fn private_writes_replace_the_file_and_leave_no_temp_behind() {
        let dir = TestDir::new("fs-atomic");
        let target = dir.join("state.json");
        write_private(&target, b"one").unwrap();
        write_private(&target, b"two").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(&*dir).unwrap().count(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&target).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_private_write_replaces_a_symlink_and_leaves_its_target() {
        let dir = TestDir::new("fs-atomic-link");
        let (victim, link) = (dir.join("victim"), dir.join("link"));
        std::fs::write(&victim, b"keep").unwrap();
        std::os::unix::fs::symlink(&victim, &link).unwrap();
        write_private(&link, b"new").unwrap();
        assert_eq!(std::fs::read(&victim).unwrap(), b"keep");
        assert!(!std::fs::symlink_metadata(&link).unwrap().is_symlink());
    }
}
