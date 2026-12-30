//! The saved task list, `task_groups.json` in the data directory.

use std::fs;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::TaskGroup;
use crate::WorkspaceError;

pub(super) const FILE_NAME: &str = "task_groups.json";

const LOCK_NAME: &str = "task_groups.lock";

const LOCK_WAIT: Duration = Duration::from_secs(5);

#[derive(Default, Serialize, Deserialize)]
struct StoreFile {
    #[serde(default)]
    groups: Vec<TaskGroup>,
}

/// Every saved task, oldest first. An unreadable file is set aside, not overwritten.
#[must_use]
pub fn load(data_dir: &Path) -> Vec<TaskGroup> {
    let path = data_dir.join(FILE_NAME);
    let Ok(text) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    match serde_json::from_str::<StoreFile>(&text) {
        Ok(file) => file.groups,
        Err(_) => {
            lumen_core::fsutil::preserve_corrupt(&path);
            Vec::new()
        }
    }
}

/// Change the saved tasks while holding the store's lock.
pub(super) fn update<T>(
    data_dir: &Path,
    change: impl FnOnce(&mut Vec<TaskGroup>) -> T,
) -> Result<T, WorkspaceError> {
    fs::create_dir_all(data_dir).map_err(|err| format!("cannot save the task: {err}"))?;
    let _lock = lumen_core::fsutil::FileLock::acquire(&data_dir.join(LOCK_NAME), LOCK_WAIT)
        .ok_or_else(|| "the task list is locked by another process".to_owned())?;
    let mut groups = load(data_dir);
    let result = change(&mut groups);
    let text = serde_json::to_string_pretty(&StoreFile { groups })
        .map_err(|err| format!("cannot save the task: {err}"))?;
    lumen_core::fsutil::write_atomic(&data_dir.join(FILE_NAME), text)
        .map_err(|err| format!("cannot save the task: {err}"))?;
    Ok(result)
}

/// Write `group` over the saved task of the same name, dropping it when it has no members left.
pub(super) fn store(data_dir: &Path, group: &TaskGroup) -> Result<(), WorkspaceError> {
    update(data_dir, |groups| {
        let at = groups.iter().position(|known| known.name == group.name);
        match at {
            Some(index) if group.members.is_empty() => {
                groups.remove(index);
            }
            Some(index) => groups[index] = group.clone(),
            None if !group.members.is_empty() => groups.push(group.clone()),
            None => {}
        }
    })
}

/// Forget a task without touching its worktrees.
///
/// # Errors
///
/// Returns why the task list could not be saved.
pub fn forget(data_dir: &Path, name: &str) -> Result<(), WorkspaceError> {
    update(data_dir, |groups| groups.retain(|group| group.name != name))
}
