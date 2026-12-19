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
    state.sessions[index].messages.push(Msg::user("question"));
    state.sessions[index]
        .messages
        .push(Msg::assistant("answer"));
    let id = state.sessions[index].id.clone();
    (state, dir, id)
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
fn space_and_enter_run_the_active_row_and_close_the_menu() {
    let (mut state, _dir) = fresh_state("menu-space");
    state.new_session();
    state.new_session();
    state.select_session(1);
    open(&mut state, "session.0");
    state.handle_key(KeyInput::Down);
    text(&mut state, " ");
    assert!(state.input().context_menu.is_none());
    assert_eq!(state.active_index(), 0, "Open ran on Space");
}

#[test]
fn home_end_page_keys_and_left_right_on_a_flat_menu() {
    let (mut state, _dir) = fresh_state("menu-home-end");
    state.new_session();
    open(&mut state, "session.0");
    state.handle_key(KeyInput::End);
    assert_eq!(active(&state), Some(6));
    state.handle_key(KeyInput::PageUp);
    assert_eq!(active(&state), Some(0));
    state.handle_key(KeyInput::PageDown);
    assert_eq!(active(&state), Some(6));
    state.handle_key(KeyInput::Home);
    assert_eq!(active(&state), Some(0));
    state.handle_key(KeyInput::Right);
    state.handle_key(KeyInput::Left);
    assert_eq!(
        active(&state),
        Some(0),
        "no submenu: sideways keys do nothing"
    );
    assert!(
        state.input().context_menu.is_some(),
        "and keep the menu open"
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
        state.sessions[index].messages.len(),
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
fn a_command_key_closes_the_menu_and_still_runs() {
    let (mut state, _dir) = fresh_state("menu-command");
    open(&mut state, "session.0");
    let before = state.sessions.len();
    state.handle_key(KeyInput::NewSession);
    assert!(state.input().context_menu.is_none());
    assert_eq!(state.sessions.len(), before + 1);
}

#[test]
fn editing_keys_close_the_menu_without_reaching_the_draft() {
    let (mut state, _dir) = fresh_state("menu-editing");
    state.draft = "keep".into();
    state.cursor = 4;
    for key in [
        KeyInput::Backspace,
        KeyInput::Delete,
        KeyInput::Paste,
        KeyInput::Newline,
    ] {
        open(&mut state, "session.0");
        state.handle_key(key);
        assert!(state.input().context_menu.is_none());
        assert_eq!(state.draft, "keep");
    }
}

#[test]
fn an_open_menu_takes_tab_enter_space_and_escape_from_the_window_host() {
    let (mut state, _dir) = fresh_state("menu-host-flags");
    assert!(!state.wants_raw_tab());
    open(&mut state, "session.0");
    assert!(
        state.wants_raw_tab(),
        "Tab reaches the menu instead of moving focus"
    );
    assert!(
        state.wants_raw_escape(),
        "Escape is not swallowed as 'clear focus'"
    );
    assert!(
        state.wants_text_input(),
        "Enter/Space do not press the focused button"
    );
}

#[test]
fn hovering_a_row_makes_it_active_and_disabled_rows_are_ignored() {
    let (mut state, _dir, id) = state_with_chat("menu-hover");
    open(&mut state, &format!("msg.hit.0.{id}.row"));
    state.set_hover(Some("context.item.2".into()));
    assert_eq!(active(&state), Some(2));
    state.set_hover(Some("context.item.3".into()));
    assert_eq!(
        active(&state),
        Some(2),
        "Fork is disabled for a user message"
    );
    state.handle_key(KeyInput::Up);
    assert_eq!(
        active(&state),
        Some(1),
        "the keyboard continues from the hovered row"
    );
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
                "Paste",
                "Select All",
                "Find…",
                "Command history…",
                "Clear screen",
                "Reset terminal",
                "Split terminal right",
                "Split terminal down",
                "Open floating terminal",
                "Quick commands…",
                "Set title…",
                "Copy terminal output",
                "Copy last command output",
                "Restart terminal",
            ],
        ),
        (
            "dock.3.terminal.copy".into(),
            vec![
                "Copy",
                "Paste",
                "Select All",
                "Find…",
                "Command history…",
                "Clear screen",
                "Reset terminal",
                "Split terminal right",
                "Split terminal down",
                "Open floating terminal",
                "Quick commands…",
                "Set title…",
                "Copy terminal output",
                "Copy last command output",
                "Restart terminal",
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
    let before = state.sessions.len();
    open(&mut state, "tab.settings");
    state.show_settings();
    state.handle_key(KeyInput::Down);
    state.handle_key(KeyInput::Enter);
    assert!(state.input().context_menu.is_none());
    assert_eq!(
        state.sessions.len(),
        before,
        "closing the Settings tab keeps sessions"
    );
}

#[test]
fn terminal_and_inbox_menus_disable_rows_that_cannot_run() {
    let (mut state, _dir, id) = state_with_chat("menu-disabled-kinds");
    // No terminal yet: every row that needs one is disabled and the keyboard lands on the
    // first row that can run, "Set title…".
    open(&mut state, "terminal.body");
    state.handle_key(KeyInput::Down);
    assert_eq!(active(&state), Some(7));
    state.close_context_menu();
    // Inbox: "Mark all read" needs an unread entry.
    state.push_inbox("Done", "finished", "complete", &id);
    open(&mut state, "inbox.entry.0");
    state.handle_key(KeyInput::End);
    assert_eq!(active(&state), Some(3), "Dismiss");
    state.handle_key(KeyInput::Enter);
    assert!(state.inbox.is_empty(), "Dismiss removed the entry");
}

#[test]
fn the_menu_keeps_working_after_the_rows_changed_under_it() {
    let (mut state, _dir) = fresh_state("menu-stale");
    state.new_session();
    open(&mut state, "session.0");
    state.handle_key(KeyInput::End);
    state.handle_key(KeyInput::Enter);
    assert!(state.input().context_menu.is_none());
    // The session is gone: a menu opened on its old key falls back to the app menu.
    open(&mut state, "session.5");
    state.handle_key(KeyInput::End);
    assert_eq!(active(&state), Some(4), "Settings, the last app-menu row");
}

// ---- pickers ----------------------------------------------------------------------------

#[test]
fn choice_pickers_wrap_type_ahead_and_close_with_tab_or_escape() {
    let (mut state, _dir) = fresh_state("picker-choices");
    state.set_picker(PickerKind::Modes);
    state.handle_key(KeyInput::Home);
    assert_eq!(state.picker().index, 0);
    state.handle_key(KeyInput::Up);
    assert_eq!(state.picker().index, 2, "Up from the first row wraps");
    state.handle_key(KeyInput::Down);
    assert_eq!(state.picker().index, 0, "Down from the last row wraps");
    state.handle_key(KeyInput::End);
    assert_eq!(state.picker().index, 2);
    state.store.clock.freeze();
    text(&mut state, "b");
    assert_eq!(state.picker().index, 1, "Build");
    state.store.clock.advance(Duration::from_secs(2));
    text(&mut state, " ");
    assert_eq!(state.picker().kind, PickerKind::None, "Space picks the row");
    assert_eq!(state.settings().mode, HarnessMode::Build);

    state.set_picker(PickerKind::Efforts);
    state.store.clock.freeze();
    text(&mut state, "m");
    let first = state.picker().index;
    text(&mut state, "m");
    assert_ne!(
        state.picker().index,
        first,
        "repeating a letter cycles the rows"
    );
    state.handle_key(KeyInput::Tab);
    assert_eq!(
        state.picker().kind,
        PickerKind::None,
        "Tab closes a choice list"
    );
}

#[test]
fn filter_pickers_clamp_jump_with_home_end_and_step_with_tab() {
    let (mut state, _dir) = fresh_state("picker-filter");
    state.set_picker(PickerKind::Commands);
    let count = state.picker_count();
    assert!(count > 3);
    state.handle_key(KeyInput::End);
    assert_eq!(state.picker().index, count - 1);
    state.handle_key(KeyInput::Down);
    assert_eq!(
        state.picker().index,
        count - 1,
        "a command list does not wrap"
    );
    state.handle_key(KeyInput::PageUp);
    assert_eq!(state.picker().index, 0);
    state.handle_key(KeyInput::Up);
    assert_eq!(state.picker().index, 0);
    state.handle_key(KeyInput::Tab);
    assert_eq!(state.picker().index, 1);
    state.handle_key(KeyInput::BackTab);
    assert_eq!(state.picker().index, 0);
    text(&mut state, "s");
    assert_eq!(state.picker().query, "s", "letters still go to the query");
}

#[test]
fn escape_closes_a_picker_and_gives_focus_back_to_where_it_opened() {
    let (mut state, _dir) = fresh_state("picker-focus");
    for open_picker in [
        KeyInput::CommandPalette,
        KeyInput::QuickOpen,
        KeyInput::JumpPalette,
    ] {
        state.set_focus(FocusArea::Viewer);
        state.handle_key(open_picker);
        assert_ne!(state.picker().kind, PickerKind::None);
        assert_eq!(
            state.focus(),
            FocusArea::Chat,
            "the picker takes focus while open"
        );
        state.handle_key(KeyInput::Escape);
        assert_eq!(state.picker().kind, PickerKind::None);
        assert_eq!(state.focus(), FocusArea::Viewer, "Escape returns it");
    }
    state.set_focus(FocusArea::Files);
    state.set_picker(PickerKind::Efforts);
    state.handle_key(KeyInput::Escape);
    assert_eq!(state.focus(), FocusArea::Files);
}

#[test]
fn a_palette_command_that_opens_a_picker_returns_to_the_original_invoker() {
    let (mut state, _dir) = fresh_state("picker-chain");
    state.set_focus(FocusArea::Viewer);
    state.handle_key(KeyInput::CommandPalette);
    let models = state
        .filtered_palette_commands()
        .iter()
        .position(|command| command.id == "models");
    state.picker_pick(models.unwrap_or(0));
    assert_eq!(state.picker().kind, PickerKind::Models);
    state.handle_key(KeyInput::Escape);
    assert_eq!(state.focus(), FocusArea::Viewer);
}

#[test]
fn an_exited_terminal_still_honours_app_shortcuts() {
    let (mut state, _dir) = fresh_state("terminal-exited-shortcuts");
    match exited_terminal(&mut state) {
        None => return,
        Some(exited) => assert!(exited, "the shell exited"),
    }
    state.handle_key(KeyInput::CommandPalette);
    assert_eq!(state.picker().kind, PickerKind::Commands);
    state.handle_key(KeyInput::Escape);
    let before = state.sessions.len();
    state.show_center(CenterTab::Terminal);
    state.handle_key(KeyInput::NewSession);
    assert_eq!(state.sessions.len(), before + 1, "Cmd+N is not swallowed");
    state.show_center(CenterTab::Terminal);
    state.handle_key(KeyInput::Text("x".into()));
    assert!(
        state.status.contains("press Enter to restart"),
        "{}",
        state.status
    );
}

// ---- clipboard seam ---------------------------------------------------------------------

#[test]
fn copy_menu_rows_and_the_viewer_shortcut_write_through_the_clipboard_seam() {
    let (mut state, _dir) = fresh_state("clipboard-seam");
    let recorder = Recorder::default();
    state.set_clipboard_backend(Box::new(recorder.clone()));
    state.new_session();
    let index = state.active_index();
    state.sessions[index].title = "Plan the release".into();
    open(&mut state, "session.0");
    text(&mut state, "copy t");
    state.handle_key(KeyInput::Enter);
    assert_eq!(recorder.texts.borrow().as_slice(), ["Plan the release"]);
    assert_eq!(state.status, "Copied title");

    state.viewer = Some(ViewerState {
        rev: 0,
        path: "a.txt".into(),
        is_binary: false,
        size: 2,
        lines: vec!["one".into(), "two".into()],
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
    assert_eq!(
        recorder.texts.borrow().last().map(String::as_str),
        Some("one\ntwo")
    );
    assert_eq!(state.status, "Copied file");

    state.terminal_copy();
    assert_eq!(state.status, "Copied terminal output");
}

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
    state.viewer = Some(ViewerState {
        rev: 0,
        path: "a.txt".into(),
        is_binary: false,
        size: 1,
        lines: vec!["x".into()],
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
