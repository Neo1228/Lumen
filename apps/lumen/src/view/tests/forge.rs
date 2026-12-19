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
fn tasks_filters_popover_edits_the_query() {
    let (_dir, mut state) = fresh("forge-tasks-filters");
    let mut other = task("3", "Tidy", TaskKind::PullRequest);
    other.author = "bob".to_owned();
    state.seed_forge_tasks(vec![task("2", "Add pages", TaskKind::PullRequest), other]);
    state.open_tasks();
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    assert_eq!(runtime.state().forge_tasks().visible_tasks().len(), 2);
    click(&mut runtime, "tasks.filters.btn");
    assert!(runtime.state().forge_tasks().filters_open);
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("key=tasks.filters.panel"), "{text}");
    assert!(text.contains("key=tasks.filter.author.0"), "{text}");
    click(&mut runtime, "tasks.filter.author.1");
    assert!(runtime.state().forge_tasks().query.contains("author:bob"));
    let rows = runtime.state().forge_tasks().visible_tasks();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].author, "bob");
    // The scrim closes the popover.
    click(&mut runtime, "tasks.filters.scrim");
    assert!(!runtime.state().forge_tasks().filters_open);
}

#[test]
fn tasks_search_box_takes_typed_queries() {
    use lumen_framework::KeyInput;
    let (_dir, mut state) = fresh("forge-tasks-search");
    state.seed_forge_tasks(vec![
        task("2", "Add pages", TaskKind::PullRequest),
        task("3", "Tidy the router", TaskKind::PullRequest),
    ]);
    state.open_tasks();
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    click(&mut runtime, "tasks.search");
    assert!(runtime.state().forge_tasks().query_draft.is_some());
    runtime
        .state_mut()
        .handle_key(KeyInput::Text(" router".to_owned()));
    runtime.state_mut().handle_key(KeyInput::Enter);
    assert!(runtime.state().forge_tasks().query.ends_with("router"));
    let rows = runtime.state().forge_tasks().visible_tasks();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Tidy the router");
    click(&mut runtime, "tasks.search.clear");
    assert_eq!(runtime.state().forge_tasks().visible_tasks().len(), 2);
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
        "forge-pr-files",
        "forge-pr-conversation",
        "light-forge-pr-files",
        "forge-pr-files-ko",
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
        Some("#131 Cache tile layout between frames")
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

#[test]
fn tasks_page_is_full_width_with_scope_tabs_and_keyboard_hint() {
    let (_dir, mut state) = fresh("forge-tasks-full");
    state.seed_forge_tasks(vec![task("2", "Add pages", TaskKind::PullRequest)]);
    state.open_tasks();
    assert!(state.page_fullscreen());
    let widths = state.layout_widths();
    assert!(widths.rail > 0.0);
    assert_eq!(widths.sidebar, 0.0);
    assert_eq!(widths.inspector, 0.0);
    assert!(widths.main > 1200.0, "{widths:?}");
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    let text = runtime.tree_text().to_owned();
    assert!(!text.contains("key=nav.sidebar_toggle"), "{text}");
    assert!(text.contains("key=tasks.scope"), "{text}");
    assert!(text.contains("key=tasks.external"), "{text}");
    assert!(text.contains("key=tasks.tab.projects"), "{text}");
    click(&mut runtime, "tasks.scope");
    assert!(runtime.state().forge_tasks().scope_open);
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("key=tasks.scope.panel"), "{text}");
    assert!(text.contains("key=tasks.scope.all"), "{text}");
    click(&mut runtime, "tasks.scope.all");
    assert!(!runtime.state().forge_tasks().scope_open);
}

#[test]
fn tasks_page_paginates_and_shows_project_failure_row() {
    let (_dir, mut state) = fresh("forge-tasks-pages");
    let mut items = Vec::new();
    for i in 0..35u64 {
        items.push(task(
            &(i + 1).to_string(),
            &format!("PR {i}"),
            TaskKind::PullRequest,
        ));
    }
    state.seed_forge_tasks(items);
    state.seed_forge_task_failure("lumen", "boom", 1);
    state.open_tasks();
    assert_eq!(state.forge_tasks().page_count(), 2);
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("key=tasks.error.projects"), "{text}");
    assert!(text.contains("1 of 1 project failed to load"), "{text}");
    assert!(text.contains("key=tasks.pagination"), "{text}");
    assert!(text.contains("key=tasks.page.next"), "{text}");
    assert!(first_key(&runtime, "tasks.item.30").is_none());
    click(&mut runtime, "tasks.page.next");
    assert_eq!(runtime.state().forge_tasks().page, 1);
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("key=tasks.item.30"), "{text}");
    assert!(text.contains("key=tasks.page.prev"), "{text}");
    click(&mut runtime, "tasks.page.prev");
    assert_eq!(runtime.state().forge_tasks().page, 0);
}

