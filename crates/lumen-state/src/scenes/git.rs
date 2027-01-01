//! Source control, diff and forge scenes.

use super::*;

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[
    ("forge-tasks", |state| state.scene_forge_tasks()),
    ("forge-pr", |state| state.scene_forge_pr()),
    ("forge-pr-files", |state| state.scene_forge_pr_files()),
    ("light-forge-pr-files", |state| {
        state.set_theme(false);
        state.scene_forge_pr_files();
    }),
    ("forge-pr-files-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_forge_pr_files();
    }),
    ("forge-pr-conversation", |state| {
        state.scene_forge_pr_files();
        state.forge.pr.tab = crate::PrTab::Conversation;
    }),
    ("forge-checks", |state| {
        state.scene_forge_tasks();
        state.scene_forge_checks();
    }),
    ("light-forge-tasks", |state| {
        state.set_theme(false);
        state.scene_forge_tasks();
    }),
    ("ko-forge-tasks", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_forge_tasks();
    }),
    ("light-forge-pr", |state| {
        state.set_theme(false);
        state.scene_forge_pr();
    }),
    ("approval-diff", |state| state.scene_approval_diff()),
    ("scm", |state| state.scene_scm_panel()),
    ("scm-light", |state| {
        state.set_theme(false);
        state.scene_scm_panel();
    }),
    ("scm-live", |state| state.scene_scm_live(false)),
    ("scm-live-diff", |state| state.scene_scm_live(true)),
    ("scm-menu", |state| state.scene_scm_menu()),
    ("scm-turn", |state| state.scene_scm_turn()),
    ("scm-base", |state| state.scene_scm_base_picker()),
    ("scm-confirm", |state| state.scene_scm_confirm()),
    ("scm-secrets", |state| state.scene_scm_secrets()),
    ("light-scm-secrets", |state| {
        state.set_theme(false);
        state.scene_scm_secrets();
    }),
    ("scm-secrets-de", |state| {
        state.set_language(crate::Lang::De);
        state.scene_scm_secrets();
    }),
    ("scm-tree", |state| state.scene_scm_tree()),
    ("scm-wrap", |state| state.scene_scm_wrap()),
    ("scm-full", |state| state.scene_scm_full()),
    ("scm-conflict", |state| state.scene_scm_conflict()),
    ("scm-diff-split", |state| {
        state.scene_scm_diff(DiffLayout::Split, true, false, DiffSource::Unstaged);
    }),
    ("scm-diff-inline", |state| {
        state.scene_scm_diff(DiffLayout::Inline, false, false, DiffSource::Unstaged);
    }),
    ("scm-diff-note", |state| {
        state.scene_scm_diff(DiffLayout::Split, true, true, DiffSource::Unstaged);
    }),
    ("scm-diff-staged", |state| {
        state.scene_scm_diff(DiffLayout::Split, true, false, DiffSource::Staged);
    }),
    ("blame-commit", |state| state.scene_blame_commit()),
    ("light-scm-menu", |state| {
        state.set_theme(false);
        state.scene_scm_menu();
    }),
    ("light-scm-confirm", |state| {
        state.set_theme(false);
        state.scene_scm_confirm();
    }),
    ("light-scm-diff-split", |state| {
        state.set_theme(false);
        state.scene_scm_diff(DiffLayout::Split, true, false, DiffSource::Unstaged);
    }),
    // ---- git depth scenes (history, commit, stashes, branches, bulk, recovery, PR) ----
    ("scm-history", |state| state.scene_scm_history()),
    ("scm-scope-menu", |state| state.scene_scm_scope_menu()),
    ("scm-scope-commit", |state| state.scene_scm_scope_commit()),
    ("scm-scope-range", |state| state.scene_scm_scope_range()),
    ("light-scm-scope-menu", |state| {
        state.set_theme(false);
        state.scene_scm_scope_menu();
    }),
    ("scm-scope-menu-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_scm_scope_menu();
    }),
    ("scm-commit", |state| state.scene_scm_commit()),
    ("scm-history-loading", |state| {
        state.scene_scm_unloaded(crate::ScmView::History, false);
    }),
    ("scm-history-failed", |state| {
        state.scene_scm_unloaded(crate::ScmView::History, true);
    }),
    ("scm-stashes-loading", |state| {
        state.scene_scm_unloaded(crate::ScmView::Stashes, false);
    }),
    ("scm-stashes-failed", |state| {
        state.scene_scm_unloaded(crate::ScmView::Stashes, true);
    }),
    ("scm-branches-loading", |state| {
        state.scene_scm_unloaded(crate::ScmView::Branches, false);
    }),
    ("scm-branches-failed", |state| {
        state.scene_scm_unloaded(crate::ScmView::Branches, true);
    }),
    ("scm-commit-failed", |state| state.scene_scm_commit_failed()),
    ("forge-checks-failed", |state| {
        state.scene_forge_tasks();
        state.scene_forge_checks();
        state.scene_forge_checks_failed();
    }),
    ("forge-projects-failed", |state| {
        state.scene_forge_projects_failed();
    }),
    ("forge-projects-edit-failed", |state| {
        state.scene_forge_projects_edit_failed();
    }),
    ("scm-stashes", |state| state.scene_scm_stashes()),
    ("scm-branches", |state| state.scene_scm_branches()),
    ("scm-branches-confirm", |state| {
        state.scene_scm_branches_confirm()
    }),
    ("scm-bulk", |state| state.scene_scm_bulk()),
    ("scm-recovery", |state| state.scene_scm_recovery()),
    ("scm-operation", |state| state.scene_scm_operation()),
    ("scm-operation-found", |state| {
        state.scene_scm_operation_found();
    }),
    ("scm-pr", |state| state.scene_scm_pr()),
    ("scm-pr-done", |state| state.scene_scm_pr_done()),
    ("light-scm-history", |state| {
        state.set_theme(false);
        state.scene_scm_history();
    }),
    ("light-scm-pr", |state| {
        state.set_theme(false);
        state.scene_scm_pr();
    }),
    ("centre-diff", |state| {
        state.scene_scm_diff(DiffLayout::Inline, false, false, DiffSource::Unstaged);
    }),
    ("editor-blame", |state| {
        state.scene_editor_minimap_blame(true)
    }),
    ("scm-image-diff", |state| state.scene_scm_image_diff(0)),
    ("scm-image-diff-onion", |state| {
        state.scene_scm_image_diff(1)
    }),
    ("scm-image-diff-swipe", |state| {
        state.scene_scm_image_diff(2)
    }),
    ("split-chat-diff", |state| state.scene_split_chat_diff()),
    ("split-chat-editable-diff", |state| {
        state.scene_split_chat_editable_diff();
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
    /// The chat on the left and the all-changes diff in its own pane on the right.
    pub(super) fn scene_split_chat_diff(&mut self) {
        let source = DiffSource::All(Box::new(DiffSource::Unstaged));
        self.scene_scm_diff(DiffLayout::Inline, false, false, source);
        self.split_tab_by_key("tab.diff", SplitAxis::Horizontal);
    }

    /// The chat on the left and one file's unstaged diff, with line selection, on the right.
    pub(super) fn scene_split_chat_editable_diff(&mut self) {
        self.scene_scm_diff(DiffLayout::Inline, false, false, DiffSource::Unstaged);
        self.split_tab_by_key("tab.diff", SplitAxis::Horizontal);
        self.diff_rebuild();
    }

    /// The open diff with each changed line marked: the agent's, the user's and unknown ones.
    pub(super) fn scene_diff_authors(&mut self, light: bool, layout: DiffLayout) {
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
}
