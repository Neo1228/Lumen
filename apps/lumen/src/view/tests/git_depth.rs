//! History, stashes, branches, bulk selection, recovery, the unfinished-operation banner and the
//! pull-request dialog in a rendered tree: every control is keyed, pressable and reaches the
//! state. Scenes carry fixed data, so no test reads a repository.

use super::*;
use crate::state::{DepthConfirm, PrField, ScmView};

const SIZE: (f32, f32) = (1568.0, 1005.0);

const SCENE_NAMES: &[&str] = &[
    "scm-history",
    "scm-commit",
    "scm-stashes",
    "scm-branches",
    "scm-branches-confirm",
    "scm-bulk",
    "scm-recovery",
    "scm-operation",
    "scm-pr",
    "scm-pr-done",
    "light-scm-history",
    "light-scm-pr",
];

fn scene(name: &str, tag: &str) -> (TempDir, Runtime<State>) {
    let dir = temp_dir(tag);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    assert!(state.apply_scene(name), "unknown scene {name}");
    (dir, runtime_for(state, SIZE))
}

#[test]
fn depth_scenes_have_unique_keys() {
    for name in SCENE_NAMES {
        let dir = temp_dir("git-depth-keys");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        assert!(state.apply_scene(name), "unknown scene {name}");
        assert_unique_keys(name, state);
    }
}

#[test]
fn every_catalog_id_the_depth_views_use_exists() {
    let sources = [
        include_str!("../inspector/source_control_bulk.rs"),
        include_str!("../inspector/source_control_history.rs"),
        include_str!("../inspector/source_control_pr.rs"),
        include_str!("../inspector/source_control_refs.rs"),
        include_str!("../inspector/source_control_menus.rs"),
        include_str!("../inspector/diff.rs"),
    ];
    let mut missing = Vec::new();
    for source in sources {
        for part in source.split('"') {
            let looks_like_id = (part.starts_with("git.") || part.starts_with("inspector.diff."))
                && part.len() < 48
                && part
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c == '.' || c == '_');
            if looks_like_id && crate::state::i18n::lookup(part).is_none() {
                missing.push(part.to_owned());
            }
        }
    }
    missing.sort();
    missing.dedup();
    assert!(missing.is_empty(), "catalog ids missing: {missing:?}");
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
fn history_rows_open_the_commit_page_and_back() {
    let (_dir, mut runtime) = scene("scm-history", "git-history");
    let key = first_key(&runtime, "scm.commit.").expect("a commit row");
    assert!(runtime.state().scm_depth().selected_commit().is_none());
    assert!(is_pressable(&runtime, &key));
    click(&mut runtime, &key);
    assert!(runtime.state().scm_depth().selected_commit().is_some());
    assert!(first_key(&runtime, "scm.commit.back").is_some());
    click(&mut runtime, "scm.commit.back");
    assert!(runtime.state().scm_depth().selected_commit().is_none());
}

#[test]
fn the_commit_page_lists_its_files_and_copies_the_hash() {
    let (_dir, runtime) = scene("scm-commit", "git-commit");
    for index in 0..4 {
        let key = format!("scm.commit.file.{index}");
        assert!(is_pressable(&runtime, &key), "{key}");
    }
    assert!(is_pressable(&runtime, "scm.commit.copy"));
    let text = runtime.tree_text();
    assert!(text.contains("docs/retry-settings.md") || text.contains("retry-settings.md"));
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
fn rows_show_a_checkbox_while_files_are_selected() {
    let (_dir, runtime) = scene("scm-bulk", "git-bulk-box");
    assert!(
        first_key(
            &runtime,
            "scm.row.Changes.crates/provider/src/retry.rs|select"
        )
        .is_some()
    );
    assert!(first_key(&runtime, "scm.row.Staged.docs/retry.md|select").is_some());
}

#[test]
fn recovery_card_offers_pull_force_and_the_agent() {
    let (_dir, mut runtime) = scene("scm-recovery", "git-recovery");
    for action in ["Pull", "ForcePush", "FixWithAi"] {
        assert!(
            is_pressable(&runtime, &format!("scm.recover.{action}")),
            "{action}"
        );
    }
    click(&mut runtime, "scm.recovery.dismiss");
    assert!(runtime.state().scm_depth().recovery().is_none());
    assert!(first_key(&runtime, "scm.recover.").is_none());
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

#[test]
fn a_created_pull_request_shows_its_link() {
    let (_dir, runtime) = scene("scm-pr-done", "git-pr-done");
    assert!(first_key(&runtime, "scm.pr.done").is_some());
    assert!(is_pressable(&runtime, "scm.pr.copy"));
    // Creating again is blocked.
    assert!(!is_pressable(&runtime, "scm.pr.create"));
}

#[test]
fn the_commit_menu_lists_the_depth_actions() {
    let (_dir, mut runtime) = scene("scm", "git-menu");
    click(&mut runtime, "scm.chevron");
    for action in ["Stash", "UndoCommit", "RebaseBase", "CreatePr"] {
        assert!(
            is_pressable(&runtime, &format!("scm.menu.{action}")),
            "{action}"
        );
    }
}

#[test]
fn depth_views_render_in_korean_without_raw_ids() {
    for name in [
        "scm-history",
        "scm-stashes",
        "scm-branches",
        "scm-pr",
        "scm-recovery",
    ] {
        let dir = temp_dir("git-depth-ko");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.set_language(crate::state::Lang::Ko);
        assert!(state.apply_scene(name));
        let runtime = runtime_for(state, SIZE);
        let text = runtime.tree_text();
        assert!(
            !text.contains("git.pr.") && !text.contains("git.stash."),
            "{name}"
        );
    }
}
