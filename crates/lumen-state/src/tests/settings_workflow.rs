//! Tasks, Browser, Artifacts and Quick commands settings: values persist and reach their users.

use lumen_integrations::forge::MergeMethod;

use super::support::*;
use crate::*;

#[test]
fn task_defaults_persist_and_apply_to_the_first_load() {
    let (mut state, dir) = fresh_state("wf-tasks");
    state.settings_set_tasks_source(TaskSourceFilter::Linear);
    state.settings_set_tasks_kind(TaskKindFilter::Issues);
    state.settings_set_tasks_state(TaskStateFilter::All);
    state.settings_set_merge_method(MergeMethod::Squash);
    let reloaded = reload(&dir);
    let prefs = reloaded.settings_ui().workflow();
    assert_eq!(prefs.task_source(), TaskSourceFilter::Linear);
    assert_eq!(prefs.task_kind(), TaskKindFilter::Issues);
    assert_eq!(prefs.task_state(), TaskStateFilter::All);
    assert_eq!(prefs.merge_method(), MergeMethod::Squash);
    let mut reloaded = reloaded;
    reloaded.apply_task_defaults();
    assert_eq!(reloaded.forge_tasks().source, TaskSourceFilter::Linear);
    assert_eq!(reloaded.forge_tasks().kind, TaskKindFilter::Issues);
    assert_eq!(reloaded.forge_tasks().state, TaskStateFilter::All);
}

#[test]
fn search_engine_builds_encoded_urls_and_rejects_schemes() {
    let google = SearchEngine::Google;
    assert_eq!(
        google.search_url("rust lifetimes & traits").as_deref(),
        Some("https://www.google.com/search?q=rust+lifetimes+%26+traits")
    );
    assert!(google.search_url("ftp://host/file").is_none());
    assert!(google.search_url("  ").is_none());
    assert!(google.search_url("a\u{7}b").is_none());
    assert!(
        SearchEngine::DuckDuckGo
            .search_url("한")
            .is_some_and(|url| url.ends_with("%ED%95%9C"))
    );
}

#[test]
fn browser_home_is_validated_and_saved() {
    let (mut state, dir) = fresh_state("wf-home");
    state.settings_set_text(SettingsField::BrowserHome, "docs.rs");
    state.settings_save_browser_home();
    assert_eq!(state.browser_home(), "https://docs.rs");
    state.settings_set_text(SettingsField::BrowserHome, "ftp://nope.test");
    state.settings_save_browser_home();
    assert_eq!(state.browser_home(), "https://docs.rs");
    assert_eq!(reload(&dir).browser_home(), "https://docs.rs");
    state.settings_set_text(SettingsField::BrowserHome, "");
    state.settings_save_browser_home();
    assert_eq!(state.browser_home(), "");
}

#[test]
fn search_engine_choice_persists() {
    let (mut state, dir) = fresh_state("wf-engine");
    state.settings_set_search_engine(SearchEngine::Brave);
    assert_eq!(reload(&dir).browser_search_engine(), SearchEngine::Brave);
}

#[test]
fn artifact_limits_persist_and_are_clamped() {
    let (mut state, dir) = fresh_state("wf-artifacts");
    state.settings_set_artifact_preview(16);
    state.settings_set_artifact_limit(100);
    let reloaded = reload(&dir);
    let prefs = reloaded.settings_ui().workflow();
    assert_eq!(prefs.artifact_preview_bytes(), 16 * 1024);
    assert_eq!(prefs.artifact_limit(), 100);
    let wild = WorkflowPrefs {
        artifact_preview_kib: 0,
        artifact_limit: u32::MAX,
        ..WorkflowPrefs::default()
    };
    assert_eq!(wild.artifact_preview_bytes(), 4 * 1024);
    assert_eq!(wild.artifact_limit(), 5000);
}

#[test]
fn quick_command_form_adds_to_the_saved_list() {
    let (mut state, dir) = fresh_state("wf-quick");
    state.settings_quick_add();
    assert!(
        state.quick_commands().is_empty(),
        "empty command is refused"
    );
    state.settings_set_text(SettingsField::QuickLabel, "Tests");
    state.settings_set_text(SettingsField::QuickCommand, "cargo test");
    state.settings_quick_add();
    assert_eq!(state.quick_commands().len(), 1);
    assert_eq!(state.quick_commands()[0].label, "Tests");
    assert_eq!(state.settings_ui().text(SettingsField::QuickCommand), "");
    assert_eq!(reload(&dir).quick_commands().len(), 1);
    state.remove_quick_command(0);
    assert!(state.quick_commands().is_empty());
}

