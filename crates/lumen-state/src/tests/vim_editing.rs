//! Vim editing through the real key path: registers and the clipboard seam, Ex commands that
//! save and quit, undo, `.` repeat, the status line and the pasted-text rule.

use super::support::*;
use crate::*;
use lumen_input::KeyInput;
use std::fs;

fn open_in_vim(tag: &str, text: &str) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    fs::write(state.ws.cwd.join("note.txt"), text).expect("write fixture");
    state.set_vim_mode(true);
    state.open_file("note.txt");
    wait_for(&mut state, |s| {
        s.preview
            .viewer
            .as_ref()
            .is_some_and(|v| v.path == "note.txt")
    });
    state.enter_edit_mode();
    assert!(
        state.code.edit_mode && state.code.editor.is_some(),
        "{}",
        state.status
    );
    (state, dir)
}

fn keys(state: &mut State, input: &str) {
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '<' {
            let name: String = chars.clone().take_while(|c| *c != '>').collect();
            let key = match name.as_str() {
                "Esc" => Some(KeyInput::Escape),
                "CR" => Some(KeyInput::Enter),
                "BS" => Some(KeyInput::Backspace),
                _ => None,
            };
            if let Some(key) = key {
                for _ in 0..=name.len() {
                    chars.next();
                }
                state.handle_key(key);
                continue;
            }
        }
        state.handle_key(KeyInput::Text(ch.to_string()));
    }
}

