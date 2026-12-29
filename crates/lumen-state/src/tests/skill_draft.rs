//! "Save as skill" through real turns of a fake model: the draft is redacted, opens unsaved and
//! becomes a pinned skill only when the user saves it.

use super::support::*;
use crate::State;
use lumen_common::ToolStatus;
use lumen_common::testutil::TestDir;
use lumen_provider::ChatEvent;
use lumen_provider::ToolActivity;
use lumen_workspace::content_pins;
use lumen_workspace::content_pins::Snapshot;
use std::fs;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::PoisonError;

const SECRET: &str = "AKIAABCDEFGHIJKLMNOP";
const DRAFT: &str = "---\nname: other\ndescription: Retry uploads\n---\n\n## When to use\n\n\
                     Uploads drop.\n\n## Steps\n\n1. Add the retry.\n\n## Checks\n\n\
                     - `cargo test -p upload` passes";

/// What the fake model was asked to draft from.
type Asked = Arc<Mutex<Vec<String>>>;

/// A finished chat whose fake model answers the draft request with `draft`, or fails it.
fn finished_chat(tag: &str, draft: Option<&'static str>) -> (State, TestDir, Asked) {
    let (mut state, dir) = fresh_state(tag);
    let asked = Asked::default();
    let seen = Arc::clone(&asked);
    assert!(state.add_fake_model("fake", "main", move |request, emit| {
        if !request.side {
            for status in [ToolStatus::Running, ToolStatus::Done] {
                emit(ChatEvent::Tool(ToolActivity {
                    id: String::new(),
                    parent: String::new(),
                    name: "run_command".into(),
                    detail: "run_command cargo test -p upload".into(),
                    status,
                    result: "exit code: 0\nkept-from-the-draft".into(),
                }));
            }
            emit(ChatEvent::Done {
                text: "Added the retry.".into(),
            });
            return;
        }
        let input: String = request
            .messages
            .iter()
            .map(|message| message.content.clone())
            .collect();
        seen.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(input);
        match draft {
            Some(text) => emit(ChatEvent::Done { text: text.into() }),
            None => emit(ChatEvent::Error("no".into())),
        }
    }));
    state.models.provider = "fake".into();
    state.models.model = "main".into();
    state.new_session();
    let home = lumen_common::host::home_dir().expect("home");
    state.composer.draft = format!(
        "Retry uploads with key {SECRET}, notes in {}",
        home.join("notes.txt").display()
    );
    state.submit();
    wait_for(&mut state, |state| !state.busy());
    (state, dir, asked)
}

fn draft_text(state: &State) -> (String, String) {
    let editor = state.code.editor.as_ref().expect("a draft is open");
    (editor.path.clone(), editor.text.clone())
}

#[test]
fn a_finished_chat_opens_as_a_redacted_unsaved_draft_and_is_pinned_when_saved() {
    let (mut state, _dir, asked) = finished_chat("save-skill", Some(DRAFT));
    let home = lumen_common::host::home_dir()
        .expect("home")
        .display()
        .to_string();
    state.handle_command("/save-skill Upload retry");
    wait_for(&mut state, |state| state.code.editor.is_some());

    let (path, text) = draft_text(&state);
    assert_eq!(path, ".lumen/skills/upload-retry/SKILL.md");
    assert!(
        text.starts_with("---\nname: upload-retry\ndescription: Retry uploads\n---\n"),
        "{text}"
    );
    let file = state.ws.cwd.join(&path);
    assert!(!file.exists(), "nothing is saved before the user saves");
    assert!(
        state
            .code
            .editor
            .as_ref()
            .is_some_and(|editor| editor.dirty)
    );
    // Neither auto-save nor the disk watcher touches a draft nobody saved.
    state.set_auto_save(true);
    for _ in 0..3 {
        state.autosave_tick();
        state
            .store
            .clock
            .advance(std::time::Duration::from_secs(60));
    }
    assert!(!file.exists(), "auto-save wrote an unreviewed draft");
    assert!(
        state
            .code
            .editor
            .as_ref()
            .is_some_and(|editor| !editor.changed_on_disk(&state.ws.cwd))
    );
    state.set_auto_save(false);

    let input = asked.lock().unwrap_or_else(PoisonError::into_inner)[0].clone();
    assert!(input.contains("`cargo test -p upload` passed"), "{input}");
    assert!(input.contains("Retry uploads"), "{input}");
    assert!(!input.contains(SECRET) && !input.contains(&home), "{input}");
    assert!(!input.contains("kept-from-the-draft"), "{input}");

    // What the user edits is what is saved and approved.
    if let Some(editor) = state.code.editor.as_mut() {
        editor.insert_str("");
        editor.cursor = editor.text.len();
        editor.insert_str("\nKeep retries bounded.\n");
    }
    state.save_editor(false);
    let saved = fs::read_to_string(&file).expect("saved");
    assert!(saved.ends_with("Keep retries bounded.\n"), "{saved}");
    let folder = file.parent().expect("folder");
    let pins = state.content_pins();
    let look = || {
        pins.check(
            content_pins::skill_key(folder),
            Snapshot::of_dir(folder).expect("snapshot"),
            folder,
        )
    };
    assert!(!look().held());
    fs::write(&file, "---\nname: upload-retry\n---\nchanged elsewhere\n").expect("write");
    assert!(look().held(), "the saved contents were pinned");

    // A second draft of the same name takes its own folder.
    state.handle_command("/save-skill Upload retry");
    wait_for(&mut state, |state| {
        state
            .code
            .editor
            .as_ref()
            .is_some_and(|editor| editor.path.contains("upload-retry-2"))
    });
    assert!(draft_text(&state).1.contains("name: upload-retry-2\n"));
}

#[test]
fn without_a_model_answer_the_draft_comes_from_the_record() {
    let (mut state, _dir, _asked) = finished_chat("save-skill-local", None);
    let home = lumen_common::host::home_dir()
        .expect("home")
        .display()
        .to_string();
    let session = state.active_session_id();
    state.open_evidence_of(&session);
    state.save_shown_chat_as_skill();
    wait_for(&mut state, |state| state.code.editor.is_some());
    let (_, text) = draft_text(&state);
    for part in [
        "## When to use",
        "## Steps",
        "## Checks",
        "- `cargo test -p upload` passes",
    ] {
        assert!(text.contains(part), "{part} in {text}");
    }
    assert!(!text.contains(SECRET) && !text.contains(&home), "{text}");
}

#[test]
fn a_chat_without_an_answer_is_not_drafted() {
    let (mut state, _dir) = fresh_state("save-skill-empty");
    state.new_session();
    assert!(!state.can_save_as_skill(&state.active_session_id()));
    state.handle_command("/save-skill");
    assert!(state.code.editor.is_none());
    assert!(!state.ws.cwd.join(".lumen/skills/new-chat").exists());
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
