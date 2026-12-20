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

