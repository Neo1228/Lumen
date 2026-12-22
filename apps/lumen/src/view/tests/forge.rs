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

fn editable_pr() -> PrDetail {
    let mut detail = pr_detail();
    detail.labels = vec!["bug".to_owned()];
    detail.assignees = vec!["alice".to_owned()];
    detail.comments[0].url = "https://github.com/acme/lumen/pull/7#issuecomment-1".to_owned();
    detail
}

#[test]
fn pr_page_offers_every_editor_and_the_reaction_controls() {
    let (_dir, mut state) = fresh("forge-pr-edit-controls");
    state.seed_forge_pr(editable_pr(), vec![]);
    let runtime = runtime_for(state, (1512.0, 948.0));
    let text = runtime.tree_text().to_owned();
    for key in [
        "pr.edit.description",
        "pr.edit.labels",
        "pr.edit.assignees",
        "pr.edit.reviewers",
        "pr.react.body.add",
        "pr.react.comment.0.add",
    ] {
        assert!(text.contains(&format!("key={key} ")), "{key}\n{text}");
        assert!(is_pressable(&runtime, key), "{key} has no press handler");
    }
}

#[test]
fn pr_description_editor_types_tabs_and_cancels() {
    use lumen_framework::KeyInput;
    let (_dir, mut state) = fresh("forge-pr-edit-description");
    state.seed_forge_pr(editable_pr(), vec![]);
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    click(&mut runtime, "pr.edit.description");
    assert!(runtime.state().forge_pr_editor().is_some());
    for key in [
        "pr.edit.title",
        "pr.edit.body",
        "pr.edit.generate",
        "pr.edit.save",
        "pr.edit.cancel",
    ] {
        assert!(
            runtime.tree_text().contains(&format!("key={key} ")),
            "{key}"
        );
    }
    // The title takes the first keys, Tab moves to the description, Enter there adds a line.
    runtime.state_mut().handle_key(KeyInput::Text(" v2".into()));
    runtime.state_mut().handle_key(KeyInput::Tab);
    runtime.state_mut().handle_key(KeyInput::Enter);
    runtime
        .state_mut()
        .handle_key(KeyInput::Text("second line".into()));
    runtime.frame(0.0);
    let editor = runtime.state().forge_pr_editor().expect("editor");
    assert_eq!(editor.title.text(), "Add forge pages v2");
    assert_eq!(
        editor.body.text(),
        "Adds Tasks, PR and checks pages.\nsecond line"
    );
    assert!(runtime.tree_text().contains("Add forge pages v2"));
    click(&mut runtime, "pr.edit.cancel");
    assert!(runtime.state().forge_pr_editor().is_none());
}

#[test]
fn pr_label_editor_opens_on_its_pencil_and_a_second_press_closes_it() {
    use lumen_framework::KeyInput;
    let (_dir, mut state) = fresh("forge-pr-edit-labels");
    state.seed_forge_pr(editable_pr(), vec![]);
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    click(&mut runtime, "pr.edit.labels");
    assert!(runtime.tree_text().contains("key=pr.edit.list "));
    runtime
        .state_mut()
        .handle_key(KeyInput::Text(", docs".into()));
    runtime.frame(0.0);
    assert_eq!(
        runtime.state().forge_pr_editor().map(|e| e.list.text()),
        Some("bug, docs")
    );
    click(&mut runtime, "pr.edit.labels");
    assert!(runtime.state().forge_pr_editor().is_none());
}

#[test]
fn pr_reaction_picker_lists_every_reaction_and_closes_on_a_second_press() {
    let (_dir, mut state) = fresh("forge-pr-react");
    state.seed_forge_pr(editable_pr(), vec![]);
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    click(&mut runtime, "pr.react.body.add");
    for content in lumen_integrations::forge::REACTIONS {
        let key = format!("pr.react.body.pick.{content}");
        assert!(is_pressable(&runtime, &key), "{key}");
    }
    click(&mut runtime, "pr.react.body.add");
    assert!(
        !runtime
            .tree_text()
            .contains("key=pr.react.body.pick.HEART ")
    );
}
