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
        author: "alice".to_owned(),
        updated_at: "2026-12-19T10:00:00Z".to_owned(),
        ..ForgeTask::default()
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
            ..CommentItem::default()
        }],
        ..PrDetail::default()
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
fn tasks_page_shows_rows_tabs_and_provider_switch() {
    let (_dir, mut state) = fresh("forge-tasks");
    state.seed_forge_tasks(vec![
        task("1", "Fix crash", TaskKind::Issue),
        task("2", "Add pages", TaskKind::PullRequest),
    ]);
    state.open_tasks();
    assert_eq!(state.panels().center_tab, CenterTab::Tasks);
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    let text = runtime.tree_text().to_owned();
    // The PRs tab is the default: one pull request row, with its Start button and More chevron.
    assert!(text.contains("key=tasks.item.0"), "{text}");
    assert!(!text.contains("key=tasks.item.1"));
    assert!(text.contains("key=tasks.start.0"), "{text}");
    assert!(text.contains("key=tasks.more.0"));
    assert!(text.contains("key=tasks.provider.github"));
    assert!(text.contains("key=tasks.provider.gitlab"));
    assert!(text.contains("key=tasks.provider.linear"));
    assert!(text.contains("key=tasks.tab.prs"));
    assert!(text.contains("key=tasks.tab.issues"));
    assert!(text.contains("key=tasks.filters.btn"));
    assert!(text.contains("key=tasks.search"));
    assert!(is_pressable(&runtime, "tasks.refresh"));
    assert!(is_pressable(&runtime, "tasks.new"));

    click(&mut runtime, "tasks.tab.issues");
    assert_eq!(runtime.state().forge_tasks().kind, TaskKindFilter::Issues);
    assert_eq!(runtime.state().forge_tasks().visible_tasks().len(), 1);
    assert_eq!(runtime.state().forge_tasks().query, "is:issue is:open");
    click(&mut runtime, "tasks.tab.prs");
    assert_eq!(
        runtime.state().forge_tasks().kind,
        TaskKindFilter::PullRequests
    );
    click(&mut runtime, "tasks.provider.gitlab");
    assert_eq!(
        runtime.state().forge_tasks().source,
        TaskSourceFilter::GitLab
    );
    assert!(runtime.state().forge_tasks().visible_tasks().is_empty());
    click(&mut runtime, "tasks.provider.github");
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
    assert!(text.contains("key=pr.tab.conversation"));
    assert!(text.contains("key=pr.comment.0"));
    assert!(
        !text.contains("key=pr.check.0"),
        "checks live on their own tab"
    );
    click(&mut runtime, "pr.tab.checks");
    assert!(runtime.tree_text().contains("key=pr.check.0"));
    click(&mut runtime, "pr.tab.conversation");
    let text = runtime.tree_text().to_owned();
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
