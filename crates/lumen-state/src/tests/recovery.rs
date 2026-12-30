//! Unsaved text survives a process that is ended hard, and quitting asks when it would not.

use super::support::*;
use crate::*;
use lumen_common::testutil::TestDir;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Set in the child of the hard-exit test to the folder it works in.
const CHILD: &str = "LUMEN_RECOVERY_CHILD";

fn state_in(dir: &Path) -> State {
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&dir.join("workspace"));
    state
}

fn edit_note(state: &mut State, text: &str) {
    state.open_file("note.rs");
    assert!(wait_until(|| {
        state.tick();
        state.preview.viewer.is_some()
    }));
    state.enter_edit_mode();
    let editor = state.code.editor.as_mut().expect("editor");
    editor.text = text.to_owned();
    editor.dirty = true;
}

fn copied(dir: &Path, text: &str) -> bool {
    let Ok(windows) = fs::read_dir(dir.join("data/unsaved")) else {
        return false;
    };
    windows.flatten().any(|window| {
        fs::read_dir(window.path()).is_ok_and(|files| {
            files
                .flatten()
                .any(|file| fs::read_to_string(file.path()).is_ok_and(|body| body.contains(text)))
        })
    })
}

/// The window that dies: it types, waits for nothing but the pause, and sleeps until killed.
#[test]
fn recovery_child_types_and_waits() {
    let Some(dir) = lumen_common::proc::login_env::var_os(CHILD) else {
        return;
    };
    let dir = PathBuf::from(dir);
    let mut state = state_in(&dir);
    edit_note(&mut state, "typed, never saved\n");
    assert!(wait_until(|| {
        state.tick();
        copied(&dir, "typed, never saved")
    }));
    fs::write(dir.join("ready"), "").expect("ready");
    std::thread::sleep(Duration::from_secs(60));
}

#[test]
fn text_of_a_window_that_was_killed_comes_back_and_a_live_window_keeps_its_own() {
    let dir = TestDir::with_prefix("lumen-recovery", "kill").canonical();
    fs::create_dir_all(dir.join("workspace")).expect("workspace");
    fs::write(dir.join("workspace/note.rs"), "old\n").expect("file");
    let module = module_path!()
        .split_once("::")
        .map_or("", |(_, module)| module);
    let mut child = lumen_common::proc::command(std::env::current_exe().expect("test binary"))
        .args([
            &format!("{module}::recovery_child_types_and_waits"),
            "--exact",
        ])
        .env(CHILD, &*dir)
        .spawn()
        .expect("child");
    let ready = wait_until(|| dir.join("ready").exists());
    // While it runs, another window must leave its copy alone.
    let mut other = state_in(&dir);
    other.offer_recovery();
    let asked_while_alive = other.confirm_state().is_some();
    child.kill().expect("kill");
    child.wait().expect("reaped");
    assert!(ready, "the child never copied its text");
    assert!(!asked_while_alive);
    drop(other);

    let mut state = state_in(&dir);
    state.offer_recovery();
    assert_eq!(
        state.confirm_state().map(|confirm| confirm.kind.clone()),
        Some(ConfirmKind::RestoreUnsaved)
    );
    state.confirm_accept();
    assert!(
        wait_until(|| {
            state.tick();
            state
                .code
                .editor
                .as_ref()
                .is_some_and(|editor| editor.dirty && editor.text == "typed, never saved\n")
        }),
        "status: {}",
        state.status
    );
    assert!(copied(&dir, "typed, never saved"), "kept until saved");
    state.save_editor(false);
    assert!(wait_until(|| {
        state.tick();
        !copied(&dir, "typed, never saved")
    }));
}

#[cfg(unix)]
#[test]
fn quitting_asks_when_the_store_cannot_be_written() {
    use std::os::unix::fs::PermissionsExt as _;
    let (mut state, dir) = fresh_state("exit-unwritable");
    let data = dir.join("data");
    let mode = |bits| fs::set_permissions(&data, fs::Permissions::from_mode(bits));
    mode(0o500).expect("read-only");
    state.new_session();
    let refused = !state.allow_close();
    let body = state.confirm_state().map(|confirm| confirm.body.clone());
    mode(0o700).expect("writable");
    assert!(refused, "status: {}", state.status);
    assert!(
        body.as_deref()
            .is_some_and(|body| body.contains("could not save")),
        "{body:?}"
    );
}

#[test]
fn two_dead_windows_copies_of_one_file_are_both_kept() {
    let dir = TestDir::with_prefix("lumen-recovery", "twice").canonical();
    let workspace = dir.join("workspace");
    fs::create_dir_all(&workspace).expect("workspace");
    fs::write(workspace.join("note.rs"), "old\n").expect("file");
    for (window, text) in [("1-1-0", "first window"), ("2-2-0", "second window")] {
        let folder = dir.join("data/unsaved").join(window);
        fs::create_dir_all(&folder).expect("folder");
        let copy = serde_json::json!({
            "root": &*workspace, "path": "note.rs", "base": "", "text": text,
        });
        fs::write(folder.join("note.json"), copy.to_string()).expect("copy");
    }
    let mut state = state_in(&dir);
    state.offer_recovery();
    state.confirm_accept();
    assert!(wait_until(|| {
        state.tick();
        !state.recovery_pending()
    }));
    state.write_copies_now();
    assert!(copied(&dir, "first window"), "the first copy was lost");
    assert!(copied(&dir, "second window"), "the second copy was lost");
}

#[test]
fn a_buffer_that_grew_past_the_limit_keeps_no_older_copy() {
    let dir = TestDir::with_prefix("lumen-recovery", "large").canonical();
    fs::create_dir_all(dir.join("workspace")).expect("workspace");
    fs::write(dir.join("workspace/note.rs"), "old\n").expect("file");
    let mut state = state_in(&dir);
    edit_note(&mut state, "small for now\n");
    assert!(wait_until(|| {
        state.tick();
        copied(&dir, "small for now")
    }));
    let editor = state.code.editor.as_mut().expect("editor");
    editor.text = "x".repeat(editor::recovery::MAX_COPY_BYTES + 1);
    assert!(wait_until(|| {
        state.tick();
        !copied(&dir, "small for now")
    }));
    state.discard_editor();
}
