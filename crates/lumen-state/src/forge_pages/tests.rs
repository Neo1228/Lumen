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
                ..ForgeTask::default()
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
                ..ForgeTask::default()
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
            ..ForgeTask::default()
        }];
    }
    state.set_tasks_source(TaskSourceFilter::All);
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
        state.set_tasks_source(TaskSourceFilter::GitLab);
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

#[cfg(unix)]
const STUB_GH_MULTI: &str = r#"#!/bin/sh
if [ "$1" = "--version" ]; then echo "gh 2.0"; exit 0; fi
if [ "$1" = "api" ] && [ "$2" = "user" ]; then echo '{"login":"mira"}'; exit 0; fi
if [ "$1" = "pr" ] && [ "$2" = "list" ]; then
  repo=$(basename "$(pwd)")
  case "$repo" in
    repo1) echo '[{"number":1,"title":"First PR","state":"OPEN","url":"https://github.com/acme/repo1/pull/1","headRefName":"a","baseRefName":"main","mergeable":"MERGEABLE","statusCheckRollup":[],"author":{"login":"mira"},"assignees":[],"labels":[],"reviewRequests":[],"latestReviews":[],"reviewDecision":"","isDraft":false,"updatedAt":"2026-12-19T10:00:00Z","mergeStateStatus":"CLEAN"}]';;
    repo2) echo '[{"number":2,"title":"Second PR","state":"OPEN","url":"https://github.com/acme/repo2/pull/2","headRefName":"b","baseRefName":"main","mergeable":"MERGEABLE","statusCheckRollup":[],"author":{"login":"bob"},"assignees":[],"labels":[],"reviewRequests":[],"latestReviews":[],"reviewDecision":"","isDraft":false,"updatedAt":"2026-12-19T12:00:00Z","mergeStateStatus":"CLEAN"}]';;
    *) echo '[]';;
  esac
  exit 0
fi
if [ "$1" = "issue" ] && [ "$2" = "list" ]; then echo '[]'; exit 0; fi
echo "unexpected gh args: $*" >&2
exit 1
"#;

#[cfg(unix)]
fn write_shim(bin: &std::path::Path, name: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let path = bin.join(name);
    assert!(fs::write(&path, body).is_ok());
    let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o755));
}

