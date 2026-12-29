//! Keyboard model of every menu and picker: roving active row, disabled rows, typeahead with the
//! injectable clock, Escape/Tab closing and giving focus back, and the clipboard seam.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use lumen_core::dock::PRIMARY_GROUP;
use lumen_input::KeyInput;

use super::support::*;
use crate::*;

#[derive(Clone, Default)]
struct Recorder {
    texts: Rc<RefCell<Vec<String>>>,
    unavailable: bool,
}

impl Clipboard for Recorder {
    fn set_text(&self, text: &str) -> bool {
        if self.unavailable {
            return false;
        }
        self.texts.borrow_mut().push(text.to_owned());
        true
    }
}

fn open(state: &mut State, key: &str) {
    state.handle_context(40.0, 40.0, Some(key.into()));
}

fn text(state: &mut State, typed: &str) {
    state.handle_key(KeyInput::Text(typed.into()));
}

fn active(state: &State) -> Option<usize> {
    state.input().context_menu_index
}

fn labels(state: &State, key: &str) -> Vec<String> {
    state
        .context_menu_entries(key)
        .into_iter()
        .map(|row| row.label)
        .collect()
}

fn state_with_chat(tag: &str) -> (State, TestDir, String) {
    let (mut state, dir) = fresh_state(tag);
    state.new_session();
    let index = state.active_index();
    state.chats.sessions[index]
        .messages
        .push(Msg::user("question"));
    state.chats.sessions[index]
        .messages
        .push(Msg::assistant("answer"));
    let id = state.chats.sessions[index].id.clone();
    (state, dir, id)
}

#[test]
fn breakpoints_move_with_the_lines_typed_above_them() {
    let (mut state, dir) = fresh_state("breakpoint-follow");
    std::fs::write(dir.join("pay.py"), "a = 1\nb = 2\ncharge(card)\n").expect("write");
    state.set_workspace(&dir);
    state.code.editor = lumen_editor::editor::load(&state.ws.cwd, "pay.py", 1 << 20).ok();
    state.toggle_breakpoint(2);
    let editor = state.code.editor.as_mut().expect("editor");
    editor.text.insert(0, '\n');
    state.tick();
    assert_eq!(state.editor_breakpoints(), [3]);
}

#[test]
fn an_open_session_menu_stays_on_its_chat_when_another_arrives_on_top() {
    let (mut state, _dir, id) = state_with_chat("menu-identity");
    let index = state.active_index();
    open(&mut state, &format!("session.{index}"));
    let added = state.new_background_session();
    let added = state.chats.sessions[added].id.clone();
    // Delete is the last row.
    state.handle_key(KeyInput::Up);
    state.handle_key(KeyInput::Enter);
    state.confirm_accept();
    assert!(state.chats.sessions.iter().all(|session| session.id != id));
    assert!(
        state
            .chats
            .sessions
            .iter()
            .any(|session| session.id == added)
    );
}

#[test]
fn typeahead_picks_rows_by_prefix_and_resets_after_a_second() {
    let (mut state, _dir) = fresh_state("menu-typeahead");
    state.new_session();
    state.store.clock.freeze();
    open(&mut state, "session.0");
    text(&mut state, "f");
    assert_eq!(active(&state), Some(4), "Fork Session");
    text(&mut state, "o");
    assert_eq!(active(&state), Some(4), "`fo` still matches Fork Session");
    state.store.clock.advance(Duration::from_millis(1001));
    text(&mut state, "r");
    assert_eq!(
        active(&state),
        Some(5),
        "buffer reset: `r` is Rename, not `for`"
    );
    text(&mut state, "e");
    text(&mut state, "x");
    assert_eq!(
        active(&state),
        Some(5),
        "no row starts with `rex`: the row stays"
    );
    state.store.clock.advance(Duration::from_millis(1001));
    text(&mut state, "d");
    assert_eq!(active(&state), Some(6), "Delete Session");
    assert!(
        state.input().context_menu.is_some(),
        "typing never closes the menu"
    );
}

