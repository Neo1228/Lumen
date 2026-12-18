//! View probes for the Stats, Session history, Artifacts and Skills pages and the Accounts
//! section in Settings plus the model picker profile chip.

use super::*;
use crate::state::{PageKind, PickerKind, SettingsPane, SkillKind};

const WIDE: (f32, f32) = (1512.0, 948.0);

fn has_key(runtime: &Runtime<State>, key: &str) -> bool {
    runtime
        .tree_text()
        .split_whitespace()
        .any(|token| token == format!("key={key}"))
}

fn scene_state(name: &str) -> (State, TempDir) {
    let dir = temp_dir(&format!("page-{name}"));
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&dir);
    assert!(state.apply_scene(name), "scene {name}");
    (state, dir)
}

#[test]
fn stats_page_renders_charts_cards_and_exports_csv() {
    let (state, dir) = scene_state("stats");
    assert_eq!(state.page(), Some(PageKind::Stats));
    let mut runtime = runtime_for(state, WIDE);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("key=page.surface.stats"), "{tree}");
    assert!(tree.contains("key=stats.chart.tokens"));
    assert!(tree.contains("key=stats.chart.cost"));
    assert!(tree.contains("key=stats.models"));
    assert!(tree.contains("key=stats.sessions"));
    assert!(tree.contains("Tokens per day"));
    assert!(tree.contains("deepseek/deepseek-v4.1-flash-eco"));
    click(&mut runtime, "stats.range.7d");
    assert_eq!(
        runtime.state().stats_range(),
        crate::state::StatsRange::SevenDays
    );
    click(&mut runtime, "stats.range.All");
    assert_eq!(runtime.state().stats_range(), crate::state::StatsRange::All);
    click(&mut runtime, "stats.export");
    assert!(runtime.state().status().contains("Exported usage"));
    let exports = dir.join("data/exports");
    let csv: Vec<_> = std::fs::read_dir(&exports)
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| entry.file_name().to_string_lossy().ends_with(".csv"))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(csv.len(), 1);
}

#[test]
fn stats_page_closes_from_its_header() {
    let (state, _dir) = scene_state("stats");
    let mut runtime = runtime_for(state, WIDE);
    assert!(has_key(&runtime, "page.close.stats"));
    click(&mut runtime, "page.close.stats");
    assert_eq!(runtime.state().page(), None);
    assert!(!runtime.tree_text().contains("key=page.surface.stats"));
}

#[test]
fn history_page_filters_selects_forks_and_opens_a_session() {
    let (state, _dir) = scene_state("history");
    let mut runtime = runtime_for(state, WIDE);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("key=page.surface.history"), "{tree}");
    assert!(tree.contains("key=history.row.0"));
    assert!(tree.contains("key=history.filter.workspace"));
    assert!(tree.contains("key=history.filter.model"));
    assert!(tree.contains("key=history.filter.range"));
    assert!(tree.contains("key=history.filter.errors"));
    assert!(tree.contains("Stream reconnect fix"));
    click(&mut runtime, "history.select.s1");
    assert_eq!(runtime.state().history_selected_count(), 1);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("key=history.bulk"));
    assert!(tree.contains("key=history.bulk.delete"));
    click(&mut runtime, "history.bulk.all");
    assert_eq!(runtime.state().history_selected_count(), 3);
    click(&mut runtime, "history.filter.errors");
    assert!(runtime.state().history_errors_only());
    click(&mut runtime, "history.filter.errors");
    assert!(!runtime.state().history_errors_only());
    click(&mut runtime, "history.fork.s1");
    assert_eq!(runtime.state().sessions().len(), 4);
    click(&mut runtime, "history.open.s2");
    assert_eq!(runtime.state().page(), None);
    assert_eq!(
        runtime.state().active_session().map(|s| s.id.as_str()),
        Some("s2")
    );
}

