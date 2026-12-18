use lumen_integrations::forge::{ForgeTask, MergeMethod, PrDetail, TaskKind};

use super::model::*;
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
fn task_filters_narrow_sources_kinds_and_states() {
    let (mut state, dir) = temp_state("tasks-filters");
    {
        let tasks = &mut state.forge.tasks;
        tasks.github.items = vec![
            ForgeTask {
                id: "1".into(),
                title: "Bug".into(),
                state: "OPEN".into(),
                url: String::new(),
                labels: vec!["bug".into()],
                assignee: String::new(),
                source: "github".into(),
                kind: TaskKind::Issue,
                number: Some(1),
            },
            ForgeTask {
                id: "#2".into(),
                title: "PR".into(),
                state: "MERGED".into(),
                url: String::new(),
                labels: Vec::new(),
                assignee: String::new(),
                source: "github".into(),
                kind: TaskKind::PullRequest,
                number: Some(2),
            },
        ];
        tasks.linear.items = vec![ForgeTask {
            id: "ENG-3".into(),
            title: "Linear task".into(),
            state: "Todo".into(),
            url: String::new(),
            labels: Vec::new(),
            assignee: String::new(),
            source: "linear".into(),
            kind: TaskKind::Issue,
            number: None,
        }];
    }
    assert_eq!(state.forge_tasks().visible_tasks().len(), 2);
    state.set_tasks_source(TaskSourceFilter::GitHub);
    assert_eq!(state.forge_tasks().visible_tasks().len(), 1);
    state.set_tasks_kind(TaskKindFilter::PullRequests);
    assert!(state.forge_tasks().visible_tasks().is_empty());
    state.set_tasks_state_filter(TaskStateFilter::All);
    settle(&mut state);
    assert_eq!(state.forge_tasks().visible_tasks().len(), 1);
    state.cycle_tasks_source();
    state.set_tasks_source(TaskSourceFilter::Linear);
    state.set_tasks_kind(TaskKindFilter::All);
    assert_eq!(state.forge_tasks().visible_tasks()[0].id, "ENG-3");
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

#[test]
fn pr_page_and_checks_panel_open_and_validate_selector() {
    let (mut state, dir) = temp_state("pr-open");
    state.open_forge_pr("  ");
    assert_eq!(state.center_tab(), CenterTab::Chat);
    state.open_forge_pr("12");
    assert_eq!(state.center_tab(), CenterTab::PullRequest);
    assert_eq!(state.forge_pr().selector, "12");
    settle(&mut state);
    assert!(state.forge_pr().detail.is_none());
    assert!(state.forge_pr().error.is_some());
    state.open_forge_checks("");
    assert!(!state.forge_checks().open);
    state.inspector_open = false;
    state.open_forge_checks("12");
    assert!(state.forge_checks().open);
    assert!(state.inspector_open);
    settle(&mut state);
    assert!(state.forge_checks().error.is_some());
    state.refresh_forge_checks();
    settle(&mut state);
    state.close_forge_checks();
    assert!(!state.forge_checks().open);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn comment_without_open_pr_is_refused() {
    let (mut state, dir) = temp_state("comment-none");
    state.forge_post_comment("hello");
    assert!(!state.has_running_tasks());
    assert_eq!(
        state.status.text(),
        "Open a pull request first (/forge pr-view <selector>) then comment"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn merge_method_cycles_through_all_strategies() {
    let (mut state, dir) = temp_state("merge-method");
    assert_eq!(state.forge_pr().merge_method, MergeMethod::Merge);
    state.cycle_forge_merge_method();
    assert_eq!(state.forge_pr().merge_method, MergeMethod::Squash);
    state.cycle_forge_merge_method();
    assert_eq!(state.forge_pr().merge_method, MergeMethod::Rebase);
    state.cycle_forge_merge_method();
    assert_eq!(state.forge_pr().merge_method, MergeMethod::Merge);
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
const STUB_GLAB: &str = r#"#!/bin/sh
case "$1" in
  --version) echo "glab 1.0";;
  api)
case "$2" in
  *merge_requests/12/notes*)
    echo '[{"author":{"name":"Bob"},"body":"Looks good","created_at":"2026-01-01T00:00:00Z","system":false}]';;
  *merge_requests/12*)
    echo '{"iid":12,"title":"GitLab MRs","state":"opened","web_url":"https://gitlab.com/acme/lumen/-/merge_requests/12","source_branch":"feat/glab","target_branch":"main","detailed_merge_status":"mergeable","description":"Adds glab support","author":{"name":"Alice"},"head_pipeline":{"id":9,"status":"success"}}';;
  *pipelines/9/jobs*)
    echo '[{"name":"test","stage":"verify","status":"success","web_url":"https://gitlab.com/j/1"}]';;
  *merge_requests*)
    echo '[{"iid":12,"title":"GitLab MRs","state":"opened","web_url":"https://gitlab.com/acme/lumen/-/merge_requests/12","source_branch":"feat/glab","target_branch":"main","detailed_merge_status":"mergeable","head_pipeline":{"id":9,"status":"success"}}]';;
  *issues*)
    echo '[{"iid":4,"title":"Crash","state":"opened","web_url":"https://gitlab.com/i/4","labels":["bug"]}]';;
  *) echo "unexpected api: $2" >&2; exit 1;;
