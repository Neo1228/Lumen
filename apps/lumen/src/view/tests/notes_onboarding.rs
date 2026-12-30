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
fn nothing_connected_offers_one_action_in_composer_and_picker() {
    let dir = temp_dir("onboarding-empty");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.forget_connections();
    let mut runtime = runtime_for(state, WIDE);
    click(&mut runtime, "ctrl.model");
    assert!(runtime.state().onboarding_visible());
    runtime.state_mut().onboarding_finish();
    runtime.state_mut().set_picker(PickerKind::Models);
    runtime.frame(0.0);
    assert!(has_key(&runtime, "picker.connect"));
}

#[test]
fn every_unusable_row_of_the_card_and_picker_runs_its_fix() {
    let dir = temp_dir("provider-fixes");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.forget_connections();
    state.open_onboarding();
    let mut runtime = runtime_for(state, WIDE);
    for provider in ["claude-cli", "codex-cli", "opengateway", "anthropic"] {
        assert!(
            has_key(&runtime, &format!("onboarding.fix.{provider}")),
            "{provider}"
        );
    }
    click(&mut runtime, "onboarding.fix.claude-cli");
    assert!(
        runtime.state().agent_command_prompt().is_some(),
        "Install asks first"
    );
    runtime.state_mut().agent_command_cancel();
    runtime.frame(0.0);
    click(&mut runtime, "onboarding.fix.anthropic");
    assert_eq!(
        runtime.state().settings_ui().pane(),
        crate::state::SettingsPane::Accounts
    );
    assert!(!runtime.state().onboarding_visible());
    click(&mut runtime, "onboarding.return");
    assert!(runtime.state().onboarding_visible(), "the flow comes back");

    let mut state = State::new_with_data_dir(dir.join("picker"));
    state.forget_connections();
    assert!(state.add_fake_model("fake", "works", |_, _| {}));
    assert!(state.add_unavailable_model("gemini", "needs-key"));
    state.set_picker(PickerKind::Models);
    let mut runtime = runtime_for(state, WIDE);
    let row = "pick.gemini::needs-key";
    assert!(
        runtime.tree_text().contains("Add key"),
        "{}",
        runtime.tree_text()
    );
    click(&mut runtime, row);
    assert_eq!(
        runtime.state().settings_ui().pane(),
        crate::state::SettingsPane::Accounts
    );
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
    assert!(tree.contains("Connect a provider"), "{tree}");
    assert!(has_key(&runtime, "onboarding.next"));
    assert!(has_key(&runtime, "onboarding.skip"));
    click(&mut runtime, "onboarding.next");
    assert_eq!(runtime.state().onboarding().step().index(), 1);
    assert!(has_key(&runtime, "onboarding.folder"));
    click(&mut runtime, "onboarding.open_folder");
    assert_eq!(runtime.state().onboarding().step().index(), 2);
    click(&mut runtime, "onboarding.approval.auto");
    assert_eq!(runtime.state().settings().approval_mode, ApprovalMode::Auto);
    click(&mut runtime, "onboarding.next");
    assert!(!runtime.state().onboarding_visible());
    assert!(data.join("onboarding.json").is_file());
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
    // The file is read on a worker: wait by deadline, not by a count of yields.
    lumen_common::testutil::wait_for("the note to open in the editor", || {
        runtime.state_mut().tick();
        runtime.state().inspector().edit_mode
    });
    assert!(runtime.state().note_split_active());
    runtime.frame(0.0);
    let tree = runtime.tree_text().to_owned();
    assert!(tree.contains("Unique"), "{tree}");
    assert!(tree.contains("Release plan"), "{tree}");
    assert!(tree.contains("key=edit."), "{tree}");
}
