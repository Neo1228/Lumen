//! Folder actions of the directory tree: stage, unstage or discard every file under one folder
//! of a section.

use super::{Effect, paths_step};
use crate::State;
use crate::git::scm::{ScmBusy, ScmConfirm};
use lumen_git::scm::ScmArea;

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
        let Some(paths) = self.scm_without_filtered(area, paths) else {
            return;
        };
        self.scm.menu = None;
        self.scm.confirm_seen.files = self.scm_file_marks(&paths);
        self.scm.confirm = Some(ScmConfirm::Discard { area, paths });
    }
}