#[test]
fn damaged_workflow_file_falls_back_to_defaults() {
    let (state, dir) = fresh_state("wf-damaged");
    drop(state);
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::write(dir.join("data").join("workflow.json"), "{ nope").unwrap();
    let reloaded = reload(&dir);
    assert_eq!(*reloaded.settings_ui().workflow(), WorkflowPrefs::default());
}

#[test]
fn git_settings_persist_and_shape_worktrees_and_commit_prompts() {
    let (mut state, dir) = fresh_state("wf-git");
    state.settings_set_text(SettingsField::GitBranchPrefix, "feature/");
    state.settings_save_branch_prefix();
    state.settings_set_text(SettingsField::GitBranchPrefix, "bad prefix~");
    state.settings_save_branch_prefix();
    assert_eq!(state.settings_ui().workflow().branch_prefix, "feature/");
    state.settings_set_worktree_location(true);
    state.settings_set_commit_conventional(true);
    state.settings_set_fetch_minutes(15);
    state.settings_set_text(SettingsField::GitCommitHint, "mention the ticket");
    state.settings_save_commit_hint();
    let reloaded = reload(&dir);
    let prefs = reloaded.settings_ui().workflow();
    assert_eq!(prefs.branch_prefix, "feature/");
    assert!(prefs.worktrees_in_data_dir());
    assert!(prefs.commit_conventional());
    assert_eq!(prefs.fetch_minutes, 15);
    assert_eq!(prefs.commit_hint, "mention the ticket");
    assert!(
        reloaded
            .worktree_location_dir()
            .is_some_and(|dir| dir.ends_with("worktrees"))
    );
}

#[test]
fn auto_fetch_stays_off_without_an_interval_or_repository() {
    let (mut state, _dir) = fresh_state("wf-fetch");
    assert!(!state.poll_auto_fetch());
    state.settings_set_fetch_minutes(5);
    assert!(
        !state.poll_auto_fetch(),
        "no repository snapshot, nothing to fetch"
    );
}

#[test]
fn feature_flags_gate_real_behaviour_and_persist() {
    use crate::FeatureFlag;
    let (mut state, dir) = fresh_state("flags");
    assert!(state.feature_enabled(FeatureFlag::MultiWindow));
    state.set_feature(FeatureFlag::MultiWindow, false);
    assert!(!state.feature_enabled(FeatureFlag::MultiWindow));
    state.new_window();
    assert!(state.status().contains("Experimental"));
    state.set_feature(FeatureFlag::Tour, false);
    state.open_tour();
    assert!(!state.tour_visible());
    let saved = std::fs::read_to_string(dir.join("data").join("workflow.json")).unwrap();
    assert!(saved.contains("multi-window"));
    state.settings_reset_features();
    assert!(state.feature_enabled(FeatureFlag::MultiWindow));
    state.open_tour();
    assert!(state.tour_visible());
}

#[test]
fn remote_hosts_validate_save_and_build_the_ssh_command() {
    use crate::SettingsField;
    let (mut state, _dir) = fresh_state("remote-hosts");
    state.settings_set_text(SettingsField::RemoteHost, "bad host;rm");
    state.settings_remote_add();
    assert!(state.remote_hosts().is_empty());
    state.settings_set_text(SettingsField::RemoteHost, "build.internal");
    state.settings_set_text(SettingsField::RemoteLabel, "Build box");
    state.settings_set_text(SettingsField::RemotePort, "70000");
    state.settings_remote_add();
    assert!(state.remote_hosts().is_empty());
    state.settings_set_text(SettingsField::RemotePort, "2200");
    state.settings_remote_add();
    assert_eq!(state.remote_hosts().len(), 1);
    assert_eq!(
        state.remote_hosts()[0].ssh_command(),
        "ssh -p 2200 lumen@build.internal"
    );
    state.settings_set_text(SettingsField::RemoteHost, "build.internal");
    state.settings_set_text(SettingsField::RemotePort, "2200");
    state.settings_remote_add();
    assert_eq!(state.remote_hosts().len(), 1, "duplicates are refused");
    state.settings_remote_remove(0);
    assert!(state.remote_hosts().is_empty());
}