esac;;
  mr)
case "$2" in
  merge) echo "Merged MR !12";;
  note) echo "ok";;
  *) echo "unexpected mr: $2" >&2; exit 1;;
esac;;
  *) echo "unexpected glab args: $*" >&2; exit 1;;
esac
"#;

#[cfg(unix)]
fn git_ok(dir: &std::path::Path, args: &[&str]) -> bool {
    let mut command = std::process::Command::new("git");
    crate::common::clear_git_env(&mut command);
    command
        .args(args)
        .current_dir(dir)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(unix)]
#[test]
fn gitlab_remote_uses_glab_for_pages_end_to_end() {
    use std::os::unix::fs::PermissionsExt;
    if let Some(dir) = std::env::var_os("LUMEN_STATE_GLAB_DIR") {
        let root = PathBuf::from(dir);
        let repo = root.join("repo");
        let mut state = State::new_with_data_dir(root.join("data"));
        state.set_workspace(&repo);
        state.refresh_forge_tasks();
        settle(&mut state);
        let tasks = state.forge_tasks().visible_tasks();
        assert!(
            tasks
                .iter()
                .any(|task| task.source == "gitlab" && task.title == "Crash"),
            "{tasks:?}"
        );
        assert!(
            tasks.iter().any(|task| task.source == "gitlab"
                && task.title == "GitLab MRs"
                && task.kind == TaskKind::PullRequest),
            "{tasks:?}"
        );
        assert!(
            !state
                .forge_tasks()
                .errors()
                .iter()
                .any(|line| line.starts_with("GitLab:")),
            "{:?}",
            state.forge_tasks().errors()
        );
        state.open_forge_pr("12");
        settle(&mut state);
        let detail = state.forge_pr().detail.clone();
        assert!(detail.is_some(), "{:?}", state.forge_pr().error);
        let detail = detail.unwrap_or_default();
        assert_eq!(detail.body, "Adds glab support");
        assert_eq!(detail.comments.len(), 1);
        assert_eq!(state.forge_pr().checks.len(), 1);
        state.open_forge_checks("12");
        settle(&mut state);
        assert_eq!(state.forge_checks().items.len(), 1);
        assert_eq!(state.forge_checks().items[0].conclusion, "SUCCESS");
        state.forge_post_comment("hello");
        settle(&mut state);
        assert!(state.forge_pr().action_error.is_none());
        return;
    }
    let root = std::env::temp_dir().join(format!("lumen-state-glab-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let bin = root.join("bin");
    let repo = root.join("repo");
    assert!(fs::create_dir_all(&bin).is_ok());
    assert!(fs::create_dir_all(&repo).is_ok());
    let glab = bin.join("glab");
    assert!(fs::write(&glab, STUB_GLAB).is_ok());
    let _ = fs::set_permissions(&glab, fs::Permissions::from_mode(0o755));
    assert!(git_ok(&repo, &["init", "-q"]));
    assert!(git_ok(
        &repo,
        &[
            "remote",
            "add",
            "origin",
            "https://gitlab.com/acme/lumen.git"
        ]
    ));
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut joined = std::ffi::OsString::from(&bin);
    joined.push(":");
    joined.push(&path);
    let exe = std::env::current_exe().unwrap_or_default();
    let output = std::process::Command::new(exe)
        .arg("--exact")
        .arg("forge_pages::tests::gitlab_remote_uses_glab_for_pages_end_to_end")
        .arg("--nocapture")
        .env("PATH", joined)
        .env("LUMEN_STATE_GLAB_DIR", &root)
        .output();
    let _ = fs::remove_dir_all(&root);
    match output {
        Ok(output) => assert!(
            output.status.success(),
            "glab child failed:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ),
        Err(err) => panic!("failed to spawn glab test process: {err}"),
    }
}
