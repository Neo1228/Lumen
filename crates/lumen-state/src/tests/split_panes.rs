//! Files, the diff and the browser split beside a chat or a terminal: which pane takes the keys,
//! closing, and the layout coming back after a restart.

use std::fs;

use lumen_core::dock::{PRIMARY_GROUP, SplitAxis};
use lumen_core::tabs::TabKind;
use lumen_input::KeyInput;

use super::support::*;
use crate::git::DiffSource;
use crate::*;

fn editor(path: &str) -> TabKind {
    TabKind::Editor(path.to_owned())
}

fn open_in(state: &mut State, path: &str) {
    state.open_file(path);
    let want = path.to_owned();
    wait_for(state, move |s| {
        s.viewer.as_ref().is_some_and(|v| v.path == want)
    });
}

fn workspace_with(tag: &str, files: &[&str]) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    let workspace = dir.join("workspace");
    for name in files {
        fs::write(workspace.join(name), format!("// {name}\n")).expect("write");
    }
    state.handle_resize(1512.0, 900.0);
    (state, dir)
}

fn split_right(state: &mut State, key: &str) {
    state.split_tab_by_key(key, SplitAxis::Horizontal);
}

#[test]
fn keys_go_to_the_focused_pane() {
    let (mut state, _dir) = workspace_with("split-keys", &["a.rs"]);
    open_in(&mut state, "a.rs");
    state.enter_edit_mode();
    split_right(&mut state, "tab.editor.a.rs");
    let pane = state.group_showing(&editor("a.rs")).expect("split");
    assert_eq!(state.focused_group(), pane);
    state.handle_key(KeyInput::Text("x".into()));
    assert!(
        state.editor_tab_info("a.rs").is_some_and(|info| info.dirty),
        "the focused file pane takes the typing"
    );
    let typed = state.editor.as_ref().map(|editor| editor.text.clone());

    state.focus_composer();
    state.handle_key(KeyInput::Text("hello".into()));
    assert_eq!(state.draft, "hello");
    assert_eq!(
        state.editor.as_ref().map(|editor| editor.text.clone()),
        typed,
        "the file pane no longer has the keys"
    );
    state.check_invariants().expect("workbench stays valid");
}

#[test]
fn two_file_panes_keep_one_live_buffer_that_follows_focus() {
    let (mut state, _dir) = workspace_with("split-two", &["a.rs", "b.rs"]);
    open_in(&mut state, "a.rs");
    open_in(&mut state, "b.rs");
    split_right(&mut state, "tab.editor.b.rs");
    let pane = state.group_showing(&editor("b.rs")).expect("split");
    assert_eq!(state.tabs().active, editor("a.rs"));
    assert_eq!(state.viewer.as_ref().map(|v| v.path.as_str()), Some("b.rs"));
    let peek = state.editor_peek("a.rs").expect("the other pane has text");
    assert_eq!(peek.lines.first().map(String::as_str), Some("// a.rs"));

    state.focus_pane(PRIMARY_GROUP);
    assert_eq!(state.viewer.as_ref().map(|v| v.path.as_str()), Some("a.rs"));
    assert_eq!(state.focused_group(), PRIMARY_GROUP);
    assert_eq!(state.group_showing(&editor("b.rs")), Some(pane));
    assert!(state.editor_peek("b.rs").is_some());
}

#[test]
fn a_file_opened_from_the_chat_lands_in_the_file_pane() {
    let (mut state, _dir) = workspace_with("split-host", &["a.rs", "b.rs"]);
    open_in(&mut state, "a.rs");
    split_right(&mut state, "tab.editor.a.rs");
    let pane = state.group_showing(&editor("a.rs")).expect("split");
    state.focus_composer();
    open_in(&mut state, "b.rs");
    assert_eq!(state.group_showing(&editor("b.rs")), Some(pane));
    assert_eq!(state.center_tab(), CenterTab::Chat, "the chat stays put");
}

#[test]
fn a_markdown_preview_stays_rendered_when_its_tab_splits_off() {
    let (mut state, _dir) = workspace_with("split-preview", &["notes.md"]);
    open_in(&mut state, "notes.md");
    if !state.viewer_preview {
        state.toggle_viewer_preview();
    }
    split_right(&mut state, "tab.editor.notes.md");
    assert!(state.viewer_preview);
    state.focus_composer();
    state.focus_pane(state.group_showing(&editor("notes.md")).expect("split"));
    assert!(state.viewer_preview);
}

