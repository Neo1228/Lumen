//! What large files and many tabs cost in memory. Each growth check runs in a process of its own,
//! so that nothing else moves the figure.

use super::super::support::*;
use crate::editor::TAB_TEXT_LIMIT;
use crate::*;
use lumen_core::textlines::MAX_LINES;
use std::fs;
use std::io::Write as _;

/// Resident memory of this process.
fn resident() -> usize {
    let out = lumen_common::proc::command("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps");
    let text = String::from_utf8_lossy(&out.stdout);
    text.trim().parse::<usize>().expect("rss") * 1024
}

/// Run the test `name` again in a child process; `true` in that child.
fn alone(name: &str) -> bool {
    if lumen_common::proc::login_env::var("LUMEN_MEMORY_CHILD").is_ok() {
        return true;
    }
    let exe = std::env::current_exe().expect("test binary");
    let filter = format!("tests::editor::large_memory::{name}");
    let out = lumen_common::proc::command(exe)
        .args([
            filter.as_str(),
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("LUMEN_MEMORY_CHILD", "1")
        .output()
        .expect("child test");
    let said = String::from_utf8_lossy(&out.stdout);
    println!("{said}");
    assert!(
        out.status.success() && said.contains("1 passed"),
        "{said}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    false
}

fn write_repeated(path: &Path, piece: &str, bytes: usize) {
    let block = piece.repeat(64 * 1024 / piece.len());
    let mut file = fs::File::create(path).expect("create");
    for _ in 0..bytes / block.len() {
        file.write_all(block.as_bytes()).expect("write");
    }
}

fn open(state: &mut State, name: &str) {
    state.open_file(name);
    wait_for(state, |s| {
        s.files.tree.pending_open == 0 && s.preview.viewer.as_ref().is_some_and(|v| v.path == name)
    });
}

const MIB: usize = 1024 * 1024;

/// The limit counts text held. Resident memory also keeps pages the allocator has freed and not
/// given back (glibc holds about as much again), so growth is allowed twice the limit.
fn grown(before: usize, what: &str) {
    let growth = resident().saturating_sub(before);
    println!("{what}: +{} MiB", growth / MIB);
    assert!(growth < 2 * TAB_TEXT_LIMIT, "{what}: {growth} bytes");
}

#[test]
fn a_file_of_newlines_is_cut_and_stays_within_the_limit() {
    if !alone("a_file_of_newlines_is_cut_and_stays_within_the_limit") {
        return;
    }
    let (mut state, dir) = fresh_state("memory-newlines");
    write_repeated(&dir.join("workspace/n.txt"), "\n", 128 * MIB);
    let before = resident();
    open(&mut state, "n.txt");
    let viewer = state.preview.viewer.as_ref().expect("viewer");
    assert_eq!(viewer.lines.len(), MAX_LINES);
    assert!(viewer.truncated);
    assert!(viewer.lines.held_bytes() < 5 * MAX_LINES);
    let notice = state.editor_limit_notice().expect("a notice");
    assert!(notice.contains("lines are shown"), "{notice}");
    state.enter_edit_mode();
    assert!(state.code.editor.is_none(), "{}", state.status);
    assert!(state.status.contains("read-only"), "{}", state.status);
    grown(before, "newlines");
}

#[test]
fn one_long_line_stays_within_the_limit() {
    if !alone("one_long_line_stays_within_the_limit") {
        return;
    }
    let (mut state, dir) = fresh_state("memory-one-line");
    write_repeated(&dir.join("workspace/one.json"), "[1,2,3],", 128 * MIB);
    let before = resident();
    open(&mut state, "one.json");
    let viewer = state.preview.viewer.as_ref().expect("viewer");
    assert_eq!(viewer.lines.len(), 1);
    assert_eq!(viewer.lines[0].len(), 128 * MIB);
    grown(before, "one line");
}

#[test]
fn fifty_large_tabs_stay_within_the_limit() {
    if !alone("fifty_large_tabs_stay_within_the_limit") {
        return;
    }
    let (mut state, dir) = fresh_state("memory-tabs");
    let line = format!("{}\n", "x".repeat(99));
    for tab in 0..50 {
        write_repeated(&dir.join(format!("workspace/t{tab}.txt")), &line, 20 * MIB);
    }
    let before = resident();
    for tab in 0..50 {
        open(&mut state, &format!("t{tab}.txt"));
        assert!(state.tab_text_bytes() <= TAB_TEXT_LIMIT);
    }
    grown(before, "fifty tabs");
    // The first tab gave its text up long ago; showing it reads the file again.
    let first = state.editor_tab_for_path("t0.txt").expect("tab");
    state.switch_editor_tab(first);
    let viewer = state.preview.viewer.as_ref().expect("viewer");
    assert_eq!(viewer.path, "t0.txt");
    assert!(viewer.lines.len() > 200_000, "{}", viewer.lines.len());
    assert!(state.tab_text_bytes() <= TAB_TEXT_LIMIT);
    grown(before, "after going back");
}

/// `count` files that together pass the limit, each opened in turn.
fn fill_past_the_limit(state: &mut State, dir: &Path) {
    let line = format!("{}\n", "y".repeat(99));
    for tab in 0..5 {
        let name = format!("f{tab}.txt");
        if let Some(index) = state.editor_tab_for_path(&name) {
            state.switch_editor_tab(index);
        } else {
            write_repeated(&dir.join("workspace").join(&name), &line, 64 * MIB);
            open(state, &name);
        }
    }
}

#[test]
fn a_dropped_tab_keeps_its_place_unless_the_file_changed() {
    let (mut state, dir) = fresh_state("memory-reload");
    fs::write(dir.join("workspace/kept.rs"), "one\ntwo\nthree\n").expect("fixture");
    open(&mut state, "kept.rs");
    state.enter_edit_mode();
    state.set_caret(4);
    // An unsaved buffer is never given up.
    fs::write(dir.join("workspace/dirty.rs"), "a\n").expect("fixture");
    open(&mut state, "dirty.rs");
    fill_past_the_limit(&mut state, &dir);
    let tab = state.editor_tab_for_path("dirty.rs").expect("tab");
    state.switch_editor_tab(tab);
    state.enter_edit_mode();
    state.handle_key(lumen_input::KeyInput::Text("z".into()));
    let other = state.editor_tab_for_path("f0.txt").expect("tab");
    state.switch_editor_tab(other);
    fill_past_the_limit(&mut state, &dir);

    let tab = state.editor_tab_for_path("dirty.rs").expect("tab");
    let held = |state: &State, path: &str| {
        state
            .code
            .tools
            .tabs
            .slots
            .iter()
            .filter_map(|slot| slot.payload.as_ref())
            .find(|payload| payload.viewer.path == path)
            .map(|payload| payload.viewer.lines.is_empty() && payload.editor.is_none())
    };
    assert_eq!(held(&state, "kept.rs"), Some(true), "given up");
    assert_eq!(held(&state, "dirty.rs"), Some(false), "unsaved stays");
    state.switch_editor_tab(tab);
    assert_eq!(state.code.editor.as_ref().expect("editor").text, "za\n");

    let tab = state.editor_tab_for_path("kept.rs").expect("tab");
    state.switch_editor_tab(tab);
    let editor = state.code.editor.as_ref().expect("edit mode comes back");
    assert_eq!(
        (editor.text.as_str(), editor.cursor),
        ("one\ntwo\nthree\n", 4)
    );

    // Changed on disk while it was away: the new text shows.
    fill_past_the_limit(&mut state, &dir);
    assert_eq!(held(&state, "kept.rs"), Some(true));
    fs::write(dir.join("workspace/kept.rs"), "new\n").expect("change");
    let tab = state.editor_tab_for_path("kept.rs").expect("tab");
    state.switch_editor_tab(tab);
    assert_eq!(state.code.editor.as_ref().expect("editor").text, "new\n");
    assert_eq!(
        *state.preview.viewer.as_ref().expect("viewer").lines,
        vec!["new"]
    );
}
