//! The Source Control tab and the diff viewer in a rendered tree: every control is keyed, pressable
//! and reaches the state. Scenes carry fixed data, so no test reads a repository.

use super::*;
use crate::state::{DiffLayout, InspectorTab, ScmArea, ScmMenu};

const SIZE: (f32, f32) = (1568.0, 1005.0);

fn scene(name: &str, tag: &str) -> (TempDir, Runtime<State>) {
    let dir = temp_dir(tag);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    assert!(state.apply_scene(name), "unknown scene {name}");
    (dir, runtime_for(state, SIZE))
}

#[test]
fn scenes_have_unique_keys() {
    for name in [
        "scm",
        "scm-menu",
        "scm-base",
        "scm-confirm",
        "scm-diff-split",
        "scm-diff-inline",
        "scm-diff-note",
        "scm-tree",
        "scm-wrap",
        "scm-full",
        "scm-conflict",
    ] {
        let dir = temp_dir("scm-keys");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        assert!(state.apply_scene(name));
        assert_unique_keys(name, state);
    }
}

#[test]
fn activity_bar_switches_tabs() {
    let (_dir, mut runtime) = scene("scm", "scm-tabs");
    assert_eq!(runtime.state().inspector_tab(), InspectorTab::SourceControl);
    click(&mut runtime, "inspector.tab.files");
    assert_eq!(runtime.state().inspector_tab(), InspectorTab::Files);
    click(&mut runtime, "inspector.tab.source-control");
    assert_eq!(runtime.state().inspector_tab(), InspectorTab::SourceControl);
    assert!(first_key(&runtime, "scm.primary").is_some());
}

#[test]
fn sections_collapse_and_list_every_file() {
    let (_dir, mut runtime) = scene("scm", "scm-sections");
    let rows = |r: &Runtime<State>| r.state().scm_rows().len();
    let before = rows(&runtime);
    assert!(first_key(&runtime, "scm.row.Staged.").is_some());
    click(&mut runtime, "scm.section.Staged");
    assert!(runtime.state().scm().menu().is_none());
    assert_eq!(rows(&runtime), before - 3, "the staged files fold away");
    assert!(first_key(&runtime, "scm.row.Staged.").is_none());
    click(&mut runtime, "scm.section.Staged");
    assert_eq!(rows(&runtime), before);
}

#[test]
fn the_commit_button_and_its_menu_are_pressable() {
    let (_dir, mut runtime) = scene("scm", "scm-menu-click");
    assert!(is_pressable(&runtime, "scm.primary"));
    click(&mut runtime, "scm.chevron");
    assert_eq!(runtime.state().scm().menu(), Some(ScmMenu::Commit));
    // Remote actions are pressable; a commit blocked by a conflict is not.
    assert!(is_pressable(&runtime, "scm.menu.Fetch"));
    assert!(!is_pressable(&runtime, "scm.menu.CommitPush"));
    // A click anywhere else closes it.
    click(&mut runtime, "scm.menu.scrim");
    assert!(runtime.state().scm().menu().is_none());
}

#[test]
fn base_picker_lists_branches_and_picks_one() {
    let (_dir, mut runtime) = scene("scm", "scm-base-click");
    click(&mut runtime, "scm.overflow");
    click(&mut runtime, "scm.overflow.base");
    assert_eq!(runtime.state().scm().menu(), Some(ScmMenu::BaseRef));
    assert!(first_key(&runtime, "scm.field.filter").is_some());
    assert!(first_key(&runtime, "scm.base.main").is_some());
    click(&mut runtime, "scm.base.main");
    assert_eq!(runtime.state().scm_base(), Some("main"));
    assert!(runtime.state().scm().menu().is_none());
}

#[test]
fn discard_asks_first_and_cancel_keeps_the_files() {
    let (_dir, mut runtime) = scene("scm", "scm-discard");
    runtime.pointer_move(0.0, 0.0);
    click(&mut runtime, "scm.section.Changes|discard-all");
    assert!(
        runtime.state().scm().confirm().is_some(),
        "the first click only asks"
    );
    assert!(is_pressable(&runtime, "scm.confirm.go"));
    click(&mut runtime, "scm.confirm.cancel");
    assert!(runtime.state().scm().confirm().is_none());
    assert_eq!(
        runtime
            .state()
            .scm_snapshot()
            .map(|s| s.count(ScmArea::Changes)),
        Some(3)
    );
}

