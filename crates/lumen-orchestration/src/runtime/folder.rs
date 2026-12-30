//! One task at a time in a working folder, across runs and processes: two agents writing in
//! one folder overwrite each other without a trace. A task holds its folder while it runs, is
//! checked or waits for review; its reviewer and gates count with it.

use std::fs::File;
use std::sync::PoisonError;

use super::*;

/// Shown on a task that waits for its folder.
pub(super) const FOLDER_BUSY: &str = "another task works in this folder";

/// The hold on a folder; dropping the last clone releases it.
#[derive(Debug)]
pub(super) struct FolderLock {
    _file: File,
}

/// The holds of a driver, by run and task, each with its lock name.
pub(super) type FolderHolds = HashMap<(String, String), (String, Arc<FolderLock>)>;

impl Orchestrator {
    /// The lock name of `folder` for a task of `run`. A nested run working in the folder of a
    /// task above it borrows that task's hold: its own tasks exclude each other under another
    /// name, or it would wait for the task that waits for it.
    fn folder_key(&self, run: &Run, folder: &Path) -> String {
        let real = |path: &Path| lumen_common::paths::canonicalize(path).unwrap_or(path.into());
        let folder = real(folder);
        let mut lender = String::new();
        let mut above = run.meta.parent.clone();
        // No deeper than any nesting can be.
        for _ in 0..16 {
            let Some(parent) = above else {
                break;
            };
            let mut ids = parent.split('/');
            let (Some(run_id), Some(task_id)) = (ids.next(), ids.next()) else {
                break;
            };
            let Ok(parent_run) = self.store.load_run(run_id) else {
                break;
            };
            if parent_run
                .task(task_id)
                .is_some_and(|task| real(&self.task_cwd(&parent_run, task)) == folder)
            {
                lender = format!("{run_id}/{task_id}");
                break;
            }
            above = parent_run.meta.parent;
        }
        let name = format!("{}\0{lender}", folder.display());
        lumen_common::hash::sha256_hex(name.as_bytes())
    }

    /// Take `folder` for the task, without waiting: `false` when another task works in it.
    pub(super) fn claim_folder(
        &self,
        run: &Run,
        task_id: &str,
        folder: &Path,
    ) -> Result<bool, OrchestrationError> {
        let holder = (run.meta.id.clone(), task_id.to_owned());
        let key = self.folder_key(run, folder);
        let mut held = self.folders.lock().unwrap_or_else(PoisonError::into_inner);
        if held.get(&holder).is_some_and(|(name, _)| *name == key) {
            return Ok(true);
        }
        let path = self
            .store
            .data_dir()
            .join("orchestration/folders")
            .join(format!("{key}.lock"));
        match lumen_common::fslock::lock_file(&path, Duration::ZERO) {
            Ok(file) => {
                held.insert(holder, (key, Arc::new(FolderLock { _file: file })));
                Ok(true)
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => Ok(false),
            Err(err) => Err(format!("cannot lock {}: {err}", path.display()).into()),
        }
    }

    /// The task's hold, for a thread that works in its folder.
    pub(super) fn folder_hold(&self, run_id: &str, task_id: &str) -> Option<Arc<FolderLock>> {
        let held = self.folders.lock().unwrap_or_else(PoisonError::into_inner);
        held.get(&(run_id.to_owned(), task_id.to_owned()))
            .map(|(_, lock)| Arc::clone(lock))
    }

    /// Let go of the folders of tasks that no longer work in them, and take again those of
    /// tasks a restarted driver finds at work.
    pub(super) fn keep_folders(&self, run: &Run) {
        let working = |id: &str| run.task(id).is_some_and(|task| task.state.is_active());
        self.folders
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(run_id, task_id), _| *run_id != run.meta.id || working(task_id));
        if !self.locks.contains_key(&run.meta.id) {
            return;
        }
        for task in run.tasks.iter().filter(|task| task.state.is_active()) {
            // Taken by another: whatever starts next for this task asks again.
            let _ = self.claim_folder(run, &task.id, &self.task_cwd(run, task));
        }
    }

    /// Say why a ready task does not start.
    pub(super) fn wait_for_folder(
        &self,
        run_id: &str,
        task_id: &str,
    ) -> Result<(), OrchestrationError> {
        self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            let Some(task) = run.task_mut(task_id) else {
                return Ok(());
            };
            if task.state != TaskState::Ready || task.error.as_deref() == Some(FOLDER_BUSY) {
                return Ok(());
            }
            task.error = Some(FOLDER_BUSY.to_owned());
            store.append_event(run_id, &Event::TaskUpdated { task: task.clone() })
        })
    }
}