#[test]
fn default_base_branch_is_validated_and_saved() {
    use crate::SettingsField;
    let (mut state, _dir) = fresh_state("base-branch");
    state.settings_set_text(SettingsField::GitDefaultBase, "origin/main");
    state.settings_save_default_base();
    assert_eq!(state.settings_ui().workflow().default_base, "origin/main");
    state.settings_set_text(SettingsField::GitDefaultBase, "bad..name");
    state.settings_save_default_base();
    assert_eq!(state.settings_ui().workflow().default_base, "origin/main");
}

#[test]
fn disabling_a_shortcut_keeps_its_chords_for_enable() {
    let (mut state, _dir) = fresh_state("shortcut-disable");
    let before = state.shortcut_groups();
    let row = before
        .iter()
        .flat_map(|group| group.rows.iter())
        .find(|row| !row.fixed && !row.chords.is_empty())
        .expect("a bound action")
        .clone();
    state.disable_shortcut(row.id);
    let after = state
        .shortcut_groups()
        .into_iter()
        .flat_map(|group| group.rows)
        .find(|candidate| candidate.id == row.id)
        .unwrap();
    assert!(after.chords.is_empty() && after.modified && after.restorable);
    state.enable_shortcut(row.id);
    let restored = state
        .shortcut_groups()
        .into_iter()
        .flat_map(|group| group.rows)
        .find(|candidate| candidate.id == row.id)
        .unwrap();
    assert_eq!(restored.chords, row.chords);
    assert!(!restored.restorable);
    assert!(state.shortcut_conflicts().is_empty());
}

#[test]
fn git_branch_prefix_modes_removal_and_pr_defaults_persist() {
    use crate::settings::SettingsField;
    let (mut state, dir) = fresh_state("wf-git-modes");
    let prefs = state.settings_ui().workflow();
    assert_eq!(prefs.branch_prefix_for("Ana Lee"), "wt/");
    state.settings_set_branch_prefix_mode_choice("git-username");
    assert_eq!(
        state.settings_ui().workflow().branch_prefix_for("Ana Lee"),
        "ana-lee/"
    );
    state.settings_set_branch_prefix_mode_choice("none");
    assert_eq!(
        state.settings_ui().workflow().branch_prefix_for("Ana Lee"),
        ""
    );
    state.settings_set_branch_prefix_mode_choice("custom");
    assert!(state.settings_ui().workflow().delete_branch_on_remove);
    state.settings_set_delete_branch_on_remove(false);
    state.settings_set_pr_generate_on_open(false);
    state.settings_set_text(SettingsField::GitCommitPrompt, "Custom prompt {diff}");
    state.settings_save_commit_prompt();
    let reloaded = reload(&dir);
    let prefs = reloaded.settings_ui().workflow();
    assert_eq!(prefs.branch_prefix_mode, "custom");
    assert!(!prefs.delete_branch_on_remove);
    assert!(!prefs.pr_generate_on_open);
    assert_eq!(prefs.commit_prompt, "Custom prompt {diff}");
    assert_eq!(
        reloaded.settings_ui().text(SettingsField::GitCommitPrompt),
        ""
    );
    let mut reloaded = reloaded;
    reloaded.enter_settings_pane_for_test(SettingsPane::Git);
    assert_eq!(
        reloaded.settings_ui().text(SettingsField::GitCommitPrompt),
        "Custom prompt {diff}"
    );
}

#[test]
fn diff_default_layout_follows_the_preference() {
    let (mut state, _dir) = fresh_state("wf-diff-layout");
    assert_eq!(state.default_diff_layout(), DiffLayout::Inline);
    state.set_diff_default_view(DiffDefaultView::SideBySide);
    assert_eq!(state.default_diff_layout(), DiffLayout::Split);
    state.set_diff_default_view(DiffDefaultView::Inline);
    assert_eq!(state.default_diff_layout(), DiffLayout::Inline);
}
