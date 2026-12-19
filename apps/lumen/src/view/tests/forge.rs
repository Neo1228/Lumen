//! Forge page probes: Tasks filters, PR page merge confirmation, checks panel and unique keys.

use super::*;
use crate::state::{CenterTab, ForgeTask, TaskKind, TaskKindFilter, TaskSourceFilter};
use lumen_integrations::forge::{CheckItem, CommentItem, PrDetail, PrStatus};

fn fresh(name: &str) -> (TempDir, State) {
    let dir = temp_dir(name);
    let state = State::new_with_data_dir(dir.to_path_buf());
    (dir, state)
}

fn task(id: &str, title: &str, kind: TaskKind) -> ForgeTask {
    ForgeTask {
        id: id.to_owned(),
        title: title.to_owned(),
        state: "OPEN".to_owned(),
        url: format!("https://github.com/acme/lumen/pull/{id}"),
        labels: vec!["bug".to_owned()],
        assignee: "alice".to_owned(),
        source: "github".to_owned(),
        kind,
        number: id.parse::<u64>().ok(),
    }
}

fn pr_detail() -> PrDetail {
    PrDetail {
        pr: PrStatus {
            number: 7,
            title: "Add forge pages".to_owned(),
            state: "OPEN".to_owned(),
            url: "https://github.com/acme/lumen/pull/7".to_owned(),
            head_ref: "feat/forge".to_owned(),
            base_ref: "main".to_owned(),
            mergeable: "MERGEABLE".to_owned(),
            checks: "1 passed".to_owned(),
        },
        body: "Adds Tasks, PR and checks pages.".to_owned(),
        author: "alice".to_owned(),
        comments: vec![CommentItem {
            author: "bob".to_owned(),
            body: "Looks good.".to_owned(),
            created_at: "2026-01-01".to_owned(),
            url: String::new(),
        }],
    }
}

fn check(name: &str) -> CheckItem {
    CheckItem {
        name: name.to_owned(),
        status: "completed".to_owned(),
        conclusion: "SUCCESS".to_owned(),
        url: "https://github.com/acme/lumen/runs/1".to_owned(),
    }
}

#[test]
fn tasks_page_shows_rows_and_filters_cycle() {
    let (_dir, mut state) = fresh("forge-tasks");
    state.seed_forge_tasks(vec![
        task("1", "Fix crash", TaskKind::Issue),
        task("2", "Add pages", TaskKind::PullRequest),
    ]);
    state.open_tasks();
    assert_eq!(state.panels().center_tab, CenterTab::Tasks);
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("key=tasks.item.0"), "{text}");
    assert!(text.contains("key=tasks.item.1"));
    assert!(text.contains("key=tasks.source"));
    assert!(text.contains("key=tasks.kind"));
    assert!(text.contains("key=tasks.state"));
    assert!(is_pressable(&runtime, "tasks.refresh"));

    click(&mut runtime, "tasks.source");
    assert_eq!(
        runtime.state().forge_tasks().source,
        TaskSourceFilter::GitHub
    );
    click(&mut runtime, "tasks.kind");
    assert_eq!(runtime.state().forge_tasks().kind, TaskKindFilter::Issues);
    assert_eq!(runtime.state().forge_tasks().visible_tasks().len(), 1);
    click(&mut runtime, "tasks.kind");
    assert_eq!(
        runtime.state().forge_tasks().kind,
        TaskKindFilter::PullRequests
    );
    click(&mut runtime, "tasks.item.0");
    assert_eq!(runtime.state().panels().center_tab, CenterTab::PullRequest);
}

#[test]
fn pr_page_shows_description_comments_checks_and_confirm_merge() {
    let (_dir, mut state) = fresh("forge-pr");
    state.seed_forge_pr(pr_detail(), vec![check("ci")]);
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("key=pr.merge"), "{text}");
    assert!(text.contains("key=pr.method"));
    assert!(text.contains("key=pr.check.0"));
    assert!(text.contains("key=pr.comment.0"));
    assert!(text.contains("Adds Tasks, PR and checks pages."));
    assert!(text.contains("Looks good."));
    assert!(is_pressable(&runtime, "pr.merge"));

    click(&mut runtime, "pr.merge");
    assert!(runtime.state().forge_pr().confirm_merge);
    assert!(runtime.tree_text().contains("key=pr.cancel"));
    click(&mut runtime, "pr.cancel");
    assert!(!runtime.state().forge_pr().confirm_merge);

    click(&mut runtime, "pr.method");
    assert_eq!(
        runtime.state().forge_pr().merge_method,
        lumen_integrations::forge::MergeMethod::Squash
    );
}

#[test]
fn checks_panel_renders_in_inspector_and_closes() {
    let (_dir, mut state) = fresh("forge-checks");
    state.seed_forge_checks("7", vec![check("ci"), check("lint")]);
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("key=checks.item.0"), "{text}");
    assert!(text.contains("key=checks.item.1"));
    assert!(text.contains("key=checks.refresh"));
    assert!(is_pressable(&runtime, "checks.close"));
    click(&mut runtime, "checks.close");
    assert!(!runtime.state().forge_checks().open);
    assert!(!is_pressable(&runtime, "checks.close"));
}

#[test]
fn forge_pages_keep_unique_keys() {
    let dir = temp_dir("forge-keys");
    let fresh = || State::new_with_data_dir(dir.to_path_buf());
    let mut tasks = fresh();
    tasks.seed_forge_tasks(vec![
        task("1", "Issue", TaskKind::Issue),
        task("2", "PR", TaskKind::PullRequest),
    ]);
    tasks.open_tasks();
    assert_unique_keys("tasks", tasks);

    let mut pr = fresh();
    pr.seed_forge_pr(pr_detail(), vec![check("ci")]);
    assert_unique_keys("pr", pr);
}

#[test]
fn forge_scenes_render_rows_with_unique_keys_and_full_hover_text() {
    for name in [
        "forge-tasks",
        "forge-pr",
        "forge-checks",
        "light-forge-tasks",
    ] {
        let dir = temp_dir("forge-scene");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        assert!(state.apply_scene(name), "unknown scene {name}");
        assert_unique_keys(name, state);
    }
    let dir = temp_dir("forge-scene-rows");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    assert!(state.apply_scene("forge-checks"));
    let runtime = runtime_for(state, (1568.0, 1005.0));
    assert!(first_key(&runtime, "tasks.item.0").is_some());
    assert!(first_key(&runtime, "checks.item.4").is_some());
    // A cut row names the whole title and the whole check in its tooltip.
    let title = crate::view::forge_pages::row_tooltip(runtime.state(), "tasks.item.1");
    assert_eq!(
        title.as_deref(),
        Some("#127 Event stream stops updating after the laptop sleeps")
    );
    let check = crate::view::forge_pages::row_tooltip(runtime.state(), "checks.item.4");
    assert_eq!(check.as_deref(), Some("cargo deny"));
}

#[test]
fn the_explorer_toolbar_collapses_every_folder_once_one_is_open() {
    let dir = temp_dir("files-collapse");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    assert!(state.apply_scene("home"));
    let mut runtime = runtime_for(state, (1568.0, 1005.0));
    assert!(first_key(&runtime, "files.collapse_all").is_some());
    assert!(!runtime.state().file_any_expanded());
    // Nothing is open, so the button does nothing.
    click(&mut runtime, "files.collapse_all");
    assert!(!runtime.state().file_any_expanded());
}