#[cfg(unix)]
#[test]
fn multi_repo_gh_shim_aggregates_scope_viewer_and_at_me() {
    use lumen_workspace::projects::{Project, RepoMember};
    if let Some(dir) = std::env::var_os("LUMEN_STATE_GH_MULTI_DIR") {
        let root = PathBuf::from(dir);
        let repo1 = root.join("repo1");
        let repo2 = root.join("repo2");
        let root_str = root.to_string_lossy().into_owned();
        let store = lumen_workspace::projects::ProjectStore {
            data_dir: root.join("data"),
            projects: vec![Project {
                id: "p".into(),
                name: "P".into(),
                task_root: root_str,
                members: vec![
                    RepoMember {
                        name: "repo1".into(),
                        path: repo1.to_string_lossy().into_owned(),
                        base_ref: String::new(),
                    },
                    RepoMember {
                        name: "repo2".into(),
                        path: repo2.to_string_lossy().into_owned(),
                        base_ref: String::new(),
                    },
                ],
            }],
            active: None,
        };
        assert!(lumen_workspace::projects::save(&store).is_ok());
        let mut state = State::new_with_data_dir(root.join("data"));
        state.set_workspace(&repo1);
        state.open_tasks();
        settle(&mut state);
        let tasks = state.forge_tasks();
        let rows = tasks.visible_tasks();
        assert_eq!(rows.len(), 2, "{rows:?}");
        let labels: Vec<String> = rows.iter().map(|row| row.repo.clone()).collect();
        assert!(labels.contains(&"repo1".to_owned()), "{labels:?}");
        assert!(labels.contains(&"repo2".to_owned()), "{labels:?}");
        assert_eq!(tasks.viewer_login.as_deref(), Some("mira"));
        state.set_tasks_source(TaskSourceFilter::GitHub);
        state.forge.tasks.query = "is:pr is:open author:@me".into();
        assert_eq!(state.forge_tasks().visible_tasks().len(), 1);
        assert_eq!(state.forge_tasks().visible_tasks()[0].title, "First PR");
        state.forge.tasks.query = "is:pr is:open author:bob".into();
        assert_eq!(state.forge_tasks().visible_tasks().len(), 1);
        assert_eq!(state.forge_tasks().visible_tasks()[0].title, "Second PR");
        state.forge.tasks.query = "is:pr is:open".into();
        let repo2_path = fs::canonicalize(&repo2)
            .unwrap_or(repo2)
            .to_string_lossy()
            .into_owned();
        state.tasks_scope_toggle(&repo2_path);
        settle(&mut state);
        assert_eq!(state.task_selected_repos().len(), 1);
        assert_eq!(state.forge_tasks().visible_tasks().len(), 1);
        assert_eq!(state.forge_tasks().visible_tasks()[0].title, "First PR");
        state.tasks_scope_all();
        settle(&mut state);
        assert_eq!(
            state.forge_tasks().visible_tasks().len(),
            2,
            "repos={:?} filter={:?} github={:?}",
            state.task_selected_repos(),
            state.forge_tasks().repo_filter,
            state.forge_tasks().github
        );
        return;
    }
    let root = std::env::temp_dir().join(format!("lumen-state-gh-multi-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let bin = root.join("bin");
    let repo1 = root.join("repo1");
    let repo2 = root.join("repo2");
    assert!(fs::create_dir_all(&bin).is_ok());
    assert!(fs::create_dir_all(&repo1).is_ok());
    assert!(fs::create_dir_all(&repo2).is_ok());
    write_shim(&bin, "gh", STUB_GH_MULTI);
    assert!(git_ok(&repo1, &["init", "-q"]));
    assert!(git_ok(
        &repo1,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/acme/repo1.git"
        ]
    ));
    assert!(git_ok(&repo2, &["init", "-q"]));
    assert!(git_ok(
        &repo2,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/acme/repo2.git"
        ]
    ));
    let exe = std::env::current_exe().unwrap_or_default();
    let output = std::process::Command::new(exe)
        .arg("--exact")
        .arg("forge_pages::tests::multi_repo_gh_shim_aggregates_scope_viewer_and_at_me")
        .arg("--nocapture")
        .env("PATH", {
            let mut joined = std::ffi::OsString::from(&bin);
            joined.push(":");
            joined.push(std::env::var_os("PATH").unwrap_or_default());
            joined
        })
        .env("LUMEN_STATE_GH_MULTI_DIR", &root)
        .output();
    let _ = fs::remove_dir_all(&root);
    match output {
        Ok(output) => assert!(
            output.status.success(),
            "gh multi child failed:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ),
        Err(err) => panic!("failed to spawn gh multi test process: {err}"),
    }
}

#[cfg(unix)]
const STUB_GH_PROJECTS: &str = r#"#!/bin/sh
if [ -n "$LUMEN_GH_LOG" ]; then printf '%s\n' "$*" >> "$LUMEN_GH_LOG"; fi
if [ "$1" = "--version" ]; then echo "gh 2.0"; exit 0; fi
if [ "$1" = "api" ] && [ "$2" = "user" ]; then echo '{"login":"mira"}'; exit 0; fi
if [ "$1" = "api" ] && [ "$2" = "graphql" ]; then
  case "$*" in
    *"updateProjectV2ItemFieldValue"*)
      echo '{"data":{"updateProjectV2ItemFieldValue":{"projectV2Item":{"id":"ITEM1"}}}}'; exit 0;;
    *"clearProjectV2ItemFieldValue"*)
      echo '{"data":{"clearProjectV2ItemFieldValue":{"projectV2Item":{"id":"ITEM1"}}}}'; exit 0;;
    *"updateProjectV2ItemPosition"*)
      echo '{"data":{"updateProjectV2ItemPosition":{"clientMutationId":null}}}'; exit 0;;
    *"viewer {"*"projectsV2(first: 40)"*)
      echo '{"data":{"viewer":{"login":"mira","projectsV2":{"nodes":[{"id":"P1","number":7,"title":"Roadmap","url":"https://github.com/orgs/acme/projects/7","owner":{"__typename":"Organization","login":"acme"}}]}}}}'; exit 0;;
    *"organizations(first: 20)"*)
      echo '{"data":{"viewer":{"organizations":{"nodes":[]}}}}'; exit 0;;
    *"items(first:"*)
      echo '{"data":{"organization":{"projectV2":{"items":{"totalCount":2,"pageInfo":{"hasNextPage":false,"endCursor":null},"nodes":[{"id":"ITEM1","type":"ISSUE","updatedAt":"2026-12-19T10:00:00Z","content":{"__typename":"Issue","number":1,"title":"Fix crash","url":"https://github.com/acme/repo/issues/1","state":"OPEN","repository":{"nameWithOwner":"acme/repo"},"assignees":{"nodes":[{"login":"mira"}]},"labels":{"nodes":[{"name":"bug"}]}},"fieldValues":{"nodes":[{"__typename":"ProjectV2ItemFieldSingleSelectValue","field":{"id":"F_STATUS"},"name":"Todo","color":"GRAY","optionId":"O_TODO"},{"__typename":"ProjectV2ItemFieldTextValue","field":{"id":"F_NOTE"},"text":"first"}]}},{"id":"ITEM2","type":"PULL_REQUEST","updatedAt":"2026-12-18T10:00:00Z","content":{"__typename":"PullRequest","number":2,"title":"Ship it","url":"https://github.com/acme/repo/pull/2","state":"OPEN","isDraft":false,"repository":{"nameWithOwner":"acme/repo"},"assignees":{"nodes":[]},"labels":{"nodes":[]}},"fieldValues":{"nodes":[{"__typename":"ProjectV2ItemFieldSingleSelectValue","field":{"id":"F_STATUS"},"name":"Done","color":"GREEN","optionId":"O_DONE"},{"__typename":"ProjectV2ItemFieldTextValue","field":{"id":"F_NOTE"},"text":"second"}]}}]}}}}}'; exit 0;;
    *"fields(first: 50)"*)
      echo '{"data":{"organization":{"projectV2":{"id":"P1","title":"Roadmap","url":"https://github.com/orgs/acme/projects/7","views":{"nodes":[{"id":"V1","number":1,"name":"Table","layout":"TABLE_LAYOUT","filter":"","fields":{"nodes":[{"__typename":"ProjectV2Field","id":"F_TITLE","name":"Title","dataType":"TITLE"},{"__typename":"ProjectV2SingleSelectField","id":"F_STATUS","name":"Status","dataType":"SINGLE_SELECT","options":[{"id":"O_TODO","name":"Todo","color":"GRAY"},{"id":"O_DONE","name":"Done","color":"GREEN"}]},{"__typename":"ProjectV2Field","id":"F_NOTE","name":"Note","dataType":"TEXT"}]},"groupByFields":{"nodes":[{"__typename":"ProjectV2SingleSelectField","id":"F_STATUS","name":"Status","dataType":"SINGLE_SELECT","options":[{"id":"O_TODO","name":"Todo","color":"GRAY"},{"id":"O_DONE","name":"Done","color":"GREEN"}]}]},"verticalGroupByFields":{"nodes":[]},"sortByFields":{"nodes":[]}},{"id":"V2","number":2,"name":"Board","layout":"BOARD_LAYOUT","filter":"","fields":{"nodes":[{"__typename":"ProjectV2Field","id":"F_TITLE","name":"Title","dataType":"TITLE"},{"__typename":"ProjectV2SingleSelectField","id":"F_STATUS","name":"Status","dataType":"SINGLE_SELECT","options":[{"id":"O_TODO","name":"Todo","color":"GRAY"},{"id":"O_DONE","name":"Done","color":"GREEN"}]}]},"groupByFields":{"nodes":[]},"verticalGroupByFields":{"nodes":[{"__typename":"ProjectV2SingleSelectField","id":"F_STATUS","name":"Status","dataType":"SINGLE_SELECT","options":[{"id":"O_TODO","name":"Todo","color":"GRAY"},{"id":"O_DONE","name":"Done","color":"GREEN"}]}]},"sortByFields":{"nodes":[]}}]}}}}}'; exit 0;;
    *"views(first: 20)"*"nodes { id number name layout }"*)
      echo '{"data":{"organization":{"projectV2":{"id":"P1","title":"Roadmap","url":"https://github.com/orgs/acme/projects/7","views":{"nodes":[{"id":"V1","number":1,"name":"Table","layout":"TABLE_LAYOUT"},{"id":"V2","number":2,"name":"Board","layout":"BOARD_LAYOUT"}]}}}}}'; exit 0;;
    *"projectV2(number:\$num) { id title url }"*)
      echo '{"data":{"organization":{"projectV2":{"id":"P1","title":"Roadmap","url":"https://github.com/orgs/acme/projects/7"}}}}'; exit 0;;
    *)
      echo '{"errors":[{"message":"unexpected query"}]}'; exit 1;;
  esac
