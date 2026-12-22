use lumen_integrations::forge::PrDetail;

use crate::State;
use crate::types::CenterTab;

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_state(tag: &str) -> (State, PathBuf) {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "lumen-forge-pages-{tag}-{}-{n}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(&workspace);
    let _ = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&workspace)
        .status();
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&dir.join("workspace"));
    state.provider = "missing-provider".into();
    state.model = "missing-model".into();
    (state, dir)
}

fn settle(state: &mut State) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        state.tick();
        if !state.has_running_tasks() {
            return;
        }
        assert!(Instant::now() < deadline, "timed out settling forge tasks");
        std::thread::sleep(Duration::from_millis(4));
    }
}

#[test]
fn open_tasks_shows_page_and_loads_with_honest_missing_config_errors() {
    let (mut state, dir) = temp_state("tasks-open");
    state.open_tasks();
    assert_eq!(state.center_tab(), CenterTab::Tasks);
    assert!(state.forge_tasks().loaded_once);
    settle(&mut state);
    assert!(!state.forge_tasks().is_loading());
    let errors = state.forge_tasks().errors();
    assert!(
        errors.iter().any(|line| line.starts_with("Linear:")),
        "{errors:?}"
    );
    assert!(
        errors.iter().any(|line| line.starts_with("Jira:")),
        "{errors:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn merge_requires_a_second_confirmation_and_reports_failure() {
    let (mut state, dir) = temp_state("pr-merge");
    state.forge.pr.selector = "7".into();
    state.forge.pr.detail = Some(PrDetail {
        pr: lumen_integrations::forge::PrStatus {
            number: 7,
            title: "Merge me".into(),
            state: "OPEN".into(),
            url: String::new(),
            head_ref: "feat".into(),
            base_ref: "main".into(),
            mergeable: "MERGEABLE".into(),
            checks: "none".into(),
        },
        body: String::new(),
        author: "alice".into(),
        comments: Vec::new(),
        ..PrDetail::default()
    });
    state.confirm_forge_merge();
    assert!(state.forge_pr().confirm_merge);
    assert!(!state.has_running_tasks());
    state.confirm_forge_merge();
    assert!(!state.forge_pr().confirm_merge);
    assert!(state.has_running_tasks());
    settle(&mut state);
    assert!(state.forge_pr().action.is_none());
    assert!(
        state
            .forge_pr()
            .action_error
            .as_deref()
            .is_some_and(|err| err.contains("failed to spawn gh") || err.contains("gh failed")),
        "{:?}",
        state.forge_pr().action_error
    );
    let _ = fs::remove_dir_all(&dir);
}

fn editable(state: &mut State) {
    use lumen_integrations::forge::{CommentItem, PrStatus, Reviewer};
    state.forge.pr.selector = "7".into();
    state.forge.pr.detail = Some(PrDetail {
        pr: PrStatus {
            number: 7,
            title: "Old title".into(),
            state: "OPEN".into(),
            url: "https://github.com/acme/lumen/pull/7".into(),
            ..PrStatus::default()
        },
        body: "old body".into(),
        labels: vec!["bug".into()],
        assignees: vec!["ana".into()],
        reviewers: vec![Reviewer {
            name: "bo".into(),
            state: "REQUESTED".into(),
        }],
        comments: vec![CommentItem {
            author: "cy".into(),
            body: "hi".into(),
            url: "https://github.com/acme/lumen/pull/7#issuecomment-1".into(),
            ..CommentItem::default()
        }],
        ..PrDetail::default()
    });
}

#[test]
fn saving_an_untouched_editor_says_nothing_changed_and_runs_no_command() {
    use super::PrEditScope;
    let (mut state, dir) = temp_state("edit-nothing");
    editable(&mut state);
    state.pr_edit_open(PrEditScope::Labels);
    assert!(state.forge_pr_editor().is_some());
    state.pr_edit_save();
    assert!(!state.has_running_tasks());
    assert_eq!(
        state.forge_pr().action_error.as_deref(),
        Some(crate::i18n::tr("git.forge.pr.edit.nothing").as_str())
    );
    // A second press on the pencil closes the editor.
    state.pr_edit_open(PrEditScope::Labels);
    assert!(state.forge_pr_editor().is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn typing_in_the_editor_changes_the_field_and_escape_closes_it() {
    use super::{PrEditField, PrEditScope};
    use lumen_input::KeyInput;
    let (mut state, dir) = temp_state("edit-keys");
    editable(&mut state);
    state.pr_edit_open(PrEditScope::Description);
    assert!(state.pr_edit_key(&KeyInput::Text(" 2".into())));
    assert!(state.pr_edit_key(&KeyInput::Tab));
    assert_eq!(
        state.forge_pr_editor().map(|e| e.focus),
        Some(PrEditField::Body)
    );
    assert!(state.pr_edit_key(&KeyInput::Enter));
    assert!(state.pr_edit_key(&KeyInput::Text("more".into())));
    assert!(state.pr_edit_key(&KeyInput::Backspace));
    let editor = state.forge_pr_editor().expect("editor");
    assert_eq!(editor.title.text(), "Old title 2");
    assert_eq!(editor.body.text(), "old body\nmor");
    assert!(
        !state.has_running_tasks(),
        "Enter in the body must not save"
    );
    assert!(state.pr_edit_key(&KeyInput::Escape));
    assert!(state.forge_pr_editor().is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn trackers_and_unknown_hosts_cannot_be_edited() {
    use super::PrEditScope;
    let (mut state, dir) = temp_state("edit-unsupported");
    editable(&mut state);
    state.forge.pr.source = "linear".into();
    state.pr_edit_open(PrEditScope::Description);
    assert!(state.forge_pr_editor().is_none());
    state.forge.pr.source.clear();
    if let Some(detail) = state.forge.pr.detail.as_mut() {
        detail.pr.url = "https://forge.invalid/x/7".into();
    }
    state.pr_edit_open(PrEditScope::Description);
    assert!(state.forge_pr_editor().is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn reviewers_cannot_be_edited_on_an_issue() {
    use super::PrEditScope;
    use lumen_integrations::forge::TaskKind;
    let (mut state, dir) = temp_state("edit-issue");
    editable(&mut state);
    state.forge.pr.kind = TaskKind::Issue;
    state.pr_edit_open(PrEditScope::Reviewers);
    assert!(state.forge_pr_editor().is_none());
    state.pr_edit_open(PrEditScope::Assignees);
    assert!(state.forge_pr_editor().is_some());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_reaction_picker_opens_per_spot_and_closes_on_a_second_press() {
    use super::ReactSpot;
    let (mut state, dir) = temp_state("react-picker");
    editable(&mut state);
    state.pr_toggle_react_picker(ReactSpot::Body);
    assert_eq!(state.forge_pr().react_picker, Some(ReactSpot::Body));
    state.pr_toggle_react_picker(ReactSpot::Comment(0));
    assert_eq!(state.forge_pr().react_picker, Some(ReactSpot::Comment(0)));
    state.pr_toggle_react_picker(ReactSpot::Comment(0));
    assert!(state.forge_pr().react_picker.is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn host_reactions_land_on_the_description_comments_and_thread_comments() {
    use lumen_integrations::forge::{Reaction, ReviewThread, ThreadComment};
    let (mut state, dir) = temp_state("react-merge");
    editable(&mut state);
    let heart = |count| {
        vec![Reaction {
            content: "HEART".into(),
            count,
        }]
    };
    state.forge.pr.threads = vec![ReviewThread {
        id: "t".into(),
        comments: vec![ThreadComment {
            id: "77".into(),
            ..ThreadComment::default()
        }],
        ..ReviewThread::default()
    }];
    state.forge.pr.reactions = vec![
        ("https://github.com/acme/lumen/pull/7".into(), heart(2)),
        (
            "https://github.com/acme/lumen/pull/7#issuecomment-1".into(),
            heart(1),
        ),
        (
            "https://gitlab.invalid/g/p/-/merge_requests/7#note_77".into(),
            heart(3),
        ),
    ];
    // Nothing is applied before a read of this page has landed.
    state.merge_pr_reactions();
    assert!(state.forge_pr().body_reactions.is_empty());
    state.forge.pr.reactions_loaded = true;
    state.merge_pr_reactions();
    assert_eq!(state.forge_pr().body_reactions, heart(2));
    let detail = state.forge_pr().detail.as_ref().expect("detail");
    assert_eq!(detail.comments[0].reactions, heart(1));
    assert_eq!(state.forge_pr().threads[0].comments[0].reactions, heart(3));
    let _ = fs::remove_dir_all(&dir);
}