#[test]
fn yank_delete_and_put_use_the_clipboard_seam() {
    let clipboard = install_clipboard_double();
    let (mut state, dir) = open_in_vim("vimed-clip", "one\ntwo\n");
    keys(&mut state, "yy");
    assert_eq!(clipboard.copied().last().map(String::as_str), Some("one\n"));
    keys(&mut state, "jdd");
    assert_eq!(
        clipboard.copied().last().map(String::as_str),
        Some("two\n"),
        "deletes fill the clipboard too"
    );
    keys(&mut state, "P");
    assert_eq!(text(&state), "two\none\n", "put reads the clipboard back");
    keys(&mut state, "\"ayw\"_dd");
    assert_eq!(
        clipboard.copied().last().map(String::as_str),
        Some("two\n"),
        "named and black-hole registers leave the clipboard alone"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn ex_write_saves_and_wq_leaves_edit_mode_and_q_refuses_unsaved_changes() {
    let (mut state, dir) = open_in_vim("vimed-ex", "alpha\nbeta\n");
    keys(&mut state, "xjx");
    keys(&mut state, ":q<CR>");
    assert!(state.code.edit_mode, "{}", state.status);
    assert!(state.status.contains("E37"), "{}", state.status);
    keys(&mut state, ":w<CR>");
    assert_eq!(
        fs::read_to_string(dir.join("workspace/note.txt")).unwrap_or_default(),
        "lpha\neta\n"
    );
    assert!(
        state.code.edit_mode && state.code.editor.as_ref().is_some_and(|e| !e.dirty),
        "saving keeps editing"
    );
    keys(&mut state, "x:wq<CR>");
    assert_eq!(
        fs::read_to_string(dir.join("workspace/note.txt")).unwrap_or_default(),
        "lpha\nta\n"
    );
    assert!(!state.code.edit_mode, "{}", state.status);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn q_bang_discards_and_ex_substitute_edits_with_one_undo_step() {
    let (mut state, dir) = open_in_vim("vimed-sub", "foo bar\nfoo baz\n");
    keys(&mut state, ":%s/foo/X/<CR>");
    assert_eq!(text(&state), "X bar\nX baz\n");
    assert!(state.status.contains("NORMAL"), "{}", state.status);
    keys(&mut state, "u");
    assert_eq!(text(&state), "foo bar\nfoo baz\n");
    assert!(
        state.code.editor.as_ref().is_some_and(|e| !e.dirty),
        "undoing back to the saved text is clean again"
    );
    keys(&mut state, "dd:q!<CR>");
    assert!(!state.code.edit_mode && state.code.editor.is_none());
    assert_eq!(
        fs::read_to_string(dir.join("workspace/note.txt")).unwrap_or_default(),
        "foo bar\nfoo baz\n"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dot_macros_and_counts_work_through_the_state() {
    let (mut state, dir) = open_in_vim("vimed-dot", "a b c d\nline2\nline3\n");
    keys(&mut state, "dw..");
    assert_eq!(text(&state), "d\nline2\nline3\n");
    keys(&mut state, "qqA!<Esc>jq@q");
    assert_eq!(text(&state), "d!\nline2!\nline3\n");
    keys(&mut state, "u");
    assert_eq!(
        text(&state),
        "d!\nline2\nline3\n",
        "the whole macro run is one undo step"
    );
    keys(&mut state, "u");
    assert_eq!(text(&state), "d\nline2\nline3\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn text_arriving_in_one_piece_is_a_paste_never_a_command_sequence() {
    let (mut state, dir) = open_in_vim("vimed-paste", "abc\n");
    state.handle_key(KeyInput::Text("dd".into()));
    assert_eq!(
        text(&state),
        "ddabc\n",
        "pasted `dd` is text in the buffer, not a delete"
    );
    keys(&mut state, "A");
    state.handle_key(KeyInput::Text("xy".into()));
    keys(&mut state, "<Esc>");
    assert_eq!(text(&state), "ddabcxy\n");
    let _ = fs::remove_dir_all(&dir);
}

fn open_in_side_panel_vim(tag: &str, text: &str) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    state.set_open_files_in_side_panel(true);
    fs::write(state.ws.cwd.join("note.txt"), text).expect("write fixture");
    state.set_vim_mode(true);
    state.open_file("note.txt");
    wait_for(&mut state, |s| {
        s.preview
            .viewer
            .as_ref()
            .is_some_and(|v| v.path == "note.txt")
    });
    state.enter_edit_mode();
    assert!(
        state.code.edit_mode && state.code.editor.is_some(),
        "{}",
        state.status
    );
    (state, dir)
}

fn message(state: &State) -> String {
    state.code.tools.vim_message.clone().unwrap_or_default()
}

#[test]
fn w_with_a_path_writes_that_workspace_file_and_leaves_the_open_buffer_alone() {
    let (mut state, dir) = open_in_side_panel_vim("vim-w-copy", "one\ntwo\n");
    keys(&mut state, "dd");
    assert!(
        state
            .code
            .editor
            .as_ref()
            .is_some_and(|editor| editor.dirty)
    );
    keys(&mut state, ":w copy.txt<CR>");
    let copy = state.ws.cwd.join("copy.txt");
    assert_eq!(fs::read_to_string(&copy).unwrap_or_default(), "two\n");
    assert_eq!(
        fs::read_to_string(state.ws.cwd.join("note.txt")).unwrap_or_default(),
        "one\ntwo\n",
        "the open file is untouched"
    );
    let editor = state.code.editor.as_ref().expect("editor");
    assert_eq!(editor.path, "note.txt", "the buffer keeps its own file");
    assert!(editor.dirty, "and its unsaved state");
    assert_eq!(message(&state), "\"copy.txt\" 1L, 4B written");

    // An existing file needs `!`.
    keys(&mut state, "ix<Esc>:w copy.txt<CR>");
    assert_eq!(message(&state), "E13: File exists (add ! to override)");
    assert_eq!(fs::read_to_string(&copy).unwrap_or_default(), "two\n");
    keys(&mut state, ":w! copy.txt<CR>");
    assert_eq!(fs::read_to_string(&copy).unwrap_or_default(), "xtwo\n");
    assert!(message(&state).ends_with("written"), "{}", message(&state));

    // The open file's own path is a plain `:w`.
    keys(&mut state, ":w note.txt<CR>");
    assert_eq!(
        fs::read_to_string(state.ws.cwd.join("note.txt")).unwrap_or_default(),
        "xtwo\n"
    );
    assert!(
        state
            .code
            .editor
            .as_ref()
            .is_some_and(|editor| !editor.dirty)
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn w_refuses_paths_outside_the_workspace_and_says_so() {
    let (mut state, dir) = open_in_side_panel_vim("vim-w-outside", "one\n");
    let outside = dir.join("outside.txt");
    keys(&mut state, ":w ../outside.txt<CR>");
    assert!(
        message(&state).starts_with("E212: Can't write"),
        "{}",
        message(&state)
    );
    assert!(message(&state).contains("only writes inside the workspace"));
    assert!(!outside.exists());
    let absolute = format!(":w {}<CR>", outside.display());
    keys(&mut state, &absolute);
    assert!(
        message(&state).starts_with("E212: Can't write"),
        "{}",
        message(&state)
    );
    assert!(!outside.exists());
    // A missing directory and a directory are reported, nothing is created.
    keys(&mut state, ":w nope/sub.txt<CR>");
    assert!(message(&state).starts_with("E212"), "{}", message(&state));
    assert!(!state.ws.cwd.join("nope").exists());
    fs::create_dir_all(state.ws.cwd.join("pkg")).expect("dir");
    keys(&mut state, ":w pkg<CR>");
    assert!(message(&state).starts_with("E502"), "{}", message(&state));
    // Ranges and `>>` are supported and still confined to the workspace.
    keys(&mut state, ":1,1w part.txt<CR>");
    assert_eq!(
        fs::read_to_string(state.ws.cwd.join("part.txt")).unwrap_or_default(),
        "one\n"
    );
    keys(&mut state, ":w >> part.txt<CR>");
    assert_eq!(
        fs::read_to_string(state.ws.cwd.join("part.txt")).unwrap_or_default(),
        "one\none\n"
    );
    keys(&mut state, ":1,1w ../part.txt<CR>");
    assert!(message(&state).starts_with("E212"), "{}", message(&state));
    assert!(!dir.join("part.txt").exists());
    keys(&mut state, ":w >> ../more.txt<CR>");
    assert!(message(&state).starts_with("E212"), "{}", message(&state));
    assert!(!dir.join("more.txt").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn w_does_not_follow_a_symlink_out_of_the_workspace() {
    let (mut state, dir) = open_in_side_panel_vim("vim-w-symlink", "one\n");
    let outside = dir.join("elsewhere");
    fs::create_dir_all(&outside).expect("dir");
    std::os::unix::fs::symlink(&outside, state.ws.cwd.join("link")).expect("symlink");
    keys(&mut state, ":w link/escaped.txt<CR>");
    assert!(message(&state).starts_with("E212"), "{}", message(&state));
    assert!(!outside.join("escaped.txt").exists());
    let _ = fs::remove_dir_all(&dir);
}
