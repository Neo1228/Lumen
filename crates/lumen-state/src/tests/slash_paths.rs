//! Slash commands that take paths understand quotes and escapes (one shared tokenizer), and
//! `/sessions` can open a session.

use super::support::*;
use crate::*;
use std::fs;
use std::thread;
use std::time::Duration;

#[test]
fn newfile_and_newdir_take_quoted_and_escaped_paths_with_spaces() {
    let (mut state, _dir) = fresh_state("paths-new");
    for command in [
        r#"/newfile "my notes.txt""#,
        "/newfile 'it''s here.txt'",
        r"/newfile esc\ aped.txt",
        "/newfile plain name.txt",
        r#"/newdir "my folder""#,
    ] {
        state.handle_command(command);
        settle(&mut state);
    }
    for made in [
        "my notes.txt",
        "its here.txt",
        "esc aped.txt",
        "plain name.txt",
    ] {
        assert!(state.ws.cwd.join(made).is_file(), "{made}");
    }
    assert!(state.ws.cwd.join("my folder").is_dir());
}

#[test]
fn mv_moves_between_paths_with_spaces_and_rejects_the_wrong_word_count() {
    let (mut state, _dir) = fresh_state("paths-mv");
    fs::write(state.ws.cwd.join("a b.txt"), "x").unwrap();
    state.handle_command(r#"/mv "a b.txt" 'c d.txt'"#);
    settle(&mut state);
    assert!(!state.ws.cwd.join("a b.txt").exists());
    assert_eq!(
        fs::read_to_string(state.ws.cwd.join("c d.txt")).unwrap(),
        "x"
    );

    state.handle_command("/mv only-one");
    assert!(last_system_text(&state).contains("Usage: /mv <from> <to>"));
    state.handle_command("/mv a b c");
    assert!(last_system_text(&state).contains("Usage: /mv <from> <to>"));
    state.handle_command(r#"/mv "unterminated b"#);
    assert!(last_system_text(&state).contains("unterminated"));
    assert!(
        state.ws.cwd.join("c d.txt").exists(),
        "nothing moved on errors"
    );
}

#[test]
fn rm_takes_a_quoted_path_with_and_without_dash_r() {
    let (mut state, _dir) = fresh_state("paths-rm");
    fs::write(state.ws.cwd.join("two words.txt"), "x").unwrap();
    fs::create_dir_all(state.ws.cwd.join("my dir/inner")).unwrap();
    fs::write(state.ws.cwd.join("my dir/inner/f"), "y").unwrap();
    state.handle_command(r#"/rm "two words.txt""#);
    settle(&mut state);
    assert!(!state.ws.cwd.join("two words.txt").exists());
    state.handle_command(r#"/rm -r "my dir""#);
    settle(&mut state);
    assert!(!state.ws.cwd.join("my dir").exists());
    state.handle_command("/rm");
    assert!(state.status.contains("Usage: /rm"), "{}", state.status);
}

fn last_message(state: &State) -> String {
    state
        .active_session()
        .and_then(|session| session.messages.last())
        .map(|message| message.text.clone())
        .unwrap_or_default()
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
