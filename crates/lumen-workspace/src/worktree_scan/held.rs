//! Removing a worktree some process still works in.
//!
//! Windows deletes no folder that is the working folder of a process. Git deletes the files and its
//! record of the worktree first and then fails on the folder, which nothing knows any more. Reads
//! that Lumen itself started may still run when the person removes a worktree, so the removal
//! waits for them. Other systems remove a folder whoever works in it.

use std::path::Path;

/// Longest wait for them, before git runs and after it: a read of Lumen ends well before.
#[cfg(windows)]
const WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// Call `attempt` until it fails for another reason than a process that holds the folder.
#[cfg(windows)]
fn until_free(attempt: impl Fn() -> std::io::Result<()>) -> std::io::Result<()> {
    const ERROR_SHARING_VIOLATION: i32 = 32;

    let end = std::time::Instant::now() + WAIT;
    loop {
        match attempt() {
            Err(err)
                if err.raw_os_error() == Some(ERROR_SHARING_VIOLATION)
                    && std::time::Instant::now() < end =>
            {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            result => return result,
        }
    }
}

/// Wait until no process works in `folder`, or the longest wait has passed. Opening a folder to
/// delete it, without deleting it, fails for exactly as long. A program that only watches the
/// folder allows that and is not waited for.
#[cfg(windows)]
pub(super) fn wait_until_free(folder: &Path) {
    use std::os::windows::fs::OpenOptionsExt as _;

    const DELETE: u32 = 0x0001_0000;
    const SHARE_ALL: u32 = 0x0000_0007;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;

    // Git says what is wrong if it still is.
    let _ = until_free(|| {
        std::fs::OpenOptions::new()
            .access_mode(DELETE)
            .share_mode(SHARE_ALL)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(folder)
            .map(drop)
    });
}

#[cfg(not(windows))]
pub(super) fn wait_until_free(_folder: &Path) {}

/// Whether the removal git reported as failed is complete after all: a process that started in the
/// last moment kept the folder, which git had emptied. Only an empty folder is deleted here, and a
/// worktree git refused to remove still has its files.
#[cfg(windows)]
pub(super) fn removed_when_free(folder: &Path) -> bool {
    until_free(|| std::fs::remove_dir(folder)).is_ok()
}

#[cfg(not(windows))]
pub(super) fn removed_when_free(_folder: &Path) -> bool {
    false
}
