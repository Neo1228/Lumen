//! Waiting for the processes that still work in a worktree before it is removed.

use std::path::Path;

/// Longest wait for them: a read of Lumen ends well before.
#[cfg(windows)]
const WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// Wait until no process works in `folder`, or [`WAIT`] has passed.
///
/// Windows deletes no folder that is the working folder of a process. Git would delete the files
/// and its record of the worktree and only then fail on the folder, which nothing knows any more.
/// Opening the folder to delete it, without deleting it, fails for exactly as long. A program that
/// only watches the folder allows that and is not waited for.
#[cfg(windows)]
pub(super) fn wait_until_free(folder: &Path) {
    use std::os::windows::fs::OpenOptionsExt as _;

    const DELETE: u32 = 0x0001_0000;
    const SHARE_ALL: u32 = 0x0000_0007;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const ERROR_SHARING_VIOLATION: i32 = 32;

    let end = std::time::Instant::now() + WAIT;
    while std::time::Instant::now() < end {
        let opened = std::fs::OpenOptions::new()
            .access_mode(DELETE)
            .share_mode(SHARE_ALL)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(folder);
        match opened {
            Err(err) if err.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            _ => return,
        }
    }
}

/// Other systems remove a folder whoever works in it.
#[cfg(not(windows))]
pub(super) fn wait_until_free(_folder: &Path) {}
