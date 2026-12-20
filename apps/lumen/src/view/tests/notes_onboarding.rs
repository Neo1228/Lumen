//! View probes for the notes panel, onboarding card, crash dialog and About update channel.

use super::*;
use crate::state::{ApprovalMode, Lang, SettingsPane, UpdateStatus};

const WIDE: (f32, f32) = (1512.0, 948.0);

fn has_key(runtime: &Runtime<State>, key: &str) -> bool {
    runtime
        .tree_text()
        .split_whitespace()
        .any(|token| token == format!("key={key}"))
}

#[test]
fn onboarding_card_steps_through_and_remembers_seen() {
    let dir = temp_dir("onboarding-card");
    let data = dir.join("data");
    let mut state = State::new_with_data_dir(data.clone());
    state.set_workspace(&dir);
    state.open_onboarding();
    let mut runtime = runtime_for(state, WIDE);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("Welcome to Lumen"), "{tree}");
    assert!(has_key(&runtime, "onboarding.next"));
    assert!(has_key(&runtime, "onboarding.skip"));
    click(&mut runtime, "onboarding.next");
    assert_eq!(runtime.state().onboarding().step().index(), 1);
    assert!(runtime.tree_text().contains("Connect a provider"));
    click(&mut runtime, "onboarding.next");
    assert_eq!(runtime.state().onboarding().step().index(), 2);
    assert!(has_key(&runtime, "onboarding.approval.auto"));
    click(&mut runtime, "onboarding.approval.auto");
    assert_eq!(runtime.state().settings().approval_mode, ApprovalMode::Auto);
    click(&mut runtime, "onboarding.next");
    assert_eq!(runtime.state().onboarding().step().index(), 3);
    assert!(has_key(&runtime, "onboarding.folder"));
    assert!(has_key(&runtime, "onboarding.open_folder"));
    click(&mut runtime, "onboarding.open_folder");
    assert!(!runtime.state().onboarding_visible());
    assert!(data.join("onboarding.json").is_file());
    let tree = runtime.tree_text().to_owned();
    assert!(!tree.contains("Welcome to Lumen"));
}

#[test]
fn onboarding_speaks_korean_and_reopens_from_palette() {
    let dir = temp_dir("onboarding-ko");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_language(Lang::Ko);
    state.execute_palette_command("onboarding");
    assert!(state.onboarding_visible());
    let runtime = runtime_for(state, WIDE);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("Lumen에 오신 것을 환영합니다"), "{tree}");
    assert!(tree.contains("다음"));
    assert!(tree.contains("건너뛰기"));
}

#[test]
fn crash_dialog_opens_on_next_start_and_dismisses() {
    let dir = temp_dir("crash-dialog");
    let data = dir.join("data");
    let _ = std::fs::create_dir_all(&data);
    let report = crate::state::CrashReport {
        message: "index out of bounds".to_owned(),
        location: "src/main.rs:4:1".to_owned(),
        thread: "main".to_owned(),
        version: "0.1.0".to_owned(),
        time: 1700000000,
    };
    let _ = std::fs::write(
        data.join("crash.json"),
        format!(
            "{{\"message\":\"{}\",\"location\":\"{}\",\"thread\":\"main\",\"version\":\"0.1.0\",\"time\":1}}",
            report.message, report.location
        ),
    );
    let state = State::new_with_data_dir(data.clone());
    assert!(state.crash_report().is_some());
    let mut runtime = runtime_for(state, WIDE);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("Lumen closed unexpectedly"), "{tree}");
    assert!(tree.contains("index out of bounds"));
    assert!(has_key(&runtime, "crash.open_folder"));
    assert!(has_key(&runtime, "crash.dismiss"));
    click(&mut runtime, "crash.dismiss");
    assert!(runtime.state().crash_report().is_none());
    assert!(!data.join("crash.json").exists());
}

