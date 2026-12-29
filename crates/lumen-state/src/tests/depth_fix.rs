//! Regression tests for features that looked finished and did not do their job.

use std::fs;
use std::path::Path;
use std::thread;
use std::time::Duration;

use super::support::*;
use crate::automations_ui::AutomationPreset;
use crate::model::Msg;
use crate::*;
use lumen_workspace::automations::RunStatus;

fn last_message(state: &State) -> String {
    state
        .active_session()
        .and_then(|session| session.messages.last())
        .map(|message| message.text.clone())
        .unwrap_or_default()
}

fn talk(state: &mut State, texts: &[&str]) {
    state.new_session();
    let index = state.active_index();
    state.chats.sessions[index].messages = texts
        .iter()
        .enumerate()
        .map(|(i, text)| {
            if i % 2 == 0 {
                Msg::user(*text)
            } else {
                Msg::assistant(*text)
            }
        })
        .collect();
}

fn transcript(state: &State) -> Vec<String> {
    state.active_session().map_or_else(Vec::new, |session| {
        session
            .messages
            .iter()
            .map(|message| message.text.clone())
            .collect()
    })
}

#[test]
fn a_mistyped_command_keeps_the_typed_text() {
    let (mut state, dir) = fresh_state("depth-unknown");
    for typed in ["/dif the last change", "/etc is full, why?"] {
        state.composer.draft = typed.to_owned();
        state.composer.cursor = typed.len();
        state.submit();
        assert_eq!(state.composer.draft, typed, "{}", last_message(&state));
        assert_eq!(state.composer.cursor, typed.len());
    }
    // A command that ran leaves the composer empty.
    state.composer.draft = "/help".to_owned();
    state.submit();
    assert_eq!(state.composer.draft, "");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn undo_can_be_restored() {
    let (mut state, dir) = fresh_state("depth-undo");
    talk(&mut state, &["one", "answer one", "two", "answer two"]);
    state.handle_command("/undo");
    assert_eq!(transcript(&state), ["one", "answer one"]);
    assert_eq!(state.composer.draft, "two");
    state.handle_command("/rewind restore");
    assert_eq!(
        transcript(&state),
        ["one", "answer one", "two", "answer two"]
    );
    assert_eq!(state.composer.draft, "");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn clear_keeps_a_copy_and_restore_puts_it_in_front_of_new_messages() {
    let (mut state, dir) = fresh_state("depth-clear");
    talk(&mut state, &["one", "answer one"]);
    state.handle_command("/clear");
    assert!(transcript(&state).is_empty());
    let index = state.active_index();
    state.chats.sessions[index]
        .messages
        .push(Msg::user("later"));
    state.composer.draft = "still typing".to_owned();
    state.handle_command("/rewind restore");
    assert_eq!(transcript(&state), ["one", "answer one", "later"]);
    assert_eq!(state.composer.draft, "still typing");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn checkpoint_alias_says_no_files_were_saved() {
    let (mut state, dir) = fresh_state("depth-note");
    state.new_session();
    state.handle_command("/checkpoint before refactor");
    assert!(
        last_message(&state).contains("no files were saved"),
        "{}",
        last_message(&state)
    );
    state.handle_command("/status-note after refactor");
    assert!(
        last_message(&state).starts_with("Status note saved"),
        "{}",
        last_message(&state)
    );
    let _ = fs::remove_dir_all(&dir);
}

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

#[test]
fn removing_a_skill_moves_its_folder_to_the_trash() {
    let (mut state, dir) = fresh_state("depth-skill");
    state.ws.cwd = dir.to_path_buf();
    state.files.trash_dir = Some(dir.join("trash"));
    let folder = dir.join(".lumen/skills/notes-helper");
    fs::create_dir_all(&folder).expect("folder");
    let file = folder.join("SKILL.md");
    fs::write(&file, "---\nname: notes-helper\n---\nbody\n").expect("skill");
    state.refresh_skills();
    let path = state
        .skills_all()
        .into_iter()
        .find(|entry| entry.name == "notes-helper" && entry.path.starts_with(&state.ws.cwd))
        .map(|entry| entry.path.to_string_lossy().into_owned())
        .expect("listed");
    state.skills_remove_press(&path);
    assert!(file.exists(), "the first press only arms the button");
    state.skills_remove_press(&path);
    assert!(!folder.exists(), "{}", state.status());
    assert!(dir.join("trash/notes-helper/SKILL.md").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_note_has_a_menu_and_rename_selects_its_heading() {
    let (mut state, dir) = fresh_state("depth-note-menu");
    state.ws.cwd = dir.to_path_buf();
    let notes = dir.join(".lumen/notes");
    fs::create_dir_all(&notes).expect("folder");
    fs::write(notes.join("a.md"), "# Old name\n\nbody\n").expect("note");
    let rows = state.context_menu_entries("notes.row.a.md");
    let labels: Vec<&str> = rows.iter().map(|row| row.label.as_str()).collect();
    assert_eq!(rows.len(), 2, "{labels:?}");
    state.rename_note("a.md");
    for _ in 0..600 {
        state.tick();
        if state.code.editor.is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    let editor = state.code.editor.as_ref().expect("editing");
    let from = editor.anchor.unwrap_or(editor.cursor).min(editor.cursor);
    let to = editor.anchor.unwrap_or(editor.cursor).max(editor.cursor);
    assert_eq!(editor.text.get(from..to), Some("Old name"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_new_worktree_branch_follows_the_repository_prefix() {
    let (state, dir) = fresh_state("depth-branch");
    assert_eq!(state.default_branch(&dir, "fix"), "wt/fix");
    fs::create_dir_all(dir.join(".lumen")).expect("folder");
    fs::write(dir.join(".lumen/repo.json"), r#"{"branchPrefix":"team/"}"#).expect("config");
    assert_eq!(state.default_branch(&dir, "fix"), "team/fix");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn retired_settings_move_to_the_ones_that_replaced_them() {
    let (mut state, dir) = fresh_state("depth-retired");
    let data = state.host.data_dir.clone();
    state.app.settings_ui.workflow.worktree_location = "data".to_owned();
    state
        .app
        .settings_ui
        .general_file
        .adopt_worktree_location(&mut state.app.settings_ui.workflow, &data);
    assert_eq!(
        state.workspace_dir(),
        data.join("worktrees").to_string_lossy()
    );
    assert!(!state.app.settings_ui.workflow.worktrees_in_data_dir());
    state.app.settings_ui.prefs.voice_model_location = 1;
    state.app.settings_ui.prefs.adopt_voice_location();
    assert_eq!(
        state.app.settings_ui.prefs.dictation_engine,
        DictationEngine::Endpoint
    );
    assert_eq!(state.app.settings_ui.prefs.voice_model_location, 0);
    let _ = fs::remove_dir_all(&dir);
}