fi
echo "unexpected gh args: $*" >&2
exit 1
"#;

#[cfg(unix)]
#[allow(
    clippy::too_many_lines,
    reason = "end-to-end shim scenario across picker, edits, board and paste"
)]
#[test]
fn projects_tab_gh_shim_loads_views_edits_board_and_paste() {
    if let Some(dir) = std::env::var_os("LUMEN_STATE_GH_PROJECTS_DIR") {
        let root = PathBuf::from(dir);
        let log = root.join("gh.log");
        let repo = root.join("workspace");
        let mut state = State::new_with_data_dir(root.join("data"));
        state.set_workspace(&repo);
        state.open_tasks();
        state.open_tasks_projects();
        settle(&mut state);
        assert!(state.forge_tasks().projects_tab);
        assert_eq!(state.forge_tasks().projects.list.len(), 1);
        assert!(state.forge_tasks().projects.list_error.is_none());
        state.projects_pick(0);
        settle(&mut state);
        let projects = &state.forge_tasks().projects;
        assert_eq!(projects.views.len(), 2, "{:?}", projects.table_error);
        assert_eq!(projects.active_view.as_deref(), Some("V1"));
        let table = projects.table.clone().expect("table");
        assert_eq!(table.view.layout, "TABLE_LAYOUT");
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.total_count, 2);
        assert_eq!(projects.visible_rows().len(), 2);
        // Single-select edit through updateProjectV2ItemFieldValue.
        state.projects_begin_edit("ITEM1", "F_STATUS");
        assert!(
            state
                .forge_tasks()
                .projects
                .edit
                .as_ref()
                .is_some_and(|e| e.draft.is_none())
        );
        state.projects_set_option("O_DONE");
        settle(&mut state);
        assert!(!state.forge_tasks().projects.pending_mutation);
        assert!(state.forge_tasks().projects.mutation_error.is_none());
        let row = state
            .forge_tasks()
            .projects
            .table
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .find(|row| row.id == "ITEM1")
            .unwrap()
            .clone();
        assert_eq!(
            row.value("F_STATUS").and_then(|v| v.single_select()),
            Some(("O_DONE", "Done"))
        );
        // Text cell edit commits the draft.
        state.projects_begin_edit("ITEM1", "F_NOTE");
        assert_eq!(
            state
                .forge_tasks()
                .projects
                .edit
                .as_ref()
                .and_then(|e| e.draft.clone()),
            Some("first".to_owned())
        );
        state.forge.tasks.projects.edit.as_mut().unwrap().draft = Some("updated".into());
        state.projects_finish_edit();
        settle(&mut state);
        let row = state
            .forge_tasks()
            .projects
            .table
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .find(|row| row.id == "ITEM1")
            .unwrap()
            .clone();
        assert_eq!(
            row.value("F_NOTE").map(|value| value.display()),
            Some("updated".to_owned())
        );
        // Clearing a field.
        state.projects_clear_value("ITEM1", "F_NOTE");
        settle(&mut state);
        let row = state
            .forge_tasks()
            .projects
            .table
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .find(|row| row.id == "ITEM1")
            .unwrap()
            .clone();
        assert!(row.value("F_NOTE").is_none());
        // Reordering inside one lane sends updateProjectV2ItemPosition after the preceding card.
        // The status edit above moved ITEM1 into ITEM2's lane (Done), so the reorder is accepted.
        assert!(!state.projects_reorder_card("MISSING", "ITEM1"));
        assert!(state.projects_reorder_card("ITEM2", "ITEM1"));
        settle(&mut state);
        assert!(state.forge_tasks().projects.mutation_error.is_none());
        let order: Vec<String> = state
            .forge_tasks()
            .projects
            .table
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .map(|row| row.id.clone())
            .collect();
        assert_eq!(order, ["ITEM2", "ITEM1"]);
        // Switch to the board view; status field drives the columns.
        state.projects_select_view("V2");
        settle(&mut state);
        let table = state
            .forge_tasks()
            .projects
            .table
            .clone()
            .expect("board table");
        assert_eq!(table.view.layout, "BOARD_LAYOUT");
        assert_eq!(
            table.view.board_field().map(|field| field.id.as_str()),
            Some("F_STATUS")
        );
        // Paste a project reference into the picker.
        state.projects_submit_paste_with("acme/7");
        settle(&mut state);
        assert!(state.forge_tasks().projects.paste_error.is_none());
        assert_eq!(
            state
                .forge_tasks()
                .projects
                .active
                .as_ref()
                .map(|p| p.id.as_str()),
            Some("P1")
        );
        // Picker search and keyboard focus.
        state.toggle_projects_picker();
        state.projects_focus_picker_search();
        state.handle_key(lumen_input::KeyInput::Text("road".into()));
        assert_eq!(state.forge_tasks().projects.picker_query, "road");
        state.handle_key(lumen_input::KeyInput::Escape);
        assert_eq!(
            state.forge_tasks().projects.input_focus,
            ProjectInputFocus::None
        );
        let logged = fs::read_to_string(&log).unwrap_or_default();
        assert!(logged.contains("updateProjectV2ItemFieldValue"), "{logged}");
        assert!(logged.contains("singleSelectOptionId: $value"), "{logged}");
        assert!(logged.contains("clearProjectV2ItemFieldValue"), "{logged}");
        assert!(logged.contains("text: $value"), "{logged}");
        return;
    }
    let root = std::env::temp_dir().join(format!("lumen-state-gh-projects-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let bin = root.join("bin");
    let repo = root.join("workspace");
    assert!(fs::create_dir_all(&bin).is_ok());
    assert!(fs::create_dir_all(&repo).is_ok());
    write_shim(&bin, "gh", STUB_GH_PROJECTS);
    assert!(git_ok(&repo, &["init", "-q"]));
    let exe = std::env::current_exe().unwrap_or_default();
    let log = root.join("gh.log");
    let output = std::process::Command::new(exe)
        .arg("--exact")
        .arg("forge_pages::tests::projects_tab_gh_shim_loads_views_edits_board_and_paste")
        .arg("--nocapture")
        .env("PATH", {
            let mut joined = std::ffi::OsString::from(&bin);
            joined.push(":");
            joined.push(std::env::var_os("PATH").unwrap_or_default());
            joined
        })
        .env("LUMEN_STATE_GH_PROJECTS_DIR", &root)
        .env("LUMEN_GH_LOG", &log)
        .output();
    let _ = fs::remove_dir_all(&root);
    match output {
        Ok(output) => assert!(
            output.status.success(),
            "gh projects child failed:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ),
        Err(err) => panic!("failed to spawn gh projects test process: {err}"),
    }
}
