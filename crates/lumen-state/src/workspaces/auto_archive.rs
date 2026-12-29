//! Put a worktree away once its pull request is merged or closed (Settings > Git, off by
//! default). Archiving only hides the card under Archived; files and branch stay.
//!
//! The badge list holds open requests only, so a worktree whose open request was seen and is now
//! missing from it is looked up once by number.

use std::path::PathBuf;

use lumen_integrations::forge::forge_for_cwd;

use crate::State;
use crate::status::StatusMessage;

/// Whether a forge's state word means the request will not change again.
fn has_ended(state: &str) -> bool {
    let state = state.to_ascii_lowercase();
    ["merged", "closed", "declined", "abandoned", "completed"]
        .iter()
        .any(|word| state.contains(word))
}

/// A worktree whose request left the open list: the repository to ask and the request number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Vanished {
    pub(crate) root: PathBuf,
    pub(crate) worktree: String,
    pub(crate) number: u64,
}

impl State {
    /// The worktree of the repository at `current` that has `branch` checked out.
    pub(crate) fn sibling_worktree_on(
        &self,
        current: &std::path::Path,
        branch: &str,
    ) -> Option<PathBuf> {
        self.ws
            .nav
            .list
            .repos
            .iter()
            .find(|repo| repo.items.iter().any(|item| item.entry.path == current))?
            .items
            .iter()
            .find(|item| item.entry.branch.as_deref() == Some(branch))
            .map(|item| item.entry.path.clone())
    }

    /// Remember which request each worktree has open, and return the ones that vanished.
    pub(crate) fn note_workspace_prs(&mut self) -> Vec<Vanished> {
        let mut seen = self.ws.nav.list.prefs.pr_seen.clone();
        let mut vanished = Vec::new();
        for repo in &self.ws.nav.list.repos {
            for item in &repo.items {
                let Some(branch) = item.entry.branch.as_deref() else {
                    continue;
                };
                if item.entry.path == repo.root {
                    continue;
                }
                let worktree = item.entry.path.to_string_lossy().into_owned();
                if let Some(badge) = self.ws.nav.pr.badge_for(&repo.root, branch) {
                    seen.insert(worktree, badge.number);
                } else if let Some(number) = seen.get(&worktree) {
                    vanished.push(Vanished {
                        root: repo.root.clone(),
                        worktree,
                        number: *number,
                    });
                }
            }
        }
        if seen != self.ws.nav.list.prefs.pr_seen {
            self.ws.nav.list.prefs.pr_seen = seen;
            self.save_nav_prefs();
        }
        vanished
    }

    /// Ask the forge what became of the requests that left the open list.
    pub(crate) fn check_vanished_prs(&mut self, vanished: Vec<Vanished>) {
        if vanished.is_empty() || !self.app.settings_ui.workflow().archive_merged_workspaces {
            return;
        }
        self.spawn_task(
            "pull request state",
            move || {
                vanished
                    .into_iter()
                    .filter_map(|entry| {
                        let forge = forge_for_cwd(&entry.root).ok()?;
                        let detail = forge
                            .pr_detail(&entry.root, &entry.number.to_string())
                            .ok()?;
                        has_ended(&detail.pr.state).then_some(entry)
                    })
                    .collect::<Vec<_>>()
            },
            |state, ended| state.archive_ended_workspaces(&ended),
        );
    }

    /// Archive the worktrees whose request ended. The open workspace and one with a running
    /// agent stay; they are looked at again after the next fetch.
    pub(crate) fn archive_ended_workspaces(&mut self, ended: &[Vanished]) {
        let current =
            lumen_common::paths::canonicalize(&self.ws.cwd).unwrap_or_else(|_| self.ws.cwd.clone());
        let mut archived = Vec::new();
        for entry in ended {
            let path = PathBuf::from(&entry.worktree);
            if path == current
                || self.running_agents_in(&path) > 0
                || self.worktree_running(&entry.worktree)
                || self.workspace_has_chat_work(&path)
            {
                continue;
            }
            let prefs = &mut self.ws.nav.list.prefs;
            prefs.pr_seen.remove(&entry.worktree);
            if prefs.archived.insert(entry.worktree.clone()) {
                archived.push(format!("#{}", entry.number));
            }
        }
        if !archived.is_empty() {
            self.save_nav_prefs();
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "review_loop.archive.done",
                &[("requests", crate::i18n::Arg::Str(&archived.join(", ")))],
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_final_states_end_a_request() {
        for state in ["MERGED", "closed", "Declined", "abandoned", "completed"] {
            assert!(has_ended(state), "{state}");
        }
        for state in ["OPEN", "draft", "opened", ""] {
            assert!(!has_ended(state), "{state}");
        }
    }

    #[test]
    fn the_open_workspace_is_never_archived() {
        let data = std::env::temp_dir().join(format!("lumen-archive-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let mut state = State::new_with_data_dir(data.clone());
        let current = lumen_common::paths::canonicalize(&state.ws.cwd)
            .unwrap_or_else(|_| state.ws.cwd.clone());
        let entry = |path: &std::path::Path, number| Vanished {
            root: current.clone(),
            worktree: path.to_string_lossy().into_owned(),
            number,
        };
        let other = current.join("finished-work");
        state.archive_ended_workspaces(&[entry(&current, 1), entry(&other, 2)]);
        let archived = &state.ws.nav.list.prefs.archived;
        assert!(archived.contains(other.to_string_lossy().as_ref()));
        assert!(!archived.contains(current.to_string_lossy().as_ref()));
        let _ = std::fs::remove_dir_all(data);
    }
}