#[test]
fn hovering_a_row_shows_its_actions() {
    let (_dir, mut runtime) = scene("scm", "scm-hover");
    let key = first_key(&runtime, "scm.row.Changes.").expect("a changes row");
    assert!(first_key(&runtime, &format!("{key}|stage")).is_none());
    runtime.state_mut().set_hover(Some(key.clone()));
    runtime.frame(0.0);
    assert!(first_key(&runtime, &format!("{key}|stage")).is_some());
    assert!(first_key(&runtime, &format!("{key}|discard")).is_some());
}

#[test]
fn the_notes_shelf_folds_and_sends() {
    let (_dir, mut runtime) = scene("scm", "scm-shelf");
    assert!(first_key(&runtime, "scm.note.1").is_some());
    click(&mut runtime, "scm.notes.toggle");
    assert!(first_key(&runtime, "scm.note.1").is_none());
    assert!(is_pressable(&runtime, "scm.notes.send"));
}

#[test]
fn diff_toolbar_toggles_layout_and_walks_changes() {
    let (_dir, mut runtime) = scene("scm-diff-split", "scm-diff-bar");
    assert_eq!(
        runtime.state().diff().map(|d| d.layout),
        Some(DiffLayout::Split)
    );
    click(&mut runtime, "scm.diff.layout");
    assert_eq!(
        runtime.state().diff().map(|d| d.layout),
        Some(DiffLayout::Inline)
    );
    let at = runtime.state().diff().and_then(|d| d.change_position());
    click(&mut runtime, "scm.diff.next");
    assert_ne!(runtime.state().diff().and_then(|d| d.change_position()), at);
    click(&mut runtime, "scm.diff.prev");
    click(&mut runtime, "scm.diff.back");
    assert!(runtime.state().diff().is_none());
    assert!(first_key(&runtime, "scm.primary").is_some());
}

#[test]
fn diff_rows_offer_note_buttons_and_hunk_actions() {
    let (_dir, mut runtime) = scene("scm-diff-split", "scm-diff-rows");
    assert!(first_key(&runtime, "scm.diff.hunk.0|stage-hunk").is_some());
    assert!(first_key(&runtime, "scm.diff.hunk.0|discard-hunk").is_some());
    let row = first_key(&runtime, "scm.diff.row.").expect("a code row");
    runtime.state_mut().set_hover(Some(row.clone()));
    runtime.frame(0.0);
    let add = first_key(&runtime, &format!("{row}|add-note")).expect("the + appears on hover");
    click(&mut runtime, &add);
    assert!(runtime.state().diff().is_some_and(|d| d.draft.is_some()));
    assert!(first_key(&runtime, "scm.note.add").is_some());
    click(&mut runtime, "scm.note.cancel");
    assert!(runtime.state().diff().is_some_and(|d| d.draft.is_none()));
}

#[test]
fn staged_diff_offers_unstage_for_the_hunk() {
    let dir = temp_dir("scm-staged-diff");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    assert!(state.apply_scene("scm-diff-staged"));
    let runtime = runtime_for(state, SIZE);
    assert!(first_key(&runtime, "scm.diff.hunk.0|unstage-hunk").is_some());
    assert!(first_key(&runtime, "scm.diff.hunk.0|stage-hunk").is_none());
}

#[test]
fn diff_toolbar_wraps_and_shows_the_whole_file() {
    let (_dir, mut runtime) = scene("scm-diff-split", "scm-diff-wrap-ui");
    assert!(first_key(&runtime, "scm.diff.wrap").is_some());
    click(&mut runtime, "scm.diff.wrap");
    assert!(runtime.state().diff().is_some_and(|d| d.wrap));
    click(&mut runtime, "scm.diff.full-file");
    assert!(runtime.state().diff().is_some_and(|d| d.full_file));
}