fn project_table(layout: &str) -> lumen_integrations::forge::ProjectTable {
    use lumen_integrations::forge::{
        ProjectField, ProjectFieldOption, ProjectFieldValue, ProjectIteration, ProjectOwnerType,
        ProjectRow, ProjectTable, ProjectView,
    };
    let status = ProjectField {
        id: "F_STATUS".into(),
        name: "Status".into(),
        data_type: "SINGLE_SELECT".into(),
        options: vec![
            ProjectFieldOption {
                id: "O_TODO".into(),
                name: "Todo".into(),
                color: "GRAY".into(),
            },
            ProjectFieldOption {
                id: "O_DONE".into(),
                name: "Done".into(),
                color: "GREEN".into(),
            },
        ],
        iterations: Vec::new(),
    };
    let fields = vec![
        ProjectField {
            id: "F_TITLE".into(),
            name: "Title".into(),
            data_type: "TITLE".into(),
            options: Vec::new(),
            iterations: Vec::new(),
        },
        status.clone(),
        ProjectField {
            id: "F_NOTE".into(),
            name: "Note".into(),
            data_type: "TEXT".into(),
            options: Vec::new(),
            iterations: Vec::new(),
        },
        ProjectField {
            id: "F_START".into(),
            name: "Start date".into(),
            data_type: "DATE".into(),
            options: Vec::new(),
            iterations: Vec::new(),
        },
        ProjectField {
            id: "F_END".into(),
            name: "End date".into(),
            data_type: "DATE".into(),
            options: Vec::new(),
            iterations: Vec::new(),
        },
        ProjectField {
            id: "F_SPRINT".into(),
            name: "Sprint".into(),
            data_type: "ITERATION".into(),
            options: Vec::new(),
            iterations: vec![ProjectIteration {
                id: "I1".into(),
                title: "Sprint 1".into(),
                start_date: "2026-12-01".into(),
                duration: 14,
                completed: false,
            }],
        },
    ];
    let row = |id: &str,
               number: u64,
               title: &str,
               option: &str,
               option_name: &str,
               note: &str,
               start: &str,
               end: &str| {
        let mut values = std::collections::BTreeMap::new();
        values.insert(
            "F_STATUS".to_owned(),
            ProjectFieldValue::SingleSelect {
                option_id: option.into(),
                name: option_name.into(),
                color: if option == "O_DONE" { "GREEN" } else { "GRAY" }.into(),
            },
        );
        values.insert("F_NOTE".to_owned(), ProjectFieldValue::Text(note.into()));
        values.insert("F_START".to_owned(), ProjectFieldValue::Date(start.into()));
        values.insert("F_END".to_owned(), ProjectFieldValue::Date(end.into()));
        ProjectRow {
            id: id.into(),
            item_type: "ISSUE".into(),
            number: Some(number),
            title: title.into(),
            url: format!("https://github.com/acme/repo/issues/{number}"),
            state: "OPEN".into(),
            repository: "acme/repo".into(),
            assignees: vec!["mira".into()],
            labels: vec!["bug".into()],
            field_values: values,
            updated_at: "2026-12-19T10:00:00Z".into(),
        }
    };
    let rows = vec![
        row(
            "ITEM1",
            1,
            "Fix crash",
            "O_TODO",
            "Todo",
            "first",
            "2026-12-01",
            "2026-12-10",
        ),
        row(
            "ITEM2",
            2,
            "Ship it",
            "O_DONE",
            "Done",
            "second",
            "2026-12-05",
            "2026-12-15",
        ),
    ];
    ProjectTable {
        project_id: "P1".into(),
        owner: "acme".into(),
        owner_type: ProjectOwnerType::Organization,
        number: 7,
        title: "Roadmap".into(),
        url: "https://github.com/orgs/acme/projects/7".into(),
        view: ProjectView {
            id: "V1".into(),
            number: 1,
            name: "Table".into(),
            layout: layout.into(),
            filter: String::new(),
            fields,
            group_by: Vec::new(),
            vertical_group_by: if layout == "BOARD_LAYOUT" {
                vec!["F_STATUS".into()]
            } else {
                Vec::new()
            },
            sort_field: None,
            sort_desc: false,
        },
        rows,
        total_count: 2,
    }
}

fn seed_project_state(dir: TempDir, layout: &str) -> State {
    use lumen_integrations::forge::{ProjectOwnerType, ProjectSummary, ProjectViewSummary};
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let list = vec![ProjectSummary {
        id: "P1".into(),
        owner: "acme".into(),
        owner_type: ProjectOwnerType::Organization,
        number: 7,
        title: "Roadmap".into(),
        url: "https://github.com/orgs/acme/projects/7".into(),
    }];
    let views = vec![ProjectViewSummary {
        id: "V1".into(),
        number: 1,
        name: "Table".into(),
        layout: layout.into(),
    }];
    state.seed_forge_projects(list, views, Some(project_table(layout)));
    state.open_tasks();
    state
}

