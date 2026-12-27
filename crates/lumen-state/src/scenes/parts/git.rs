//! Git: scenes for `lumen --scene <name>`.
//!
//! Only the Git owner edits this file. Add `("name", |state| state.scene_x())` rows to
//! [`SCENES`] and write the `impl State` helper below the table.

use super::super::SceneBuilder;
use crate::{DiffLayout, DiffSource, LineAuthor, LineKind, State};

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[
    ("light-settings-git-ai", |state| {
        state.scene_settings_git_ai(true, false)
    }),
    ("ko-settings-git-ai", |state| {
        state.scene_settings_git_ai(false, true)
    }),
    ("scm-diff-authors", |state| {
        state.scene_diff_authors(false, DiffLayout::Inline)
    }),
    ("light-scm-diff-authors", |state| {
        state.scene_diff_authors(true, DiffLayout::Inline)
    }),
    ("scm-diff-authors-split", |state| {
        state.scene_diff_authors(false, DiffLayout::Split)
    }),
    ("light-scm-diff-authors-split", |state| {
        state.scene_diff_authors(true, DiffLayout::Split)
    }),
];

impl State {
    /// The open diff with each changed line marked: the agent's, the user's and unknown ones.
    fn scene_diff_authors(&mut self, light: bool, layout: DiffLayout) {
        if light {
            self.set_theme(false);
        }
        let wide = layout == DiffLayout::Split;
        self.scene_scm_diff(layout, wide, false, DiffSource::Unstaged);
        let Some(diff) = self.scm.diff.as_mut() else {
            return;
        };
        let changed = diff
            .lines
            .iter()
            .enumerate()
            .filter(|(_, line)| matches!(line.kind, LineKind::Added | LineKind::Removed))
            .map(|(index, _)| index);
        let cycle = [
            LineAuthor::Agent,
            LineAuthor::Agent,
            LineAuthor::Human,
            LineAuthor::Agent,
            LineAuthor::Unknown,
        ];
        diff.authors = changed.zip(cycle.into_iter().cycle()).collect();
        diff.selected = None;
        self.diff_rebuild();
    }
    fn scene_settings_git_ai(&mut self, light: bool, ko: bool) {
        if light {
            self.set_theme(false);
        }
        if ko {
            self.set_language(crate::Lang::Ko);
        }
        self.show_settings_pane(crate::SettingsPane::Git);
    }
}
