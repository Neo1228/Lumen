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

/// How long guests seen in a folder are believed to still be there: looking loads every run.
const GUESTS_LOOK: Duration = Duration::from_secs(1);

/// What a driver knows of the working folders.
#[derive(Debug, Default)]
pub(super) struct FolderHolds {
    /// Its holds, by run and task, each with the folder it is on.
    held: HashMap<(String, String), (PathBuf, Arc<FolderLock>)>,
    /// Free folders in which guests were last seen then.
    guests: HashMap<PathBuf, Instant>,
}

impl Orchestrator {
    /// The lock name of `folder` for a task of `run`. A nested run working in the folder of a
    /// task above it borrows that task's hold: its own tasks exclude each other under another
    /// name, or it would wait for the task that waits for it.
    fn folder_key(&self, run: &Run, folder: &Path) -> (String, bool) {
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
        (
            lumen_common::hash::sha256_hex(name.as_bytes()),
            !lender.is_empty(),
        )
    }

    /// Whether a run nested under an earlier holder of `folder` still has tasks working in it:
    /// its borrowed hold has no lender any more, so it has to be looked for.
    fn guests_in(&self, run: &Run, folder: &Path) -> Result<bool, OrchestrationError> {
        let real = |path: &Path| lumen_common::paths::canonicalize(path).unwrap_or(path.into());
        let folder = real(folder);
        let mine = format!("{}/", run.meta.id);
        for id in self.store.list_run_ids()? {
            if id == run.meta.id || !self.store.driver_held(&id) {
                continue;
            }
            let Ok(other) = self.store.load_run(&id) else {
                continue;
            };
            // A run of this run's own tasks borrows from it: that is not a stranger.
            let parent = other.meta.parent.as_deref();
            if parent.is_none_or(|parent| parent.starts_with(&mine)) {
                continue;
            }
            if other
                .tasks
                .iter()
                .any(|task| task.state.is_active() && real(&self.task_cwd(&other, task)) == folder)
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// [`Self::guests_in`], looked at no more than once in [`GUESTS_LOOK`].
    fn guests_still_in(
        &self,
        folders: &mut FolderHolds,
        run: &Run,
        folder: &Path,
    ) -> Result<bool, OrchestrationError> {
        if folders
            .guests
            .get(folder)
            .is_some_and(|seen| seen.elapsed() < GUESTS_LOOK)
        {
            return Ok(true);
        }
        let there = self.guests_in(run, folder)?;
        if there {
            folders.guests.insert(folder.to_path_buf(), Instant::now());
        } else {
            folders.guests.remove(folder);
        }
        Ok(there)
    }

    /// Take `folder` for the task, without waiting: `false` when another task works in it.
    pub(super) fn claim_folder(
        &self,
        run: &Run,
        task_id: &str,
        folder: &Path,
    ) -> Result<bool, OrchestrationError> {
        let holder = (run.meta.id.clone(), task_id.to_owned());
        let mut folders = self.folders.lock().unwrap_or_else(PoisonError::into_inner);
        // Asked on every tick: nothing is read or hashed for a hold the task already has.
        if folders
            .held
            .get(&holder)
            .is_some_and(|(at, _)| at == folder)
        {
            return Ok(true);
        }
        let (key, borrowed) = self.folder_key(run, folder);
        let path = self
            .store
            .data_dir()
            .join("orchestration/folders")
            .join(format!("{key}.lock"));
        match crate::store::lock_named(&path, Duration::ZERO) {
            Ok(_) if !borrowed && self.guests_still_in(&mut folders, run, folder)? => Ok(false),
            Ok(file) => {
                let lock = Arc::new(FolderLock { _file: file });
                folders.held.insert(holder, (folder.to_path_buf(), lock));
                Ok(true)
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => Ok(false),
            Err(err) => Err(format!("cannot lock {}: {err}", path.display()).into()),
        }
    }

    /// The task's hold, for a thread that works in its folder.
    pub(super) fn folder_hold(&self, run_id: &str, task_id: &str) -> Option<Arc<FolderLock>> {
        let held = self.folders.lock().unwrap_or_else(PoisonError::into_inner);
        held.held
            .get(&(run_id.to_owned(), task_id.to_owned()))
            .map(|(_, lock)| Arc::clone(lock))
    }

    /// Let go of the folders of tasks that no longer work in them, and take again those of
    /// tasks a restarted driver finds at work.
    pub(super) fn keep_folders(&self, run: &Run) {
        let working = |id: &str| run.task(id).is_some_and(|task| task.state.is_active());
        self.folders
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .held
            .retain(|(run_id, task_id), _| *run_id != run.meta.id || working(task_id));
        if !self.locks.contains_key(&run.meta.id) {
            return;
        }
        for task in run.tasks.iter().filter(|task| task.state.is_active()) {
            // Taken by another: whatever starts next for this task asks again.
            let _ = self.claim_folder(run, &task.id, &self.task_cwd(run, task));
        }
    }

    /// Say on a ready task that its folder is taken.
    pub(super) fn wait_for_folder(
        &self,
        run_id: &str,
        task_id: &str,
    ) -> Result<(), OrchestrationError> {
        self.note_waiting(run_id, task_id, FOLDER_BUSY)
    }
}