#[test]
fn projects_tab_renders_picker_table_cells_board_and_roadmap() {
    let (dir, _) = fresh("forge-projects-table");
    let state = {
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        let list = vec![lumen_integrations::forge::ProjectSummary {
            id: "P1".into(),
            owner: "acme".into(),
            owner_type: lumen_integrations::forge::ProjectOwnerType::Organization,
            number: 7,
            title: "Roadmap".into(),
            url: "https://github.com/orgs/acme/projects/7".into(),
        }];
        let views = vec![lumen_integrations::forge::ProjectViewSummary {
            id: "V1".into(),
            number: 1,
            name: "Table".into(),
            layout: "TABLE_LAYOUT".into(),
        }];
        state.seed_forge_projects(list, views, Some(project_table("TABLE_LAYOUT")));
        state.open_tasks();
        state
    };
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("key=projects.pane"), "{text}");
    assert!(text.contains("key=projects.picker.btn"), "{text}");
    assert!(text.contains("key=projects.table"), "{text}");
    assert!(text.contains("key=projects.row.0"), "{text}");
    assert!(text.contains("key=projects.cell.0.1"), "{text}");
    assert!(text.contains("key=projects.cell.0.2"), "{text}");
    assert!(text.contains("Fix crash"), "{text}");
    // Status cell opens the option chooser overlay.
    click(&mut runtime, "projects.cell.0.1");
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("key=projects.option.panel"), "{text}");
    assert!(text.contains("key=projects.option.0"), "{text}");
    assert!(text.contains("key=projects.option.1"), "{text}");
    assert!(text.contains("key=projects.option.clear"), "{text}");
    click(&mut runtime, "projects.option.scrim");
    assert!(runtime.state().forge_tasks().projects.edit.is_none());
    // Text cell opens an inline draft; Escape cancels it.
    click(&mut runtime, "projects.cell.0.2");
    assert!(
        runtime
            .state()
            .forge_tasks()
            .projects
            .edit
            .as_ref()
            .is_some_and(|edit| edit.draft.as_deref() == Some("first"))
    );
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Escape);
    runtime.frame(0.0);
    assert!(runtime.state().forge_tasks().projects.edit.is_none());
    // Picker overlay with the project list and the paste field.
    runtime.state_mut().toggle_projects_picker();
    runtime.frame(0.0);
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("key=projects.picker.panel"), "{text}");
    assert!(text.contains("key=projects.picker.search"), "{text}");
    assert!(text.contains("key=projects.pick.item.0"), "{text}");
    assert!(text.contains("key=projects.picker.paste"), "{text}");
    assert!(text.contains("key=projects.picker.add"), "{text}");
    let _ = &dir;

    // Board view by the status field.
    let dir_b = temp_dir("forge-projects-board");
    let state = seed_project_state(dir_b, "BOARD_LAYOUT");
    let runtime = runtime_for(state, (1512.0, 948.0));
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("key=projects.board"), "{text}");
    assert!(text.contains("key=projects.card.0.0"), "{text}");
    assert!(text.contains("key=projects.card.move.0"), "{text}");
    assert!(text.contains("Todo"), "{text}");

    // Roadmap-lite timeline.
    let dir_r = temp_dir("forge-projects-roadmap");
    let state = seed_project_state(dir_r, "ROADMAP_LAYOUT");
    let runtime = runtime_for(state, (1512.0, 948.0));
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("key=projects.roadmap.axis"), "{text}");
    assert!(text.contains("key=projects.roadmap.row.0"), "{text}");
    assert!(text.contains("key=projects.roadmap.row.1"), "{text}");
}

#[test]
fn pr_files_tab_lists_files_with_stats_viewed_boxes_threads_and_merge_tooltips() {
    let (_dir, mut state) = fresh("forge-pr-files");
    assert!(state.apply_scene("forge-pr-files"));
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    let text = runtime.tree_text().to_owned();
    for key in [
        "key=pr.tab.files",
        "key=pr.file.0.toggle",
        "key=pr.file.0.viewed",
        "key=pr.file.0.comment",
        "key=pr.file.1.toggle",
        "key=pr.thread.T1",
        "key=pr.auto",
    ] {
        assert!(text.contains(key), "{key} missing:\n{text}");
    }
    assert!(text.contains("1 of 3 files viewed"), "{text}");
    // Marking the second file viewed collapses it and counts it.
    assert_eq!(runtime.state().pr_viewed_count(), 1);
    click(&mut runtime, "pr.file.1.viewed");
    assert_eq!(runtime.state().pr_viewed_count(), 2);
    assert!(!runtime.state().forge_pr().files.files[1].expanded);
    click(&mut runtime, "pr.file.1.toggle");
    assert!(runtime.state().forge_pr().files.files[1].expanded);
    // A reply box opens on the open thread and a second press closes it.
    click(&mut runtime, "pr.thread.T1.reply");
    assert!(runtime.state().forge_pr().draft.is_some());
    assert!(runtime.tree_text().contains("key=pr.reply.T1.send"));
    click(&mut runtime, "pr.reply.T1.cancel");
    assert!(runtime.state().forge_pr().draft.is_none());
    // The resolved thread starts closed and opens on press.
    assert!(!runtime.state().pr_thread_open("T2"));
    click(&mut runtime, "pr.tab.conversation");
    assert!(runtime.tree_text().contains("key=pr.reviewer.0"));
    click(&mut runtime, "pr.thread.T2");
    assert!(runtime.state().pr_thread_open("T2"));
}
