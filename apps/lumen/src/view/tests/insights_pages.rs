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

/// Work panes with many rows, long paths, empty and error states. Added here when a pane gains a
/// state that can grow.
const PANE_SCENES: &[&str] = &[
    "scm",
    "scm-tree",
    "scm-history-loading",
    "scm-history-failed",
    "forge-tasks",
    "forge-pr",
    "forge-pr-files",
    "forge-checks",
    "forge-checks-failed",
    "forge-projects-failed",
    "dashboard",
    "stats",
    "inbox",
    "inbox-populated",
    "orchestration",
    "history",
    "artifacts",
    "mobile-page",
    "terminal-chips",
    "terminal-empty",
    "browser-live",
    "browser-error",
    "inspector-sessions",
    "inspector-sessions-empty",
];

/// Every pane scene keeps its text inside its box in all eleven languages, in a narrow short
/// window as well as a small laptop one.
#[test]
fn work_panes_hold_long_translations_in_small_windows() {
    let mut failures = std::collections::BTreeSet::new();
    for name in PANE_SCENES {
        let (state, _dir) = scene_state(name);
        let mut runtime = runtime_for(state, (760.0, 560.0));
        for language in crate::state::Lang::ALL {
            runtime.state_mut().set_language(language);
            for width in [760.0, 1100.0] {
                runtime.state_mut().handle_resize(width, 560.0);
                runtime.resize(width, 560.0);
                runtime.mark_dirty();
                runtime.frame(0.0);
                let mut findings = Vec::new();
                fit_audit::audit_runtime(&runtime, name, "panes", &mut findings);
                failures.extend(
                    findings
                        .iter()
                        .filter(|finding| {
                            matches!(
                                finding.category,
                                "text-overflow"
                                    | "text-clipped"
                                    | "outside-window"
                                    | "text-overlap"
                            )
                        })
                        .map(|finding| {
                            format!(
                                "{name} {language:?} {width} {} {} {}",
                                finding.category, finding.key, finding.detail
                            )
                        }),
                );
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} finding(s):\n{}",
        failures.len(),
        failures.into_iter().collect::<Vec<_>>().join("\n")
    );
}

/// The titles of every `inline_empty` caller, plus the two-line cap for user-provided ones.
#[test]
fn inline_empty_titles_fit_the_narrowest_panel_in_every_language() {
    const TITLES: &[&str] = &[
        "agents.no_sessions",
        "agents.no_matching_sessions",
        "git.branch.empty",
        "git.stash.empty",
        "git.history.empty",
        "inspector.notes.empty",
        "inspector.search.no_matches",
        "settings_a.bot_sidebar.no_match",
        "board.no_workspaces",
        "shell.popovers.no_accounts",
        "shell.status.no_attention",
        "shell.status.ssh_none",
        "quick.empty",
        "forge.checks.none",
        "forge.pr.files.none",
        "browser.history.empty",
        "browser.bookmarks.empty",
        "browser.downloads.empty",
        "browser.no_open_pages",
        "history.empty_title",
        "skills.empty_title",
    ];
    // The browser's page list is the narrowest surface that shows the widget.
    const NARROWEST: f32 = 216.0;
    // Whole sentences: two lines hold them in the library drawer and in an inspector at its
    // usual width; narrower than that they end in an ellipsis (full text in the access label).
    const SENTENCE: f32 = 320.0;
    let (mut state, _dir) = scene_state("inbox");
    lumen_framework::install_renderer_measure();
    let size = crate::view::theme::TextRole::Label.style().size;
    for language in crate::state::Lang::ALL {
        state.set_language(language);
        // `tr` reads the language the view installed for this thread.
        crate::view::i18n::set_lang(state.lang());
        for message in TITLES {
            let width = if matches!(*message, "browser.bookmarks.empty" | "agents.no_sessions") {
                SENTENCE
            } else {
                NARROWEST
            };
            let room = width - 2.0 * crate::view::theme::SPACE_MD;
            let title = crate::view::i18n::tr(message);
            assert_ne!(&title, message, "unknown message {message}");
            let lines = crate::view::text::wrap_to_width(&title, size, room, false);
            assert!(lines.len() <= 2, "{language:?} {message}: {lines:?}");
            for line in &lines {
                let shaped = crate::view::text::text_width_px(line, size, false);
                assert!(
                    shaped <= room,
                    "{language:?} {message}: {line:?} is {shaped}"
                );
            }
        }
    }
    // A user-provided title (a commit subject) is cut at two lines and kept whole for
    // assistive technology.
    const SUBJECT: &str =
        "Rework the reconnect backoff so a flapping server is not retried at full speed";
    fn long_title(_state: &State, _cx: &mut lumen_framework::Cx<State>) -> El {
        crate::view::widgets::inline_empty(SUBJECT, "", 216.0)
    }
    let mut runtime = Runtime::new(state, long_title, (216.0, 200.0), Env::default());
    runtime.frame(0.0);
    let tree = runtime.tree_text();
    assert!(tree.contains(SUBJECT), "{tree}");
    assert!(tree.contains('…'), "the third line is cut: {tree}");
}
