//! The Source Control tab and the diff viewer in a rendered tree: every control is keyed, pressable
//! and reaches the state. Scenes carry fixed data, so no test reads a repository.

mod history;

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
fn a_stopped_commit_names_the_findings_and_cancel_closes_it() {
    let (_dir, mut runtime) = scene("scm-secrets", "scm-secrets-ui");
    runtime.pointer_move(0.0, 0.0);
    let lines = runtime.state().secret_stop().map(|stop| stop.lines());
    assert_eq!(
        lines.as_deref(),
        Some(
            [
                "crates/provider/src/backoff.rs:42 (github-token)".to_owned(),
                "deploy/notify.sh:7 (webhook-url)".to_owned(),
            ]
            .as_slice()
        )
    );
    assert!(is_pressable(&runtime, "scm.secrets.go"));
    click(&mut runtime, "scm.secrets.cancel");
    assert!(runtime.state().secret_stop().is_none());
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

#[test]
fn authorship_marks_are_named_and_the_filter_reaches_the_diff() {
    let (_dir, mut runtime) = scene("scm-diff-authors", "scm-authors");
    for row in 1..40 {
        for kind in ["agent", "mine", "unknown"] {
            let key = format!("scm.diff.row.{row}|author.{kind}.new");
            if first_key(&runtime, &key).is_some() {
                assert!(
                    crate::view::widgets::tooltip::label(runtime.state(), &key).is_some(),
                    "{key} has no tooltip"
                );
            }
        }
    }
    for kind in ["agent", "mine", "unknown"] {
        assert!(
            (1..40).any(|row| first_key(
                &runtime,
                &format!("scm.diff.row.{row}|author.{kind}.new")
            )
            .is_some()),
            "no {kind} marker"
        );
    }
    click(&mut runtime, "scm.diff.author-filter.mine");
    assert_eq!(
        runtime.state().diff().map(|d| d.author_filter),
        Some(crate::state::AuthorFilter::Human)
    );

    let (_dir, runtime) = scene("scm-diff-inline", "scm-no-authors");
    assert!(
        first_key(&runtime, "scm.diff.author-filter.").is_none(),
        "a diff with nothing known shows no authorship controls"
    );
}
