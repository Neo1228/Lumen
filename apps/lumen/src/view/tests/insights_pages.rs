//! View probes for the Stats, Session history, Artifacts and Skills pages and the Accounts
//! section in Settings plus the model picker profile chip.

use super::*;
use crate::state::{PageKind, SkillKind};

const WIDE: (f32, f32) = (1512.0, 948.0);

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
    click(&mut runtime, "history.more.s1");
    menu_click(&mut runtime, "Fork");
    assert_eq!(runtime.state().sessions().len(), 4);
    click(&mut runtime, "history.open.s2");
    assert_eq!(runtime.state().page(), None);
    assert_eq!(
        runtime.state().active_session().map(|s| s.id.as_str()),
        Some("s2")
    );
}

#[test]
fn skills_page_lists_entries_toggles_and_creates_from_template() {
    let (state, _dir) = scene_state("skills");
    assert_eq!(state.page(), Some(PageKind::Skills));
    let mut runtime = runtime_for(state, WIDE);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("key=page.surface.skills"), "{tree}");
    assert!(tree.contains("key=skills.item.0"));
    assert!(tree.contains("key=page.skills.new"));
    assert!(tree.contains("release-notes"));
    assert!(tree.contains("rust-review"));
    assert!(tree.contains("review"));
    let before = runtime.state().skills_visible().len();
    click(&mut runtime, "page.skills.new");
    menu_click(&mut runtime, "New skill");
    let created = runtime
        .state()
        .skills_visible()
        .iter()
        .find(|entry| entry.kind == SkillKind::Skill && entry.name == "new-skill")
        .map(|entry| entry.path.clone())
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
    menu_click(&mut runtime, "Skills");
    assert_eq!(
        runtime.state().skills_filter(),
        crate::state::SkillFilter::Skills
    );
}

#[test]
fn settings_accounts_section_switches_profiles_and_edits_fields() {
    let (state, _dir) = scene_state("settings-accounts");
    let mut runtime = runtime_for(state, WIDE);
    click(&mut runtime, "settings.nav.accounts");
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("Provider accounts"), "{tree}");
    assert!(
        tree.contains("key=settings.account.use.fast-lane"),
        "{tree}"
    );
    assert!(
        !tree.contains("key=settings.field.account-name"),
        "the form waits until it is needed"
    );
    assert!(tree.contains("Work gateway"), "{tree}");
    assert!(tree.contains("Fast lane"));
    assert!(!tree.contains("sk-work-0001"), "keys are never shown");
    click(&mut runtime, "settings.account.use.fast-lane");
    assert_eq!(runtime.state().account_active_name(), "Fast lane");
    click(&mut runtime, "settings.account.more.work-gateway");
    menu_click(&mut runtime, "Edit");
    assert!(
        runtime
            .tree_text()
            .contains("key=settings.field.account-name")
    );
    assert_eq!(
        runtime
            .state()
            .settings_ui()
            .text(crate::state::SettingsField::AccountName),
        "Work gateway"
    );
    runtime.state_mut().handle_scroll(-600.0);
    runtime.frame(0.0);
    click(&mut runtime, "settings.account.save");
    assert!(
        runtime.state().status().contains("Saved profile"),
        "status={:?}",
        runtime.state().status()
    );
}

#[test]
fn skills_search_with_no_hit_says_no_matches() {
    let (mut state, _dir) = scene_state("skills");
    state.skills_set_query("zzzz-no-such-skill");
    let runtime = runtime_for(state, WIDE);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("key=skills.empty"), "{tree}");
    assert!(tree.contains("No matches"), "{tree}");
    assert!(!tree.contains("No skills or commands yet"), "{tree}");
}
