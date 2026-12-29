//! The folder review screen, export redaction, the prompt outline and agent presets.

use std::fs;

use lumen_core::session::Msg;

use super::support::{fresh_state, wait_until};
use crate::{JumpFilter, State, TrustChange, TrustKind};

fn row(state: &State, kind: TrustKind) -> Option<crate::TrustItem> {
    state
        .trust_state()?
        .items
        .iter()
        .find(|item| item.kind == kind)
        .cloned()
}

#[test]
fn the_folder_review_grants_what_it_showed_and_marks_later_changes() {
    let (mut state, _dir) = fresh_state("folder-review");
    let lumen = state.ws.cwd.join(".lumen");
    fs::create_dir_all(&lumen).expect("folder");
    fs::write(
        lumen.join("hooks.json"),
        r#"{"on_turn_complete":["echo hi"]}"#,
    )
    .expect("hooks");
    fs::write(
        state.ws.cwd.join(".envrc"),
        "export API_KEY=sk-ant-api03-abcdefghijklmnopqrstuvwxyz\n",
    )
    .expect("envrc");

    state.open_trust_workspace_dialog();
    let hooks = row(&state, TrustKind::Hooks).expect("hooks row");
    assert!(hooks.pending && hooks.open && hooks.preview.contains("echo hi"));
    let envrc = row(&state, TrustKind::Envrc).expect("envrc row");
    assert!(!envrc.preview.contains("abcdefghij"), "{}", envrc.preview);
    state.trust_accept();
    assert!(lumen_workspace::hooks::pending_trust(&state.host.data_dir, &state.ws.cwd).is_none());

    state.open_trust_workspace_dialog();
    let screen = state.trust_state().expect("screen");
    assert!(!screen.needs_grant());
    assert!(
        screen
            .items
            .iter()
            .all(|item| item.change == TrustChange::Unchanged)
    );
    state.trust_cancel();

    fs::write(state.ws.cwd.join(".envrc"), "export B=2\n").expect("envrc");
    state.open_trust_workspace_dialog();
    assert_eq!(
        row(&state, TrustKind::Envrc).map(|item| item.change),
        Some(TrustChange::Changed)
    );
}

#[test]
fn a_hook_edited_while_the_screen_is_open_is_not_trusted() {
    let (mut state, _dir) = fresh_state("folder-review-race");
    let lumen = state.ws.cwd.join(".lumen");
    fs::create_dir_all(&lumen).expect("folder");
    let file = lumen.join("hooks.json");
    fs::write(&file, r#"{"on_turn_complete":["echo seen"]}"#).expect("hooks");
    state.open_trust_workspace_dialog();
    fs::write(&file, r#"{"on_turn_complete":["echo swapped"]}"#).expect("hooks");
    state.trust_accept();
    assert!(lumen_workspace::hooks::pending_trust(&state.host.data_dir, &state.ws.cwd).is_some());
}

#[test]
fn exports_hide_secrets_and_home_paths_unless_raw_is_asked() {
    let (mut state, dir) = fresh_state("export-redaction");
    let secret = "sk-ant-api03-abcdefghijklmnopqrstuvwxyz";
    state.new_session();
    let text = format!("key {secret} in /Users/someone/project/.env");
    if let Some(session) = state.active_session_mut() {
        session.title = "Redaction".to_owned();
        session.messages = vec![Msg::user(&text)];
    }
    let read = |state: &mut State, path: std::path::PathBuf| {
        assert!(wait_until(|| {
            state.tick();
            path.exists()
        }));
        fs::read_to_string(path).expect("export")
    };
    let safe_path = dir.join("safe.md");
    state.export_markdown(&safe_path.display().to_string());
    let safe = read(&mut state, safe_path);
    assert!(
        !safe.contains(secret) && !safe.contains("someone"),
        "{safe}"
    );

    let id = state.active_session_id();
    assert!(state.history_export(&id));
    let listed = state.host.data_dir.join("exports/redaction-transcript.md");
    assert!(!read(&mut state, listed).contains(secret));

    let raw_path = dir.join("raw.md");
    state.export_markdown(&format!("--raw {}", raw_path.display()));
    assert!(read(&mut state, raw_path).contains(secret));
}

#[test]
fn the_prompt_outline_lists_user_turns_and_jumps_to_one() {
    let (mut state, _dir) = fresh_state("prompt-outline");
    state.new_session();
    if let Some(session) = state.active_session_mut() {
        session.messages = vec![
            Msg::user("first question\nmore detail"),
            Msg::assistant("answer"),
            Msg::user("second question"),
            Msg::assistant("answer"),
        ];
    }
    state.open_prompt_outline();
    assert_eq!(state.jump_filter(), JumpFilter::Prompts);
    let labels: Vec<&str> = state
        .picker()
        .jump_results
        .iter()
        .map(|entry| entry.label.as_str())
        .collect();
    assert_eq!(labels, ["first question", "second question"]);
    assert_eq!(state.picker().index, 1);
    state.picker_pick(0);
    let id = state.active_session_id();
    assert_eq!(state.take_chat_reveal(&id), Some((0, 0)));

    state.set_picker(crate::PickerKind::Jump);
    assert!(
        state
            .picker()
            .jump_results
            .iter()
            .all(|entry| entry.kind() != crate::JumpKind::Prompt)
    );
}

#[test]
fn an_agent_preset_is_saved_from_the_editor_and_survives_a_restart() {
    let (mut state, dir) = fresh_state("agent-preset");
    state.quick_editor_new();
    state.quick_editor_toggle_agent();
    state.quick_editor_set(
        crate::terminal_browser_parts::QuickEditorField::Command,
        "Review the diff",
    );
    state.quick_editor_next_model();
    state.quick_editor_next_permission();
    state.quick_editor_submit();
    let saved = State::new_with_data_dir(dir.join("data"))
        .quick_commands()
        .last()
        .cloned()
        .expect("preset");
    assert!(saved.is_agent_prompt());
    assert_eq!(saved.command, "Review the diff");
    assert!(!saved.model.is_empty());
    assert_eq!(saved.permission, Some(crate::AgentPermission::Ask));
}
