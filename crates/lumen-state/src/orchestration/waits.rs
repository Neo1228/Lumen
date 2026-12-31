//! Tell a person outside the page that a run waits for them: one inbox entry and one unread
//! mark per wait, and the run's workspace counts as needing them.

use std::path::Path;

use lumen_orchestration::store::{PersonWait, Store};

use crate::State;
use crate::dashboard::agent_rows::pane_target;

/// What names a run's inbox entry where an agent pane's key would stand.
pub(crate) const ORCHESTRATION_PANE: &str = "orchestration:";
/// The inbox kind of a request that waits for a person.
const KIND: &str = "approval";

fn canonical(path: &str) -> String {
    lumen_common::paths::canonicalize(Path::new(path)).map_or_else(
        |_| path.to_owned(),
        |path| path.to_string_lossy().into_owned(),
    )
}

impl State {
    /// Whether a run of the repository at `path` waits for a person.
    #[must_use]
    pub(crate) fn orchestration_waits_in(&self, path: &Path) -> bool {
        self.fleet
            .orchestration
            .results
            .waiting
            .iter()
            .any(|(_, repo)| Path::new(repo) == path)
    }

    /// At a start of the app: find the runs that stand still until somebody resumes them, so
    /// that [`State::orchestration_note_waits`] tells them.
    pub(crate) fn orchestration_find_unresumed(&mut self) {
        self.fleet.orchestration.unresumed = Store::new(self.data_dir()).resume_waits();
    }

    /// Look at what every run waits for. A new wait is told once, also across restarts; one
    /// that ended marks its entry read. True when anything changed.
    pub(crate) fn orchestration_note_waits(&mut self) -> bool {
        let store = Store::new(self.data_dir());
        let mut waits: Vec<(PersonWait, &str)> = store
            .person_waits()
            .into_iter()
            .map(|wait| {
                let key = if wait.budget {
                    "orchestration.waits.budget"
                } else {
                    "orchestration.waits.body"
                };
                (wait, key)
            })
            .collect();
        // Those somebody has not carried on since the start.
        let unresumed: Vec<PersonWait> = std::mem::take(&mut self.fleet.orchestration.unresumed)
            .into_iter()
            .filter(|run| !self.orchestration_driving(&run.run_id))
            .filter(|run| !self.fleet.orchestration.resumes.contains_key(&run.run_id))
            .filter_map(|run| store.resume_wait(&run.run_id))
            .collect();
        for run in &unresumed {
            if !waits.iter().any(|(wait, _)| wait.run_id == run.run_id) {
                waits.push((run.clone(), "orchestration.waits.resume"));
            }
        }
        self.fleet.orchestration.unresumed = unresumed;
        let mut targets = Vec::new();
        let mut changed = false;
        for (wait, key) in &waits {
            let repo = wait.repo.as_deref().map(canonical).unwrap_or_default();
            let target = pane_target(&repo, &format!("{ORCHESTRATION_PANE}{}", wait.run_id));
            changed |= self.orchestration_tell(wait, key, &repo, &target);
            targets.push((target, repo));
        }
        if self.fleet.orchestration.results.waiting == targets {
            return changed;
        }
        for entry in &mut self.attention.inbox {
            let over = self
                .fleet
                .orchestration
                .results
                .waiting
                .iter()
                .any(|(target, _)| *target == entry.session_id)
                && !targets
                    .iter()
                    .any(|(target, _)| *target == entry.session_id);
            entry.read |= over;
        }
        self.fleet.orchestration.results.waiting = targets;
        true
    }

    fn orchestration_tell(
        &mut self,
        wait: &PersonWait,
        key: &str,
        repo: &str,
        target: &str,
    ) -> bool {
        let tasks = wait.tasks.join(", ");
        let body = lumen_i18n::tr_args(key, &[("tasks", lumen_i18n::Arg::Str(&tasks))]);
        let told = self
            .attention
            .inbox
            .iter()
            .any(|entry| entry.session_id == target && entry.body == body);
        if told {
            return false;
        }
        // One entry per run: what it waited for before is history.
        self.attention
            .inbox
            .retain(|entry| entry.session_id != target);
        let title = lumen_i18n::tr("orchestration.waits.title");
        self.push_inbox(&title, &body, KIND, target);
        if !repo.is_empty() {
            self.mark_workspace_unread(Path::new(repo), "lumen");
        }
        self.save();
        true
    }
}

#[cfg(test)]
#[path = "waits_tests.rs"]
mod tests;
