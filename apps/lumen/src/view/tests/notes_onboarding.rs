//! View probes for the notes panel, onboarding card, crash dialog and About update channel.

use super::*;
use crate::state::ApprovalMode;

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
    // Language: picking a language applies at once; the step names stay reachable by key.
    click(&mut runtime, "onboarding.next");
    assert_eq!(runtime.state().onboarding().step().index(), 1);
    assert!(has_key(&runtime, "onboarding.lang.ko"));
    click(&mut runtime, "onboarding.lang.ko");
    assert_eq!(runtime.state().lang(), crate::state::Language::Ko);
    click(&mut runtime, "onboarding.lang.en");
    assert_eq!(runtime.state().lang(), crate::state::Language::En);
    // Appearance: the segmented control sets the theme.
    click(&mut runtime, "onboarding.next");
    assert_eq!(runtime.state().onboarding().step().index(), 2);
    click(&mut runtime, "onboarding.theme.light");
    assert_eq!(runtime.state().onboarding_theme(), 2);
    click(&mut runtime, "onboarding.theme.dark");
    assert_eq!(runtime.state().onboarding_theme(), 1);
    click(&mut runtime, "onboarding.next");
    assert_eq!(runtime.state().onboarding().step().index(), 3);
    assert!(runtime.tree_text().contains("Connect a provider"));
    // Notifications: the master switch and the sample notification.
    click(&mut runtime, "onboarding.next");
    assert_eq!(runtime.state().onboarding().step().index(), 4);
    assert!(has_key(&runtime, "onboarding.notifications.test"));
    let before = runtime.state().notification_status().enabled;
    click(&mut runtime, "onboarding.notifications.desktop");
    assert_ne!(runtime.state().notification_status().enabled, before);
    // Integrations, then chat or terminal.
    click(&mut runtime, "onboarding.next");
    assert_eq!(runtime.state().onboarding().step().index(), 5);
    assert!(has_key(&runtime, "onboarding.integrations.recheck"));
    click(&mut runtime, "onboarding.next");
    assert_eq!(runtime.state().onboarding().step().index(), 6);
    click(&mut runtime, "onboarding.surface.chat");
    assert_eq!(
        runtime.state().pane_prefs().agent_default_surface,
        crate::state::AgentSurface::Chat
    );
    click(&mut runtime, "onboarding.next");
    assert_eq!(runtime.state().onboarding().step().index(), 7);
    assert!(has_key(&runtime, "onboarding.approval.auto"));
    click(&mut runtime, "onboarding.approval.auto");
    assert_eq!(runtime.state().settings().approval_mode, ApprovalMode::Auto);
    click(&mut runtime, "onboarding.next");
    assert_eq!(runtime.state().onboarding().step().index(), 8);
    assert!(has_key(&runtime, "onboarding.folder"));
    assert!(has_key(&runtime, "onboarding.open_folder"));
    click(&mut runtime, "onboarding.open_folder");
    assert!(!runtime.state().onboarding_visible());
    assert!(data.join("onboarding.json").is_file());
    let tree = runtime.tree_text().to_owned();
    assert!(!tree.contains("Welcome to Lumen"));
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