#[test]
fn notes_tab_lists_notes_and_opens_them_with_live_split() {
    let dir = temp_dir("notes-view");
    let notes = dir.join(".lumen/notes");
    let _ = std::fs::create_dir_all(&notes);
    let _ = std::fs::write(
        notes.join("plan.md"),
        "# Release plan\n\nUnique preview phrase.\n",
    );
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&dir);
    state.show_notes();
    let mut runtime = runtime_for(state, WIDE);
    let tree = runtime.tree_text().to_owned();
    assert!(has_key(&runtime, "notes.new"), "{tree}");
    assert!(has_key(&runtime, "notes.split"));
    assert!(has_key(&runtime, "notes.row.plan.md"), "{tree}");
    // Open plan.md so the split preview shows its text.
    runtime.state_mut().open_note("plan.md");
    for _ in 0..20000 {
        if runtime.state().inspector().edit_mode {
            break;
        }
        runtime.state_mut().tick();
        std::thread::yield_now();
    }
    assert!(runtime.state().inspector().edit_mode);
    assert!(runtime.state().note_split_active());
    runtime.frame(0.0);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("Unique"), "{tree}");
    assert!(tree.contains("Release plan"), "{tree}");
    assert!(tree.contains("key=edit."), "{tree}");
}

#[test]
fn about_pane_shows_the_default_feed_and_update_preferences() {
    let dir = temp_dir("about-updates");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.show_settings_pane(SettingsPane::About);
    let runtime = runtime_for(state, WIDE);
    let tree = runtime.tree_text().to_owned();
    assert!(
        tree.contains("api.github.com/repos/Neo1228/Lumen/releases"),
        "{tree}"
    );
    assert!(has_key(&runtime, "settings.update-check"));
    // Nothing is requested until the user presses Check now: no background mode by default.
    assert_eq!(runtime.state().update_status(), &UpdateStatus::Idle);
    assert!(has_key(&runtime, "update-mode-notify"), "{tree}");
    assert!(has_key(&runtime, "update-channel-beta"));
}

#[test]
fn onboarding_stepper_jumps_between_steps_and_primary_shows_enter_hint() {
    let dir = temp_dir("onboarding-stepper");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&dir);
    state.open_onboarding();
    let mut runtime = runtime_for(state, WIDE);
    let tree = runtime.tree_text().to_owned();
    for index in 0..4 {
        assert!(
            has_key(&runtime, &format!("onboarding.step.{index}")),
            "missing step bar {index}: {tree}"
        );
    }
    assert!(tree.contains("↵"), "primary action key hint: {tree}");
    click(&mut runtime, "onboarding.step.2");
    assert_eq!(runtime.state().onboarding().step().index(), 2);
    assert!(has_key(&runtime, "onboarding.approval.auto"));
    click(&mut runtime, "onboarding.step.0");
    assert_eq!(runtime.state().onboarding().step().index(), 0);
    assert!(runtime.tree_text().contains("Welcome to Lumen"));
}

#[test]
fn tour_overlay_steps_open_from_settings_and_persist_seen() {
    let dir = temp_dir("tour-view");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.handle_resize(1512.0, 1800.0);
    state.show_settings();
    let mut runtime = runtime_for(state, (1512.0, 1800.0));
    assert!(has_key(&runtime, "settings.tour.show"));
    click(&mut runtime, "settings.tour.show");
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("key=tour.dialog"), "{tree}");
    assert!(tree.contains("Workspaces and worktrees"), "{tree}");
    assert!(tree.contains("1 of 5"), "{tree}");
    click(&mut runtime, "tour.next");
    assert!(runtime.tree_text().contains("Agents and parallel runs"));
    click(&mut runtime, "tour.back");
    assert!(runtime.tree_text().contains("Workspaces and worktrees"));
    click(&mut runtime, "tour.skip");
    assert!(!runtime.state().tour_visible());
    assert!(runtime.state().settings_ui().prefs().tour_seen);
}