#[test]
fn disabled_rows_are_skipped_and_never_run() {
    let (mut state, _dir, id) = state_with_chat("menu-disabled");
    // Assistant message: Rewind (row 2) is only for user messages.
    open(&mut state, &format!("msg.act.1.{id}.copy"));
    let rows = state.context_menu_entries(&format!("msg.act.1.{id}.copy"));
    assert_eq!(
        rows.iter()
            .map(|r| (r.label.as_str(), r.enabled))
            .collect::<Vec<_>>(),
        [
            ("Copy message", true),
            ("Reply", true),
            ("Rewind to here", false),
            ("Fork from this response", true)
        ]
    );
    state.handle_key(KeyInput::Home);
    state.handle_key(KeyInput::Down);
    state.handle_key(KeyInput::Down);
    assert_eq!(
        active(&state),
        Some(3),
        "Down skips the disabled Rewind row"
    );
    state.handle_key(KeyInput::Up);
    assert_eq!(active(&state), Some(1));
    // Typeahead skips disabled rows too: `r` finds Reply, never Rewind.
    state.store.clock.freeze();
    text(&mut state, "r");
    assert_eq!(active(&state), Some(1));
    state.store.clock.advance(Duration::from_secs(2));
    text(&mut state, "r");
    assert_eq!(
        active(&state),
        Some(1),
        "Rewind is disabled, so `r` stays on Reply"
    );
    // A user message: Fork is disabled and Rewind is the last reachable row.
    state.close_context_menu();
    open(&mut state, &format!("msg.hit.0.{id}.row"));
    state.handle_key(KeyInput::End);
    assert_eq!(active(&state), Some(2));
    state.handle_key(KeyInput::Enter);
    assert!(state.input().context_menu.is_none());
    let index = state.active_index();
    assert_eq!(
        state.chats.sessions[index].messages.len(),
        0,
        "Rewind to here ran"
    );
}

