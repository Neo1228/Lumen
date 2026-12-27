//! Cross-process locks on files, released by the operating system.

use std::fs::{File, TryLockError};
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_millis(5);

/// Open (creating if needed) and exclusively lock `path`, waiting at most `timeout`. The lock
/// lasts as long as the returned file; a holder that crashes releases it too. The file is never
/// removed.
///
/// # Errors
///
/// [`io::ErrorKind::WouldBlock`] when another holder kept it past `timeout`, or the error that
/// stopped the file from being opened or locked.
pub fn lock_file(path: &Path, timeout: Duration) -> io::Result<File> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)?;
    }
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    let started = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::Error(err)) => return Err(err),
            Err(TryLockError::WouldBlock) => {}
        }
        if started.elapsed() >= timeout {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        std::thread::sleep(POLL);
    }
}
