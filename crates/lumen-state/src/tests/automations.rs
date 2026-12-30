//! Editing and deleting automations.

use super::support::*;
use crate::automations_ui::AutomationPreset;
use crate::*;
use lumen_workspace::automations::RunStatus;
use std::fs;
use std::path::Path;

fn saved_schedule(state: &State, id: &str) -> String {
    state
        .automation_rows()
        .into_iter()
        .find(|item| item.id == id)
        .map(|item| item.schedule)
        .unwrap_or_default()
}

fn create_automation(state: &mut State, dir: &Path, cron: &str) -> String {
    state.automation_editor_open_create();
    if let Some(draft) = state.automation_editor_draft_mut() {
        draft.name.set_text(cron);
        draft.prompt.set_text("Check");
        draft.workspace.set_text(&dir.to_string_lossy());
        draft.timezone = "UTC".to_owned();
        draft.preset = AutomationPreset::Custom;
        draft.custom.set_text(cron);
    }
    state.automation_editor_save();
    state
        .automation_rows()
        .into_iter()
        .find(|item| item.name == cron)
        .map(|item| item.id)
        .expect("saved")
}

#[test]
fn editing_an_automation_keeps_its_schedule() {
    let (mut state, dir) = fresh_state("depth-cron");
    for cron in [
        "*/15 * * * *",
        "0 */2 * * *",
        "0 9-17 * * *",
        "0,30 9 * * *",
        "30 * * * *",
        "5 9 * * *",
        "0 18 * * 1-5",
        "0 16 * * 5",
        "0 9 * * 0,6",
        "0 9 1 * *",
    ] {
        let id = create_automation(&mut state, &dir, cron);
        state.automation_editor_open_edit(&id);
        state
            .automation_editor_draft_mut()
            .expect("editor")
            .prompt
            .set_text("Check again");
        state.automation_editor_save();
        assert_eq!(saved_schedule(&state, &id), cron);
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn hourly_edits_the_minute_and_a_bad_time_is_reported() {
    let (mut state, dir) = fresh_state("depth-time");
    let id = create_automation(&mut state, &dir, "30 * * * *");
    state.automation_editor_open_edit(&id);
    let time = |state: &State| {
        state
            .automation_editor()
            .expect("editor")
            .time
            .text()
            .to_owned()
    };
    assert_eq!(time(&state), "30");
    state.automation_editor_step_time(5);
    assert_eq!(time(&state), "35");
    state.automation_editor_step_time(-40);
    assert_eq!(time(&state), "55");
    state.automation_editor_set_preset(AutomationPreset::Daily);
    assert_eq!(time(&state), "09:55");
    for bad in ["14", "25:00", "9:5"] {
        state
            .automation_editor_draft_mut()
            .expect("editor")
            .time
            .set_text(bad);
        state.automation_editor_save();
        let editor = state.automation_editor().expect("still open");
        assert!(editor.error.is_some(), "{bad}");
    }
    assert_eq!(saved_schedule(&state, &id), "30 * * * *");
    state.automation_editor_set_preset(AutomationPreset::Hourly);
    state
        .automation_editor_draft_mut()
        .expect("editor")
        .time
        .set_text("15");
    state.automation_editor_save();
    assert_eq!(saved_schedule(&state, &id), "15 * * * *");
    assert!(state.status().contains("off"), "{}", state.status());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_new_automation_uses_the_local_time_zone() {
    let (mut state, dir) = fresh_state("depth-zone");
    state.automation_editor_open_create();
    let zone = lumen_workspace::automations::local_zone_name().unwrap_or_else(|| "UTC".to_owned());
    assert_eq!(state.automation_editor().expect("editor").timezone, zone);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn deleting_an_automation_follows_the_setting_and_drops_its_history() {
    let (mut state, dir) = fresh_state("depth-delete");
    let id = create_automation(&mut state, &dir, "0 9 * * *");
    lumen_workspace::automations::record_outcome(
        &state.host.data_dir,
        &id,
        1,
        RunStatus::Completed,
        "",
    )
    .expect("history");
    state.automation_request_delete(&id);
    assert_eq!(state.automation_delete_target(), Some(id.as_str()));
    state.automation_cancel_delete();
    state.set_confirm_delete_automation(false);
    state.automation_request_delete(&id);
    assert!(state.automation_rows().is_empty());
    assert!(state.automation_runs().is_empty());
    let _ = fs::remove_dir_all(&dir);
}
