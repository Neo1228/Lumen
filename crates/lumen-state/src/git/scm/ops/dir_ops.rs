//! Folder actions of the directory tree: stage, unstage or discard every file under one folder
//! of a section.

use super::{Effect, paths_step};
use crate::State;
use crate::git::scm::{ScmArea, ScmBusy, ScmConfirm};

fn in_dir(path: &str, dir: &str) -> bool {
    path.strip_prefix(dir)
        .is_some_and(|rest| dir.is_empty() || rest.starts_with('/'))
}

impl State {
    /// Paths (and rename sources) of `area` below `dir`.
    fn scm_dir_paths(&self, area: ScmArea, dir: &str) -> Vec<(String, Option<String>)> {
        self.scm_entries(area)
            .iter()
            .filter(|entry| in_dir(&entry.path, dir))
            .map(|entry| (entry.path.clone(), entry.old_path.clone()))
            .collect()
    }

    /// How many files of `area` sit below `dir`.
    pub fn scm_dir_count(&self, area: ScmArea, dir: &str) -> usize {
        self.scm_dir_paths(area, dir).len()
    }

    /// Stage every file under `dir` (a deletion included).
    pub fn scm_stage_dir(&mut self, area: ScmArea, dir: &str) {
        let paths: Vec<String> = self
            .scm_dir_paths(area, dir)
            .into_iter()
            .map(|(path, _)| path)
            .collect();
        if paths.is_empty() {
            return;
        }
        let steps = vec![paths_step("Stage", &["add", "-A"], paths)];
        let op = self.scm_op(ScmBusy::Stage, "git add", steps, "", Effect::None);
        self.scm_queue(op);
    }

    /// Unstage every file under `dir`.
    pub fn scm_unstage_dir(&mut self, dir: &str) {
        let mut paths = Vec::new();
        for (path, old) in self.scm_dir_paths(ScmArea::Staged, dir) {
            paths.push(path);
            paths.extend(old);
        }
        if paths.is_empty() {
            return;
        }
        let op = self.scm_unstage_op(paths);
        self.scm_queue(op);
    }

    /// Ask before discarding every file under `dir`.
    pub fn scm_request_discard_dir(&mut self, area: ScmArea, dir: &str) {
        if !matches!(area, ScmArea::Changes | ScmArea::Untracked) {
            return;
        }
        let paths: Vec<String> = self
            .scm_dir_paths(area, dir)
            .into_iter()
            .map(|(path, _)| path)
            .collect();
        if paths.is_empty() {
            return;
        }
        self.scm.menu = None;
        self.scm.confirm = Some(ScmConfirm::Discard { area, paths });
    }
}
