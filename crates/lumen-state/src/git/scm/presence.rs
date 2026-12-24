//! Whether the workspace is under git, so the inspector offers Source Control and Checks only
//! where they can work.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::State;

/// How long an answer stands before the folders are looked at again (`git init` in a terminal).
const PROBE_EVERY: Duration = Duration::from_secs(2);

/// The last look for a `.git` above the workspace. The view asks every frame.
#[derive(Default)]
pub(crate) struct RepoProbe {
    last: RefCell<Option<(PathBuf, Instant, bool)>>,
}

impl RepoProbe {
    fn under_git(&self, dir: &Path) -> bool {
        let mut last = self.last.borrow_mut();
        if let Some((seen, at, found)) = last.as_ref()
            && seen == dir
            && at.elapsed() < PROBE_EVERY
        {
            return *found;
        }
        // A folder for a repository, a file for a worktree or submodule.
        let found = dir.ancestors().any(|folder| folder.join(".git").exists());
        *last = Some((dir.to_path_buf(), Instant::now(), found));
        found
    }
}

impl State {
    /// Whether the open workspace is inside a git repository.
    #[must_use]
    pub fn workspace_has_repo(&self) -> bool {
        // A handed-in snapshot (scenes, tests) stands for its repository.
        self.scm.pinned
            || (self.scm.snapshot.is_some() && self.scm.cwd == self.cwd)
            || self.scm.probe.under_git(&self.cwd)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::InspectorTab;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lumen-probe-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("work")).expect("scratch folder is writable");
        dir
    }

    #[test]
    fn a_plain_folder_has_no_source_control_tab() {
        let dir = scratch("plain");
        // The scratch folder itself may sit inside a checkout.
        if dir.ancestors().any(|folder| folder.join(".git").exists()) {
            return;
        }
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.cwd = dir.join("work");
        assert!(!state.workspace_has_repo());
        state.set_inspector_tab(InspectorTab::SourceControl);
        assert_eq!(state.inspector_tab(), InspectorTab::Files);
        assert_eq!(state.status.text(), crate::i18n::tr("scm.not_repo"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_repository_above_the_workspace_keeps_the_tab() {
        let dir = scratch("repo");
        std::fs::create_dir_all(dir.join(".git")).expect("scratch folder is writable");
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.cwd = dir.join("work");
        assert!(state.workspace_has_repo());
        state.set_inspector_tab(InspectorTab::SourceControl);
        assert_eq!(state.inspector_tab(), InspectorTab::SourceControl);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
