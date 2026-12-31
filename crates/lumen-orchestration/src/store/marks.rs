//! Files beside a run's log that other processes look at: who drives it and what was cancelled.

use std::fs::{self, File};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use super::Store;
use crate::error::OrchestrationError;

/// The right to drive a run: to start its agents and gates and to recover it. Every agent and
/// gate thread shares it, so it frees when the last of them ends, or when the process dies.
#[derive(Debug)]
pub(crate) struct DriverLock {
    _file: File,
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
            Ok(file) => Ok(Some(Arc::new(DriverLock { _file: file }))),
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
