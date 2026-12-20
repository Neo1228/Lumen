use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use lumen_input::{Chord, ChordKey, ChordMods, KeyInput};

use super::super::git_status::{GitMark, GitRead};
use super::view::{OpenInApp, SelectMode};
use crate::State;

static TEST_COUNTER: AtomicUsize = AtomicUsize::new(0);

fn scratch(tag: &str) -> (State, PathBuf) {
    let n = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let root =
        std::env::temp_dir().join(format!("lumen-explorer-{tag}-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let workspace = root.join("workspace");
    fs::create_dir_all(&workspace).expect("workspace dir");
    let mut state = State::new_with_data_dir(root.join("data"));
    state.set_workspace(&workspace);
    state.show_files();
    (state, root)
}

fn wait(state: &mut State, mut done: impl FnMut(&State) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        state.tick();
        if done(state) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for explorer");
        std::thread::yield_now();
    }
}

fn wait_rows(state: &mut State, paths: &[&str]) {
    wait(state, |s| {
        let rows = s.file_rows();
        paths
            .iter()
            .all(|path| rows.iter().any(|row| row.path == *path))
    });
}

fn chord(key: ChordKey, cmd: bool, shift: bool) -> Chord {
    Chord {
        key,
        mods: ChordMods {
            shift,
            alt: false,
            cmd,
        },
    }
}

fn type_text(state: &mut State, text: &str) {
    for ch in text.chars() {
        state.handle_key(KeyInput::Text(ch.to_string()));
    }
}

#[test]
fn dotfiles_and_git_ignored_toggle_and_dim() {
    let (mut state, root) = scratch("visibility");
    let ws = state.cwd.clone();
    fs::write(ws.join("keep.rs"), "fn main() {}").unwrap();
    fs::write(ws.join(".env"), "SECRET=1").unwrap();
    fs::write(ws.join("ignored.log"), "log").unwrap();
    state.reload_files();
    wait_rows(&mut state, &["keep.rs", ".env", "ignored.log"]);
    state.tree.explorer.git = GitRead {
        marks: std::collections::HashMap::from([("keep.rs".to_owned(), GitMark::Modified)]),
        ignored: HashSet::from(["ignored.log".to_owned()]),
    };
    state.bump_file_tree();
    let rows = state.file_rows();
    let ignored = rows.iter().find(|row| row.path == "ignored.log").unwrap();
    assert!(ignored.ignored, "gitignored row is dimmed");
    let keep = rows.iter().find(|row| row.path == "keep.rs").unwrap();
    assert_eq!(keep.git_mark, Some(GitMark::Modified));

    state.toggle_file_dotfiles();
    assert!(!state.file_show_dotfiles());
    assert!(!state.file_rows().iter().any(|row| row.path == ".env"));
    assert!(
        state
            .file_rows()
            .iter()
            .any(|row| row.path == "ignored.log")
    );

    state.toggle_file_dotfiles();
    state.toggle_file_ignored();
    assert!(!state.file_show_ignored());
    assert!(
        !state
            .file_rows()
            .iter()
            .any(|row| row.path == "ignored.log")
    );
    assert!(state.file_rows().iter().any(|row| row.path == ".env"));

    state.toggle_file_ignored();
    assert!(
        state
            .file_rows()
            .iter()
            .any(|row| row.path == "ignored.log")
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn inline_new_rename_and_undo_redo_round_trip() {
    let (mut state, root) = scratch("inline");
    let ws = state.cwd.clone();
    wait_rows(&mut state, &[]);
    state.start_inline_new("", false);
    assert!(state.files_text_input_active());
    type_text(&mut state, "notes.txt");
    state.handle_key(KeyInput::Enter);
    wait(&mut state, |s| {
        ws.join("notes.txt").is_file()
            && s.can_undo_file_op()
            && !s.can_redo_file_op()
            && !s.has_running_tasks()
    });
    wait_rows(&mut state, &["notes.txt"]);

    assert!(state.handle_chord(chord(ChordKey::Char('z'), true, false)));
    wait(&mut state, |s| {
        !ws.join("notes.txt").exists() && s.can_redo_file_op() && !s.has_running_tasks()
    });

    assert!(state.handle_chord(chord(ChordKey::Char('z'), true, true)));
    wait(&mut state, |s| {
        ws.join("notes.txt").is_file() && s.can_undo_file_op() && !s.has_running_tasks()
    });
    wait_rows(&mut state, &["notes.txt"]);

    state.start_inline_rename("notes.txt");
    for _ in 0.."notes.txt".len() {
        state.handle_key(KeyInput::Backspace);
    }
    type_text(&mut state, "renamed.txt");
    state.handle_key(KeyInput::Enter);
    wait(&mut state, |s| {
        ws.join("renamed.txt").is_file() && !ws.join("notes.txt").exists() && !s.has_running_tasks()
    });
    wait_rows(&mut state, &["renamed.txt"]);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn multi_select_batch_delete_moves_to_trash_and_undo_redo() {
    let (mut state, root) = scratch("batch");
    let ws = state.cwd.clone();
    fs::create_dir_all(ws.join("sub")).unwrap();
    for name in ["a.rs", "b.rs", "c.rs", "sub/d.rs"] {
        fs::write(ws.join(name), name).unwrap();
    }
    state.reload_files();
    wait_rows(&mut state, &["a.rs", "b.rs", "c.rs", "sub"]);
    state.file_select("a.rs", SelectMode::Single);
    state.file_select("b.rs", SelectMode::Toggle);
    state.file_select("c.rs", SelectMode::Toggle);
    assert_eq!(state.file_selected_paths().len(), 3);
    let selected = state.file_selected_paths().to_vec();
    state.delete_file_paths(&selected);
    wait(&mut state, |s| {
        !ws.join("a.rs").exists()
            && !ws.join("b.rs").exists()
            && !ws.join("c.rs").exists()
            && s.can_undo_file_op()
            && !s.has_running_tasks()
    });
    assert!(ws.join("sub/d.rs").is_file());
    state.undo_file_op();
    wait(&mut state, |s| {
        ws.join("a.rs").is_file()
            && ws.join("b.rs").is_file()
            && ws.join("c.rs").is_file()
            && s.can_redo_file_op()
            && !s.has_running_tasks()
    });
    state.redo_file_op();
    wait(&mut state, |s| {
        !ws.join("a.rs").exists()
            && !ws.join("b.rs").exists()
            && !ws.join("c.rs").exists()
            && s.can_undo_file_op()
            && !s.has_running_tasks()
    });
    state.undo_file_op();
    wait(&mut state, |s| {
        ws.join("a.rs").is_file() && s.can_redo_file_op() && !s.has_running_tasks()
    });

    state.move_file_paths(&["a.rs".into(), "b.rs".into()], "sub");
    wait(&mut state, |s| {
        ws.join("sub/a.rs").is_file() && ws.join("sub/b.rs").is_file() && !s.has_running_tasks()
    });
    assert!(!ws.join("a.rs").exists());
    state.undo_file_op();
    wait(&mut state, |s| {
        ws.join("a.rs").is_file() && ws.join("b.rs").is_file() && !s.has_running_tasks()
    });
    assert!(!ws.join("sub/a.rs").exists());
    state.move_file_paths(&["a.rs".into()], "sub");
    wait(&mut state, |s| {
        ws.join("sub/a.rs").is_file() && !s.has_running_tasks()
    });
    state.move_file_paths(&["sub".into()], "sub/a.rs");
    assert!(state.status.contains("Cannot move"), "{}", state.status);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn open_in_and_reveal_refuse_paths_outside_the_workspace() {
    let (mut state, root) = scratch("openin-traversal");
    for bad in ["../outside.rs", "/etc/passwd", "dir/../../escape.rs", ""] {
        state.open_in_app(OpenInApp::Zed, bad);
        assert!(
            state.status.contains("Path must be inside the workspace"),
            "{bad:?}: {}",
            state.status
        );
        state.reveal_file_path(bad);
        assert!(
            state.status.contains("Path must be inside the workspace"),
            "{bad:?}: {}",
            state.status
        );
    }
    let _ = fs::remove_dir_all(&root);
}
