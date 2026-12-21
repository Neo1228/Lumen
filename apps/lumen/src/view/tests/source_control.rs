//! The Source Control tab and the diff viewer in a rendered tree: every control is keyed, pressable
//! and reaches the state. Scenes carry fixed data, so no test reads a repository.

use super::*;
use crate::state::{ScmArea, ScmMenu};

const SIZE: (f32, f32) = (1568.0, 1005.0);

fn scene(name: &str, tag: &str) -> (TempDir, Runtime<State>) {
    let dir = temp_dir(tag);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    assert!(state.apply_scene(name), "unknown scene {name}");
    (dir, runtime_for(state, SIZE))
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
