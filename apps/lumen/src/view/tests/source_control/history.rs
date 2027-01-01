//! History, stashes, branches, bulk selection, recovery, the unfinished-operation banner and the
//! pull-request dialog in a rendered tree: every control is keyed, pressable and reaches the
//! state. Scenes carry fixed data, so no test reads a repository.

use super::super::*;
use crate::state::{DepthConfirm, PrField, ScmView};

const SIZE: (f32, f32) = (1568.0, 1005.0);

fn scene(name: &str, tag: &str) -> (TempDir, Runtime<State>) {
    let dir = temp_dir(tag);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    assert!(state.apply_scene(name), "unknown scene {name}");
    (dir, runtime_for(state, SIZE))
}

#[test]
fn the_overflow_menu_changes_the_view() {
    let (_dir, mut runtime) = scene("scm", "git-switch");
    assert_eq!(runtime.state().scm_depth().view(), ScmView::Changes);
    for (slug, view) in [
        ("history", ScmView::History),
        ("stashes", ScmView::Stashes),
        ("branches", ScmView::Branches),
    ] {
        click(&mut runtime, "scm.overflow");
        let key = format!("scm.overflow.{slug}");
        assert!(is_pressable(&runtime, &key), "{key}");
        click(&mut runtime, &key);
        assert_eq!(runtime.state().scm_depth().view(), view);
    }
    assert!(is_pressable(&runtime, "scm.view.back"));
    click(&mut runtime, "scm.view.back");
    assert_eq!(runtime.state().scm_depth().view(), ScmView::Changes);
    assert!(
        first_key(&runtime, "scm.primary").is_some(),
        "the commit box is back"
    );
}

#[test]
fn stash_rows_apply_pop_and_ask_before_dropping() {
    let (_dir, mut runtime) = scene("scm-stashes", "git-stash");
    for action in ["apply", "pop", "drop"] {
        assert!(
            is_pressable(&runtime, &format!("scm.stash.0|{action}")),
            "{action}"
        );
    }
    assert!(is_pressable(&runtime, "scm.stash.push"));
    click(&mut runtime, "scm.stash.1|drop");
    assert_eq!(
        runtime.state().scm_depth().confirm(),
        Some(&DepthConfirm::DropStash(1))
    );
    assert!(first_key(&runtime, "scm.dconfirm.go").is_some());
    click(&mut runtime, "scm.dconfirm.cancel");
    assert!(runtime.state().scm_depth().confirm().is_none());
}

#[test]
fn branches_list_create_and_confirm_delete() {
    let (_dir, mut runtime) = scene("scm-branches", "git-branches");
    assert!(first_key(&runtime, "scm.branch.main").is_some());
    assert!(first_key(&runtime, "scm.branch.origin/main").is_some());
    click(&mut runtime, "scm.branch.new");
    assert!(runtime.state().scm_depth().branch_edit().is_some());
    assert!(is_pressable(&runtime, "scm.branch.commit"));
    assert!(is_pressable(&runtime, "scm.branch.cancel"));
    click(&mut runtime, "scm.branch.cancel");
    assert!(runtime.state().scm_depth().branch_edit().is_none());

    let (_dir, mut runtime) = scene("scm-branches-confirm", "git-branches-confirm");
    assert!(first_key(&runtime, "scm.dconfirm.go").is_some());
    click(&mut runtime, "scm.dconfirm.scrim");
    // The scrim does not confirm: the deletion still waits.
    assert!(runtime.state().scm_depth().confirm().is_some());
    click(&mut runtime, "scm.dconfirm.cancel");
    assert!(runtime.state().scm_depth().confirm().is_none());
}

#[test]
fn the_bulk_bar_acts_on_the_selection() {
    let (_dir, mut runtime) = scene("scm-bulk", "git-bulk");
    assert_eq!(runtime.state().scm_depth().selection_len(), 3);
    for key in ["scm.bulk.stage", "scm.bulk.discard", "scm.bulk.clear"] {
        assert!(is_pressable(&runtime, key), "{key}");
    }
    // Nothing selected is staged, so there is nothing to unstage.
    assert!(!is_pressable(&runtime, "scm.bulk.unstage"));
    click(&mut runtime, "scm.bulk.discard");
    assert_eq!(
        runtime.state().scm_depth().confirm(),
        Some(&DepthConfirm::DiscardSelection)
    );
    click(&mut runtime, "scm.dconfirm.cancel");
    click(&mut runtime, "scm.bulk.clear");
    assert_eq!(runtime.state().scm_depth().selection_len(), 0);
    assert!(first_key(&runtime, "scm.bulk").is_none());
}

#[test]
fn the_operation_banner_blocks_continue_while_conflicts_remain() {
    let (_dir, runtime) = scene("scm-operation", "git-operation");
    assert!(first_key(&runtime, "scm.op").is_some());
    // The scene has a conflicted file.
    assert!(!is_pressable(&runtime, "scm.op.continue"));
    assert!(is_pressable(&runtime, "scm.op.skip"));
    assert!(is_pressable(&runtime, "scm.op.abort"));
}

/// Nobody is known to have started it: the one button says that the person did.
#[test]
fn an_operation_that_was_not_started_here_offers_no_step() {
    let (_dir, runtime) = scene("scm-operation-found", "git-operation-found");
    assert!(first_key(&runtime, "scm.op").is_some());
    assert!(is_pressable(&runtime, "scm.op.mine"));
    for step in ["continue", "skip", "abort"] {
        let key = format!("scm.op.{step}");
        assert!(first_key(&runtime, &key).is_none(), "{key}");
    }
}

#[test]
fn the_pull_request_dialog_edits_and_closes() {
    let (_dir, mut runtime) = scene("scm-pr", "git-pr");
    assert!(is_pressable(&runtime, "scm.pr.create"));
    assert!(is_pressable(&runtime, "scm.pr.regenerate"));
    assert!(runtime.state().scm_depth().pr().is_some_and(|d| d.draft));
    click(&mut runtime, "scm.pr.draft");
    assert!(runtime.state().scm_depth().pr().is_some_and(|d| !d.draft));
    // The reviewers box takes over the single-line field.
    click(&mut runtime, "scm.pr.reviewers");
    assert_eq!(
        runtime.state().scm_depth().pr().map(|d| d.active),
        Some(PrField::Reviewers)
    );
    assert!(first_key(&runtime, "scm.pr.title").is_some());
    click(&mut runtime, "scm.pr.close");
    assert!(runtime.state().scm_depth().pr().is_none());
    assert!(first_key(&runtime, "scm.primary").is_some());
}
