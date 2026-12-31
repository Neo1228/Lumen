//! The temporary folders a process keeps for as long as it runs, and their removal.
//!
//! Each is `<temporary folder>/lumen-<name>-<pid>`. A program holds [`ProcessFolders`] while it
//! runs, which removes them at the end; [`sweep`] removes those of processes that ended without
//! doing so (a crash, a kill).

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

/// One of a process's temporary folders.
#[derive(Clone, Copy, Debug)]
pub enum Folder {
    /// Stands in for `$HOME` of model-run commands.
    CommandHome,
    /// The full output of long commands.
    CommandOutput,
    /// `TMPDIR` of confined commands.
    Sandbox,
    /// Secret files while their command runs.
    Secret,
}

impl Folder {
    const ALL: [Self; 4] = [
        Self::CommandHome,
        Self::CommandOutput,
        Self::Sandbox,
        Self::Secret,
    ];

    fn prefix(self) -> &'static str {
        match self {
            Self::CommandHome => "lumen-command-home-",
            Self::CommandOutput => "lumen-command-output-",
            Self::Sandbox => "lumen-sandbox-",
            Self::Secret => "lumen-secret-",
        }
    }

    /// Where this process keeps the folder. The caller creates it.
    #[must_use]
    pub fn path(self) -> PathBuf {
        std::env::temp_dir().join(format!("{}{}", self.prefix(), std::process::id()))
    }
}

static HOLDERS: AtomicUsize = AtomicUsize::new(0);

/// Removes this process's temporary folders when the last holder is dropped, also after a panic.
#[derive(Debug)]
#[must_use = "the folders are removed when this is dropped"]
pub struct ProcessFolders(());

impl ProcessFolders {
    /// Keep the folders until the returned value is dropped.
    pub fn hold() -> Self {
        HOLDERS.fetch_add(1, Ordering::SeqCst);
        Self(())
    }
}

impl Drop for ProcessFolders {
    fn drop(&mut self) {
        if HOLDERS.fetch_sub(1, Ordering::SeqCst) == 1 {
            for folder in Folder::ALL {
                let _ = std::fs::remove_dir_all(folder.path());
            }
        }
    }
}

/// Remove the folders of processes that no longer run. Windows does not tell cheaply whether a
/// process runs, so nothing is removed there.
pub fn sweep() {
    #[cfg(unix)]
    {
        let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let owner = Folder::ALL
                .iter()
                .find_map(|folder| name.strip_prefix(folder.prefix()))
                .and_then(|pid| pid.parse::<i32>().ok())
                .and_then(rustix::process::Pid::from_raw);
            // Only "no such process" says it ended: another user's process answers "not allowed".
            if owner.is_some_and(|pid| {
                rustix::process::test_kill_process(pid) == Err(rustix::io::Errno::SRCH)
            }) {
                // Another user's folder cannot be removed; that is the system's to clean.
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn folders_go_with_their_holder_and_a_gone_process_is_swept() {
        let held = ProcessFolders::hold();
        let own = Folder::Sandbox.path();
        std::fs::create_dir_all(own.join("kept")).unwrap_or_else(|err| panic!("{err}"));

        let mut ended = crate::proc::command("true")
            .spawn()
            .unwrap_or_else(|err| panic!("{err}"));
        let gone = std::env::temp_dir().join(format!("lumen-command-output-{}", ended.id()));
        ended.wait().unwrap_or_else(|err| panic!("{err}"));
        std::fs::create_dir_all(&gone).unwrap_or_else(|err| panic!("{err}"));

        sweep();
        assert!(!gone.exists(), "of a process that ended");
        assert!(own.exists(), "of a running process");
        drop(held);
        assert!(!own.exists(), "removed with the last holder");
    }
}