#[test]
fn closing_the_pane_closes_its_buffer_and_asks_about_unsaved_edits() {
    let (mut state, _dir) = workspace_with("split-close", &["a.rs"]);
    open_in(&mut state, "a.rs");
    state.enter_edit_mode();
    split_right(&mut state, "tab.editor.a.rs");
    let pane = state.group_showing(&editor("a.rs")).expect("split");
    state.handle_key(KeyInput::Text("x".into()));
    state.close_dock_group(pane);
    assert!(state.edit_prompt().is_some(), "Save, Discard or Cancel");
    assert_eq!(state.group_showing(&editor("a.rs")), Some(pane));
    state.resolve_edit_prompt(PromptChoice::Discard);
    assert!(state.editor_tabs().is_empty());
    assert!(!state.dock().is_split(), "the emptied pane goes away");
    assert_eq!(state.center_tab(), CenterTab::Chat);
    state.check_invariants().expect("workbench stays valid");
}

#[test]
fn a_file_pane_comes_back_after_a_restart() {
    let (mut state, dir) = workspace_with("split-restore", &["a.rs"]);
    open_in(&mut state, "a.rs");
    split_right(&mut state, "tab.editor.a.rs");
    let pane = state.group_showing(&editor("a.rs")).expect("split");
    state.save();

    let mut restored = State::new_with_data_dir(dir.join("data"));
    restored.handle_resize(1512.0, 900.0);
    wait_for(&mut restored, |s| s.viewer.is_some());
    restored.tick();
    assert_eq!(restored.group_showing(&editor("a.rs")), Some(pane));
    assert_eq!(restored.center_tab(), CenterTab::Chat);
    restored.check_invariants().expect("workbench stays valid");
}

#[test]
fn a_diff_splits_beside_the_chat_and_is_read_again_after_a_restart() {
    let (mut state, dir) = workspace_with("split-diff", &["a.rs"]);
    state.open_diff_for("a.rs", None, DiffSource::Unstaged, None);
    split_right(&mut state, "tab.diff");
    let pane = state.group_showing(&TabKind::Diff).expect("split");
    assert_eq!(state.center_tab(), CenterTab::Chat);
    assert!(state.centre_diff_visible());
    assert!(state.diff_has_focus());
    state.focus_composer();
    assert!(!state.diff_has_focus(), "scroll keys stay with the chat");
    state.save();

    let mut restored = State::new_with_data_dir(dir.join("data"));
    restored.handle_resize(1512.0, 900.0);
    assert_eq!(restored.group_showing(&TabKind::Diff), Some(pane));
    assert_eq!(
        restored.scm.diff.as_ref().map(|diff| diff.path.as_str()),
        Some("a.rs")
    );
    restored.close_group_tab(pane, &TabKind::Diff);
    assert!(restored.scm.diff.is_none());
    assert!(!restored.dock().is_split());
}

#[test]
fn a_browser_pane_draws_inside_its_pane_and_keeps_its_keys_to_itself() {
    let (mut state, dir) = workspace_with("split-browser", &[]);
    state.browser_show_panel();
    split_right(&mut state, "tab.browser");
    let pane = state.group_showing(&TabKind::Browser).expect("split");
    assert!(state.browser().open);
    assert!(state.browser_on_screen());
    let (x, _, width, _) = state.browser_panel_rect(1512.0, 900.0);
    let widths = state.layout_widths();
    assert!(
        x >= widths.rail + widths.sidebar + width * 0.5,
        "the page sits in the right pane, not over the chat: x {x}, width {width}"
    );
    assert!(state.browser_has_focus());
    state.focus_composer();
    assert!(!state.browser_has_focus());
    state.save();

    let mut restored = State::new_with_data_dir(dir.join("data"));
    restored.handle_resize(1512.0, 900.0);
    assert_eq!(restored.group_showing(&TabKind::Browser), Some(pane));
    assert!(restored.browser().open);
    restored.close_group_tab(pane, &TabKind::Browser);
    assert!(!restored.browser().open);
    assert!(!restored.dock().is_split());
}

#[test]
fn a_file_splits_beside_a_terminal_and_takes_the_keys_from_it() {
    let (mut state, _dir) = workspace_with("split-terminal", &["a.rs"]);
    open_in(&mut state, "a.rs");
    state.select_tab_kind(TabKind::Terminal);
    state.select_tab_kind(editor("a.rs"));
    split_right(&mut state, "tab.editor.a.rs");
    state.select_tab_kind(TabKind::Terminal);
    let pane = state.group_showing(&editor("a.rs")).expect("split");
    assert_eq!(state.center_tab(), CenterTab::Terminal);
    state.focus_pane(pane);
    assert!(!state.terminal_input_active(), "the file pane has the keys");
    state.focus_pane(PRIMARY_GROUP);
    assert!(state.terminal_input_active() || state.term.session.is_none());
}
