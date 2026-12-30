//! Lock files that may be removed: a lock counts only while its path still names the file
//! that was locked.

use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::time::Duration;

/// Older unlocked lock files are removed.
const KEPT: Duration = Duration::from_secs(24 * 60 * 60);

#[cfg(unix)]
fn still_there(file: &File, path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    match (file.metadata(), fs::metadata(path)) {
        (Ok(held), Ok(named)) => held.ino() == named.ino() && held.dev() == named.dev(),
        _ => false,
    }
}

/// An open file cannot be removed here.
#[cfg(not(unix))]
fn still_there(_file: &File, path: &Path) -> bool {
    path.exists()
}

/// [`lumen_common::fslock::lock_file`] for a path that a sweep may remove under it.
pub(crate) fn lock_named(path: &Path, wait: Duration) -> io::Result<File> {
    loop {
        let file = lumen_common::fslock::lock_file(path, wait)?;
        if still_there(&file, path) {
            return Ok(file);
        }
    }
}

/// Remove the lock files in `folder` whose name `wanted` accepts that are old and free. The
/// lock is held while its name goes, so whoever opened it meanwhile sees that and tries anew.
pub(super) fn sweep(folder: &Path, wanted: impl Fn(&str) -> bool) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > KEPT));
        if old
            && entry.file_name().to_str().is_some_and(&wanted)
            && let Ok(held) = lumen_common::fslock::lock_file(&path, Duration::ZERO)
        {
            let _ = fs::remove_file(&path);
            drop(held);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use lumen_common::testutil::TestDir;

    use super::*;

    #[test]
    fn an_old_free_lock_goes_and_a_held_or_new_one_stays() {
        let dir = TestDir::new("locks-sweep");
        let [old, held, new] = ["old.lock", "held.lock", "new.lock"].map(|name| dir.join(name));
        let long_ago = SystemTime::now() - KEPT - KEPT;
        for path in [&old, &held, &new] {
            drop(lock_named(path, Duration::ZERO).expect("lock"));
        }
        for path in [&old, &held] {
            File::options()
                .write(true)
                .open(path)
                .and_then(|file| file.set_modified(long_ago))
                .expect("age");
        }
        let holder = lock_named(&held, Duration::ZERO).expect("hold");
        sweep(&dir, |name| name.ends_with(".lock"));
        assert!(!old.exists() && held.exists() && new.exists());
        drop(holder);
        assert!(lock_named(&old, Duration::ZERO).is_ok(), "made anew");
    }
}
