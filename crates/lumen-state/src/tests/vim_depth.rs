//! Vim through the real key path: `:w <file>` inside the workspace, and `H M L` and the page keys
//! on wrapped rows.

use std::fs;

use lumen_input::KeyInput;

use super::support::*;
use crate::*;

fn open_in_vim(tag: &str, text: &str) -> (State, TestDir) {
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

fn keys(state: &mut State, input: &str) {
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '<' {
            let name: String = chars.clone().take_while(|c| *c != '>').collect();
            let key = match name.as_str() {
                "Esc" => Some(KeyInput::Escape),
                "CR" => Some(KeyInput::Enter),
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

fn message(state: &State) -> String {
    state.code.tools.vim_message.clone().unwrap_or_default()
}

#[test]
fn w_with_a_path_writes_that_workspace_file_and_leaves_the_open_buffer_alone() {
    let (mut state, dir) = open_in_vim("vim-w-copy", "one\ntwo\n");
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
    let (mut state, dir) = open_in_vim("vim-w-outside", "one\n");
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
    let (mut state, dir) = open_in_vim("vim-w-symlink", "one\n");
    let outside = dir.join("elsewhere");
    fs::create_dir_all(&outside).expect("dir");
    std::os::unix::fs::symlink(&outside, state.ws.cwd.join("link")).expect("symlink");
    keys(&mut state, ":w link/escaped.txt<CR>");
    assert!(message(&state).starts_with("E212"), "{}", message(&state));
    assert!(!outside.join("escaped.txt").exists());
    let _ = fs::remove_dir_all(&dir);
}
