//! Files beside a run's log that other processes look at: who drives it, what was cancelled and
//! whether its driver quit.

use std::fs::{self, File};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use super::Store;
use crate::error::OrchestrationError;
use crate::quit::{self, Driven};

/// The right to drive a run: to start its agents and gates and to recover it. Every agent and
/// gate thread shares it, so it frees when the last of them ends, or when the process dies.
#[derive(Debug)]
pub(crate) struct DriverLock {
    /// Goes before the file is unlocked: what is listed is still this process's.
    _driven: Driven,
    _file: Locked,
}

/// A file that is unlocked when dropped. Closing it alone leaves the lock to the copy that a
/// program being started holds, and the run would seem driven a while longer.
#[derive(Debug)]
struct Locked(File);

impl Drop for Locked {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

impl Store {
    fn driver_path(&self, run_id: &str) -> Result<PathBuf, OrchestrationError> {
        Ok(self.run_dir(run_id)?.join("driver.lock"))
    }

    /// Take the right to drive an existing run, waiting at most `wait`. `None` while another
    /// driver holds it.
    pub(crate) fn lock_driver(
        &self,
        run_id: &str,
        wait: Duration,
    ) -> Result<Option<Arc<DriverLock>>, OrchestrationError> {
        // Fails for a run that does not exist, before anything is created for it.
        self.events_path(run_id)?.metadata().map_err(|err| {
            OrchestrationError::NotFound(format!("no orchestration run '{run_id}': {err}"))
        })?;
        let path = self.driver_path(run_id)?;
        match lumen_common::fslock::lock_file(&path, wait) {
            Ok(file) => Ok(Some(Arc::new(DriverLock {
                _driven: quit::drives(self.data_dir(), run_id),
                _file: Locked(file),
            }))),
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => Ok(None),
            Err(err) => Err(OrchestrationError::io(
                format!("cannot lock {}", path.display()),
                err,
            )),
        }
    }

    /// Whether some process drives the run now.
    #[must_use]
    pub fn driver_held(&self, run_id: &str) -> bool {
        self.driver_path(run_id)
            .ok()
            .and_then(|path| File::open(path).ok())
            // Shared, so two probes never take each other for a driver.
            .is_some_and(|file| file.try_lock_shared().is_err())
    }

    /// Record a cancellation where running agents look for it, apart from the log: it must work
    /// when the log cannot be written or replayed. `task` of `None` cancels the whole run.
    pub fn mark_cancelled(
        &self,
        run_id: &str,
        task: Option<&str>,
    ) -> Result<(), OrchestrationError> {
        self.write_mark(run_id, self.cancel_path(run_id, task)?)
    }

    /// The mark one dispatch watches. It is never removed, so a retry of its task cannot let an
    /// old process off.
    pub(crate) fn mark_dispatch_cancelled(
        &self,
        run_id: &str,
        dispatch_id: &str,
    ) -> Result<(), OrchestrationError> {
        self.write_mark(run_id, self.dispatch_mark(run_id, dispatch_id)?)
    }

    fn quit_path(&self, run_id: &str) -> Result<PathBuf, OrchestrationError> {
        Ok(self.run_dir(run_id)?.join("quit"))
    }

    /// Mark that the driver of `run_id`, which is this process, quits on purpose. It takes no
    /// lock, so nothing keeps the mark from being on disk before the agents are ended.
    pub(crate) fn mark_quit(&self, run_id: &str) -> Result<(), OrchestrationError> {
        self.write_mark(run_id, self.quit_path(run_id)?)
    }

    /// Mark a run whose driver came after the quit. Nothing when somebody else drives it.
    pub(crate) fn mark_left(&self, run_id: &str) {
        if let Ok(Some(_lock)) = self.lock_driver(run_id, Duration::ZERO) {
            // Best effort: unmarked, the next start does not mention the run.
            let _ = self.mark_quit(run_id);
        }
    }

    /// Whether the last driver of the run quit on purpose and nobody has driven it since.
    #[must_use]
    pub fn quit_marked(&self, run_id: &str) -> bool {
        self.quit_path(run_id).is_ok_and(|path| path.exists())
    }

    /// For the next driver, before it starts anything: write what the mark says into the log.
    pub(crate) fn take_quit_mark(&self, run_id: &str) -> Result<(), OrchestrationError> {
        if !self.quit_marked(run_id) {
            return Ok(());
        }
        self.note_quit(run_id)?;
        let path = self.quit_path(run_id)?;
        fs::remove_file(&path)
            .map_err(|err| OrchestrationError::io(format!("cannot remove {}", path.display()), err))
    }

    fn write_mark(&self, run_id: &str, path: PathBuf) -> Result<(), OrchestrationError> {
        if !self.run_dir(run_id)?.is_dir() {
            return Ok(());
        }
        lumen_core::fsutil::write_private(&path, b"")
            .map_err(|err| OrchestrationError::io(format!("cannot write {}", path.display()), err))
    }

    /// Forget the cancellation marks a retry of `task` has to get past: the run's and its own.
    pub fn clear_cancelled(&self, run_id: &str, task: &str) -> Result<(), OrchestrationError> {
        for mark in [None, Some(task)] {
            let path = self.cancel_path(run_id, mark)?;
            match fs::remove_file(&path) {
                Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                    let context = format!("cannot remove {}", path.display());
                    return Err(OrchestrationError::io(context, err));
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// True once the run, or this task of it, was cancelled from any process.
    #[must_use]
    pub fn cancel_requested(&self, run_id: &str, task_id: &str) -> bool {
        [None, Some(task_id)].into_iter().any(|task| {
            self.cancel_path(run_id, task)
                .is_ok_and(|path| path.exists())
        })
    }

    pub(crate) fn dispatch_cancelled(&self, run_id: &str, dispatch_id: &str) -> bool {
        self.dispatch_mark(run_id, dispatch_id)
            .is_ok_and(|path| path.exists())
    }

    fn cancel_path(&self, run_id: &str, task: Option<&str>) -> Result<PathBuf, OrchestrationError> {
        let name = task.map_or_else(
            || "cancel".to_owned(),
            // Task ids are free text: hashed, they are safe file names.
            |task| format!("cancel-{}", lumen_common::hash::sha256_hex(task.as_bytes())),
        );
        Ok(self.run_dir(run_id)?.join(name))
    }

    fn dispatch_mark(
        &self,
        run_id: &str,
        dispatch_id: &str,
    ) -> Result<PathBuf, OrchestrationError> {
        let name = lumen_common::hash::sha256_hex(dispatch_id.as_bytes());
        Ok(self.run_dir(run_id)?.join(format!("cancel-d-{name}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_driver_lock_is_free_once_dropped_while_a_program_is_being_started() {
        let dir = lumen_common::testutil::TestDir::new("driver-drop");
        let path = dir.join("driver.lock");
        let file = File::create(&path).expect("lock file");
        file.try_lock().expect("locked");
        // A program another thread is starting holds a copy of the open file until it runs.
        let copy = file.try_clone().expect("copy");
        drop(Locked(file));
        let probe = File::open(&path).expect("open");
        assert!(probe.try_lock_shared().is_ok(), "the run has no driver");
        drop(copy);
    }
}