#[test]
fn artifacts_page_lists_files_previews_text_and_selects_rows() {
    let (state, dir) = scene_state("artifacts");
    assert_eq!(state.page(), Some(PageKind::Artifacts));
    let mut runtime = runtime_for(state, WIDE);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("key=page.surface.artifacts"), "{tree}");
    assert!(tree.contains("key=artifacts.item.0"));
    assert!(tree.contains("key=artifacts.copy.path"));
    assert!(tree.contains("key=artifacts.copy.content"));
    assert!(tree.contains("key=artifacts.reveal"));
    assert!(tree.contains("pub fn run"), "preview text: {tree}");
    assert!(tree.contains("src/pipeline.rs"));
    click(&mut runtime, "artifacts.item.1");
    assert_eq!(runtime.state().artifacts_selected(), 1);
    let preview = runtime
        .state()
        .artifacts_preview()
        .cloned()
        .unwrap_or_default();
    assert!(preview.path.ends_with("docs/notes.md"), "{}", preview.path);
    assert!(preview.text.contains("Pipeline notes"));
    let _ = dir;
}

#[test]
fn skills_page_lists_entries_toggles_and_creates_from_template() {
    let (state, _dir) = scene_state("skills");
    assert_eq!(state.page(), Some(PageKind::Skills));
    let mut runtime = runtime_for(state, WIDE);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("key=page.surface.skills"), "{tree}");
    assert!(tree.contains("key=skills.item.0"));
    assert!(tree.contains("key=skills.new.skill"));
    assert!(tree.contains("key=skills.new.command"));
    assert!(tree.contains("release-notes"));
    assert!(tree.contains("rust-review"));
    assert!(tree.contains("review"));
    let before = runtime.state().skills_visible().len();
    click(&mut runtime, "skills.new.skill");
    let created = runtime
        .state()
        .skills_visible()
        .iter()
        .find(|entry| entry.kind == SkillKind::Skill && entry.name == "new-skill")
        .map(|entry| entry.path.to_path_buf())
        .expect("new skill entry");
    assert!(
        created.is_file(),
        "template written at {}",
        created.display()
    );
    let after = runtime.state().skills_visible().len();
    assert_eq!(after, before + 1);
    let created_hint = runtime.state().status().to_owned();
    assert!(created_hint.contains("Created skill"), "{created_hint}");
    let target = runtime
        .state()
        .skills_visible()
        .iter()
        .find(|entry| entry.kind == SkillKind::Skill && entry.name == "new-skill")
        .map(|entry| entry.path.to_string_lossy().into_owned())
        .unwrap_or_default();
    let index = runtime
        .state()
        .skills_visible()
        .iter()
        .position(|entry| entry.path.to_string_lossy() == target)
        .unwrap_or(0);
    click(&mut runtime, &format!("skills.toggle.{index}"));
    assert!(
        runtime
            .state()
            .skills_visible()
            .iter()
            .any(|entry| entry.name == "new-skill" && !entry.enabled)
    );
    click(&mut runtime, "skills.filter");
    assert_eq!(
        runtime.state().skills_filter(),
        crate::state::SkillFilter::Skills
    );
}

#[test]
fn settings_accounts_section_switches_profiles_and_edits_fields() {
    let (state, _dir) = scene_state("settings-accounts");
    let mut runtime = runtime_for(state, WIDE);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("Provider accounts"), "{tree}");
    assert!(
        tree.contains("key=settings.account.use.fast-lane"),
        "{tree}"
    );
    assert!(tree.contains("key=settings.field.account-name"));
    assert!(tree.contains("key=settings.account.save"));
    assert!(tree.contains("Work gateway"), "{tree}");
    assert!(tree.contains("Fast lane"));
    assert!(!tree.contains("sk-work-0001"), "keys are never shown");
    click(&mut runtime, "settings.account.use.fast-lane");
    assert_eq!(runtime.state().account_active_name(), "Fast lane");
    click(&mut runtime, "settings.account.edit.work-gateway");
    assert_eq!(
        runtime
            .state()
            .settings_ui()
            .text(crate::state::SettingsField::AccountName),
        "Work gateway"
    );
    click(&mut runtime, "settings.account.save");
    assert!(runtime.state().status().contains("Saved profile"));
}

#[test]
fn model_picker_shows_the_account_chip_and_switches_profiles() {
    let (mut state, _dir) = scene_state("settings-accounts");
    state.select_center_chat();
    state.set_picker(PickerKind::Models);
    let mut runtime = runtime_for(state, WIDE);
    assert!(has_key(&runtime, "picker.account"));
    assert!(runtime.tree_text().contains("Account: Work gateway"));
    click(&mut runtime, "picker.account");
    assert_eq!(runtime.state().account_active_name(), "Fast lane");
    assert!(runtime.state().settings_ui().pane() != SettingsPane::About);
}
