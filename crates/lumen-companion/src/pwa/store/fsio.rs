//! Private (0600) file helpers shared by the companion stores.

use std::fs::OpenOptions;
use std::io::Read;
use std::path::Path;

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

/// Replace `target` with `contents` atomically. The data is never readable by others, not even
/// briefly.
pub(crate) fn write_private_atomic(target: &Path, contents: &[u8]) -> Result<(), String> {
    use lumen_common::fs_atomic::{Step, write_private_steps};
    write_private_steps(target, contents).map_err(|failed| {
        let (verb, file) = match failed.step {
            Step::Rename => ("replace", target),
            Step::Create | Step::Write | Step::Flush => ("write", failed.temp.as_path()),
        };
        format!("io: could not {verb} {}: {}", file.display(), failed.error)
    })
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
            .filter(|entry| entry.file_name().to_string_lossy().contains(".tmp"))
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
