//! Private (0600) file helpers shared by the companion stores.

use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn private_options() -> OpenOptions {
    #[cfg_attr(not(unix), allow(unused_mut, reason = "mode is set only on Unix"))]
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
}

/// Open `path` for appending, creating it owner-only.
pub(crate) fn open_private_append(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = private_options();
    options.create(true).append(true);
    options.open(path)
}

/// Unique sibling temp path (`.<name>.<pid>.<n>.tmp`) so concurrent writers never share one.
fn temp_sibling(target: &Path) -> PathBuf {
    let name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    target.with_file_name(format!(
        ".{name}.{}.{}.tmp",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ))
}

/// Replace `target` with `contents` atomically. The temp file is created owner-only, so the
/// data is never readable by others, not even briefly.
pub(crate) fn write_private_atomic(target: &Path, contents: &[u8]) -> Result<(), String> {
    let tmp = temp_sibling(target);
    let mut options = private_options();
    options.write(true).create_new(true);
    let written = options
        .open(&tmp)
        .and_then(|mut file| file.write_all(contents));
    if let Err(err) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("io: could not write {}: {err}", tmp.display()));
    }
    if let Err(err) = std::fs::rename(&tmp, target) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("io: could not replace {}: {err}", target.display()));
    }
    Ok(())
}

/// Read a whole file, or `None` when it is missing, unreadable or longer than `cap` bytes.
pub(crate) fn read_capped(path: &Path, cap: u64) -> Option<Vec<u8>> {
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(cap.saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= cap).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> Result<crate::test_dir::TestDir, String> {
        crate::test_dir::TestDir::new(&format!("fsio-{tag}"))
    }

    #[test]
    fn atomic_write_replaces_and_leaves_no_temp_files() -> Result<(), String> {
        let dir = scratch("atomic")?;
        let target = dir.join("state.json");
        write_private_atomic(&target, b"one")?;
        write_private_atomic(&target, b"two")?;
        assert_eq!(std::fs::read(&target).map_err(|e| e.to_string())?, b"two");
        let leftovers = std::fs::read_dir(&dir)
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .count();
        assert_eq!(leftovers, 0);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&target)
                .map_err(|e| e.to_string())?
                .permissions()
                .mode();
            assert_eq!(mode & 0o077, 0, "file must be owner-only, mode {mode:o}");
        }
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn atomic_write_reports_missing_directory() {
        let target = std::env::temp_dir()
            .join("lumen-companion-no-such-dir")
            .join("x");
        assert!(write_private_atomic(&target, b"x").is_err());
    }

    #[test]
    fn read_capped_rejects_oversize_and_missing() -> Result<(), String> {
        let dir = scratch("capped")?;
        let path = dir.join("f");
        std::fs::write(&path, b"12345").map_err(|e| e.to_string())?;
        assert_eq!(read_capped(&path, 5), Some(b"12345".to_vec()));
        assert_eq!(read_capped(&path, 4), None);
        assert_eq!(read_capped(&dir.join("missing"), 4), None);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