#[test]
fn full_file_scene_folds_unchanged_lines_and_expands_on_click() {
    let (_dir, mut runtime) = scene("scm-full", "scm-full-ui");
    let fold = first_key(&runtime, "scm.diff.fold.").expect("a folded unchanged region");
    let before = runtime.state().diff().map_or(0, |d| {
        d.rows
            .iter()
            .filter(|r| matches!(r, crate::state::DiffRow::Fold(..)))
            .count()
    });
    click(&mut runtime, &fold);
    let after = runtime.state().diff().map_or(0, |d| {
        d.rows
            .iter()
            .filter(|r| matches!(r, crate::state::DiffRow::Fold(..)))
            .count()
    });
    assert_eq!(after, before - 1, "clicking a fold row expands it");
}

#[test]
fn wrap_scene_shows_wrapped_rows() {
    let (_dir, mut runtime) = scene("scm-wrap", "scm-wrap-ui");
    // The first frame reports the column width; the next tick lays the wrapped rows out.
    runtime.state_mut().tick();
    runtime.frame(0.0);
    assert!(runtime.state().diff().is_some_and(|d| d.wrap));
    let rows = runtime.state().diff().map_or(0.0, |d| {
        (0..d.rows.len())
            .map(|i| d.row_height(i))
            .fold(0.0, f32::max)
    });
    assert!(
        rows > crate::state::LINE_H * 1.5,
        "the long line wrapped into several rows: {rows}"
    );
}

#[test]
fn tree_toggle_shows_directories_and_collapses_them() {
    let (_dir, mut runtime) = scene("scm", "scm-tree-ui");
    assert!(first_key(&runtime, "scm.row.Staged.").is_some());
    click(&mut runtime, "scm.tree");
    assert!(runtime.state().scm().tree_mode());
    assert!(first_key(&runtime, "scm.dir.").is_some());
    let dir = first_key(&runtime, "scm.dir.").expect("a directory row");
    click(&mut runtime, &dir);
    assert!(runtime.state().scm_rows().iter().any(|r| matches!(
        r,
        crate::state::ScmRow::Dir {
            collapsed: true,
            ..
        }
    )));
    click(&mut runtime, "scm.tree");
    assert!(!runtime.state().scm().tree_mode());
    assert!(first_key(&runtime, "scm.dir.").is_none());
}

#[test]
fn conflict_scene_has_back_and_three_accept_actions() {
    let (_dir, mut runtime) = scene("scm-conflict", "scm-conflict-ui");
    assert!(first_key(&runtime, "scm.conflict.0|ours").is_some());
    assert!(first_key(&runtime, "scm.conflict.0|theirs").is_some());
    assert!(first_key(&runtime, "scm.conflict.0|both").is_some());
    assert!(is_pressable(&runtime, "scm.conflict.0|ours"));
    click(&mut runtime, "scm.conflict.back");
    assert!(runtime.state().conflict().is_none());
    assert!(first_key(&runtime, "scm.primary").is_some());
}

#[test]
fn ai_commit_button_is_in_the_commit_block() {
    let (_dir, runtime) = scene("scm", "scm-ai-ui");
    assert!(first_key(&runtime, "scm.ai-commit").is_some());
    assert!(is_pressable(&runtime, "scm.ai-commit"));
}

#[test]
fn the_scope_menu_lists_scopes_and_commits_and_narrows_the_list() {
    let (_dir, mut runtime) = scene("scm-scope-menu", "scm-scope-menu");
    assert_eq!(runtime.state().scm().menu(), Some(ScmMenu::Scope));
    for key in [
        "scm.scope",
        "scm.scope.all",
        "scm.scope.uncommitted",
        "scm.scope.last",
        "scm.scope.older",
    ] {
        assert!(first_key(&runtime, key).is_some(), "{key} missing");
    }
    click(&mut runtime, "scm.scope.uncommitted");
    assert!(runtime.state().scm().menu().is_none());
    assert_eq!(
        runtime.state().scm_scope(),
        &crate::state::ChangeScope::Uncommitted
    );
    // The clear button brings every change back.
    assert!(first_key(&runtime, "scm.scope.clear").is_some());
    click(&mut runtime, "scm.scope.clear");
    assert_eq!(runtime.state().scm_scope(), &crate::state::ChangeScope::All);
    assert!(first_key(&runtime, "scm.scope.clear").is_none());
}