#[test]
fn escape_and_tab_close_the_menu_and_give_focus_back() {
    let (mut state, _dir) = fresh_state("menu-focus");
    state.new_session();
    for close in [KeyInput::Escape, KeyInput::Tab, KeyInput::BackTab] {
        state.set_focus(FocusArea::Viewer);
        state.set_focused_group(PRIMARY_GROUP);
        open(&mut state, "session.0");
        // Anything that moved focus while the menu was up is undone on close.
        state.set_focus(FocusArea::Chat);
        state.handle_key(close);
        assert!(state.input().context_menu.is_none());
        assert_eq!(
            state.focus(),
            FocusArea::Viewer,
            "focus restored to the invoker"
        );
    }
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one data table, one case per menu kind"
)]
fn every_menu_kind_lists_its_rows_and_runs_from_the_keyboard() {
    let (mut state, _dir, id) = state_with_chat("menu-kinds");
    state.push_inbox("Done", "finished", "complete", &id);
    let tab_key = format!("tab.session.{id}");
    let cases: Vec<(String, Vec<&str>)> = vec![
        (
            tab_key.clone(),
            vec![
                "Pin Tab",
                "Rename",
                "Tab Colour",
                "Copy Tab ID",
                "Fork",
                "Close tab",
                "Close other tabs",
                "Close tabs to the left",
                "Close tabs to the right",
                "Close all tabs",
                "Move left",
                "Move right",
                "Reopen closed tab",
                "Open in split horizontally",
                "Open in split vertically",
                "Move to new window",
                "Split with terminal",
                "New session",
            ],
        ),
        (
            format!("dock.2.tab.session.{id}"),
            vec![
                "Pin Tab",
                "Rename",
                "Tab Colour",
                "Copy Tab ID",
                "Fork",
                "Close tab",
                "Close other tabs",
                "Close tabs to the left",
                "Close tabs to the right",
                "Close all tabs",
                "Move left",
                "Move right",
                "Reopen closed tab",
                "Open in split horizontally",
                "Open in split vertically",
                "Move to primary pane",
                "Close pane",
            ],
        ),
        (
            "composer".into(),
            vec![
                "New session",
                "Toggle sidebar",
                "Toggle inspector",
                "Split with terminal",
                "Settings",
            ],
        ),
        (
            format!("msg.act.0.{id}.copy"),
            vec![
                "Copy message",
                "Reply",
                "Rewind to here",
                "Fork from this response",
            ],
        ),
        (
            "terminal.body".into(),
            vec![
                "Copy",
                "Add to Chat",
                "Select All",
                "Paste",
                "Quick Commands…",
                "Find…",
                "Command History…",
                "Split Terminal Right",
                "Split Terminal Down",
                "Open Floating Terminal",
                "Set Title…",
                "Clear Title",
                "Copy Terminal ID",
                "Copy Pane ID",
                "Copy Terminal Output",
                "Copy Last Command Output",
                "Restart Terminal",
                "Clear Screen",
                "Reset Terminal",
            ],
        ),
        (
            "dock.3.terminal.copy".into(),
            vec![
                "Copy",
                "Add to Chat",
                "Select All",
                "Paste",
                "Quick Commands…",
                "Find…",
                "Command History…",
                "Split Terminal Right",
                "Split Terminal Down",
                "Open Floating Terminal",
                "Set Title…",
                "Clear Title",
                "Copy Terminal ID",
                "Copy Pane ID",
                "Copy Terminal Output",
                "Copy Last Command Output",
                "Restart Terminal",
                "Clear Screen",
                "Reset Terminal",
            ],
        ),
        (
            "inbox.entry.0".into(),
            vec!["Open", "Mark read", "Mark all read", "Dismiss"],
        ),
    ];
    for (key, expected) in cases {
        assert_eq!(labels(&state, &key), expected, "rows of {key}");
        open(&mut state, &key);
        state.handle_key(KeyInput::Down);
        assert!(active(&state).is_some(), "{key}: Down activates a row");
        state.handle_key(KeyInput::Escape);
        assert!(state.input().context_menu.is_none(), "{key}: Escape closes");
    }
    // A primary tab menu: Down + Enter closes the tab.
    state.new_session();
    let before = state.chats.sessions.len();
    open(&mut state, "tab.settings");
    state.show_settings();
    state.handle_key(KeyInput::Down);
    state.handle_key(KeyInput::Enter);
    assert!(state.input().context_menu.is_none());
    assert_eq!(
        state.chats.sessions.len(),
        before,
        "closing the Settings tab keeps sessions"
    );
}

// ---- pickers ----------------------------------------------------------------------------

#[test]
fn choosing_from_a_choice_picker_restores_the_invokers_focus() {
    let (mut state, _dir) = fresh_state("picker-focus");
    state.new_session();
    state.set_focus(FocusArea::Viewer);
    state.set_picker(PickerKind::Modes);
    assert_eq!(state.focus(), FocusArea::Chat, "the picker takes focus");
    state.picker_pick(0);
    assert_eq!(state.palette.picker, PickerKind::None);
    assert_eq!(
        state.focus(),
        FocusArea::Viewer,
        "focus returns after choosing"
    );
}

// ---- clipboard seam ---------------------------------------------------------------------

#[test]
fn an_unavailable_clipboard_reports_failure_in_every_copy_path() {
    let (mut state, _dir) = fresh_state("clipboard-down");
    state.set_clipboard_backend(Box::new(Recorder {
        unavailable: true,
        ..Recorder::default()
    }));
    state.copy_text("x", "path");
    assert_eq!(state.status, "Clipboard unavailable");
    state.terminal_copy();
    assert_eq!(state.status, "Copy failed: clipboard unavailable");
    state.preview.viewer = Some(ViewerState {
        rev: 0,
        path: "a.txt".into(),
        is_binary: false,
        size: 1,
        lines: Arc::new(vec!["x".into()]),
        image_png: None,
        encoding: None,
        eol: None,
        truncated: false,
        search: String::new(),
        search_matches: Vec::new(),
        search_index: 0,
        selected_line: None,
    });
    state.set_focus(FocusArea::Viewer);
    state.handle_key(KeyInput::Copy);
    assert_eq!(state.status, "Copy failed: clipboard unavailable");
}
