use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use lumen_input::{Chord, ChordKey, ChordMods, KeyInput};

use super::super::git_status::{GitMark, GitRead};
use super::view::{InlineMode, OpenInApp, SelectMode};
use crate::State;

use crate::MenuAction;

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
fn invalid_inline_name_stays_open_with_an_error() {
    let (mut state, root) = scratch("inline-invalid");
    wait_rows(&mut state, &[]);
    state.start_inline_new("", false);
    type_text(&mut state, "bad/name");
    state.handle_key(KeyInput::Enter);
    assert!(
        state.file_inline().is_some(),
        "invalid name keeps the field"
    );
    assert!(state.status.contains("Invalid name"), "{}", state.status);
    state.handle_key(KeyInput::Escape);
    assert!(state.file_inline().is_none());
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
fn drag_drop_moves_the_selection_into_a_folder() {
    let (mut state, root) = scratch("drag");
    let ws = state.cwd.clone();
    fs::create_dir_all(ws.join("sub")).unwrap();
    fs::write(ws.join("a.rs"), "a").unwrap();
    fs::write(ws.join("b.rs"), "b").unwrap();
    state.reload_files();
    wait_rows(&mut state, &["a.rs", "b.rs", "sub"]);
    state.file_select("a.rs", SelectMode::Single);
    state.file_select("b.rs", SelectMode::Toggle);
    state.handle_pointer_down_ext(lumen_input::PointerDown {
        x: 10.0,
        y: 10.0,
        key: Some("file.b.rs".into()),
        mods: ChordMods::default(),
        clicks: 1,
    });
    state.set_hover(Some("dir.sub".into()));
    assert!(state.handle_pointer_move(10.0, 22.0));
    assert_eq!(state.file_drag_target(), Some("sub"));
    state.handle_pointer_up(10.0, 22.0, Some("dir.sub".into()));
    wait(&mut state, |s| {
        ws.join("sub/a.rs").is_file()
            && ws.join("sub/b.rs").is_file()
            && !ws.join("a.rs").exists()
            && !ws.join("b.rs").exists()
            && !s.has_running_tasks()
    });
    assert!(state.can_undo_file_op());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn filter_keyboard_navigation_and_typeahead() {
    let (mut state, root) = scratch("keys");
    let ws = state.cwd.clone();
    fs::create_dir_all(ws.join("src")).unwrap();
    fs::write(ws.join("src/main.rs"), "fn main() {}").unwrap();
    fs::write(ws.join("src/lib.rs"), "pub mod x;").unwrap();
    fs::write(ws.join("notes.md"), "# notes").unwrap();
    state.reload_files();
    wait_rows(&mut state, &["src", "notes.md"]);
    state.toggle_dir("src");
    wait_rows(&mut state, &["src/main.rs", "src/lib.rs"]);

    state.open_file_filter();
    type_text(&mut state, "main");
    let paths: Vec<String> = state
        .file_rows()
        .iter()
        .map(|row| row.path.clone())
        .collect();
    assert_eq!(paths, vec!["src".to_owned(), "src/main.rs".to_owned()]);
    state.handle_key(KeyInput::Escape);
    assert!(!state.file_filter_open());

    state.file_select("src", SelectMode::Single);
    state.handle_key(KeyInput::Left);
    assert!(!state.expanded_dirs_contains("src"));
    state.handle_key(KeyInput::Right);
    assert!(state.expanded_dirs_contains("src"));
    wait_rows(&mut state, &["src/main.rs"]);
    state.handle_key(KeyInput::Right);
    assert_eq!(state.file_cursor(), Some("src/lib.rs"));
    state.handle_key(KeyInput::Down);
    assert_eq!(state.file_cursor(), Some("src/main.rs"));
    state.handle_key(KeyInput::Text("no".into()));
    assert_eq!(state.file_cursor(), Some("notes.md"));
    assert!(state.handle_chord(chord(ChordKey::F(2), false, false)));
    let inline = state.file_inline().expect("F2 opens rename");
    assert_eq!(inline.mode, InlineMode::Rename);
    assert_eq!(inline.target, "notes.md");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn open_in_submenu_toolbar_and_launch_arguments() {
    let (state, root) = scratch("openin");
    let rows = state.context_menu_entries("file.src/main.rs");
    let open_in = rows
        .iter()
        .find(|row| row.label == "Open in")
        .expect("Open in row");
    let labels: Vec<&str> = open_in
        .submenu
        .iter()
        .map(|row| row.label.as_str())
        .collect();
    assert_eq!(labels, ["VS Code", "Zed", "Cursor", "Xcode"]);
    assert!(matches!(
        open_in.submenu[0].action,
        MenuAction::OpenIn {
            app: OpenInApp::VsCode,
            ..
        }
    ));
    let rows = state.context_menu_entries("file.src/main.rs");
    assert!(rows.iter().any(|row| row.label == "Copy Path"));
    assert!(rows.iter().any(|row| row.label == "Copy Relative Path"));
    let toolbar = state.context_menu_entries("files.toolbar");
    assert!(toolbar.iter().any(|row| row.label == "Hide Dotfiles"));
    assert!(
        toolbar
            .iter()
            .any(|row| row.label == "Hide Git Ignored Files")
    );
    assert!(
        toolbar
            .iter()
            .any(|row| row.label == "Undo File Operation" && !row.enabled)
    );
    assert!(toolbar.iter().any(|row| row.label == "Open in"));

    let path = Path::new("/tmp/with space.rs");
    if cfg!(target_os = "macos") {
        assert_eq!(
            OpenInApp::Zed.launch_args(path),
            vec![
                "-a".to_owned(),
                "Zed".to_owned(),
                "/tmp/with space.rs".to_owned()
            ]
        );
    } else {
        assert_eq!(
            OpenInApp::Zed.launch_args(path),
            vec!["/tmp/with space.rs".to_owned()]
        );
    }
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

#[test]
fn menu_actions_switch_to_inline_rename_and_batch_copy_delete() {
    let (mut state, root) = scratch("menu-actions");
    let ws = state.cwd.clone();
    fs::write(ws.join("one.rs"), "1").unwrap();
    fs::write(ws.join("two.rs"), "2").unwrap();
    state.reload_files();
    wait_rows(&mut state, &["one.rs", "two.rs"]);
    state.run_menu_action(MenuAction::RenamePath("one.rs".into()));
    assert_eq!(
        state.file_inline().map(|inline| inline.target),
        Some("one.rs".to_owned())
    );
    state.cancel_inline();
    state.file_select("one.rs", SelectMode::Single);
    state.file_select("two.rs", SelectMode::Toggle);
    let rows = state.context_menu_entries("file.one.rs");
    assert!(rows.iter().any(|row| row.label == "Copy Paths"));
    assert!(rows.iter().any(|row| row.label == "Delete Items"));
    state.run_menu_action(MenuAction::DeleteTargets {
        path: "one.rs".into(),
        is_dir: false,
    });
    wait(&mut state, |s| {
        !ws.join("one.rs").exists()
            && !ws.join("two.rs").exists()
            && s.can_undo_file_op()
            && !s.has_running_tasks()
    });
    let _ = fs::remove_dir_all(&root);
}
