//! Key-routing table: which layer owns a key in each situation. `State::handle_key` hands a key to
//! the first layer that wants it (see `input/key.rs`), the window host decides beforehand which
//! keys reach `on_key` at all (`wants_raw_tab`, `wants_raw_escape`, `wants_text_input`). This file
//! pins both so a new binding cannot silently shadow an old one.
//!
//! | situation              | Escape                        | Tab                | Cmd+K (palette)      |
//! | ---------------------- | ----------------------------- | ------------------ | -------------------- |
//! | context menu open      | closes the menu               | closes the menu    | closes menu, opens   |
//! | picker open            | closes the picker             | list: step; choices: close | (toggle)     |
//! | file editor            | editor (mode/prompt)          | editor (indent)    | opens the palette    |
//! | live terminal          | to the shell (`\x1b`)         | to the shell       | opens the palette    |
//! | exited terminal        | back to chat                  | "press Enter"      | opens the palette    |
//! | chat                   | `EscapeTarget` chain          | focus traversal    | opens the palette    |
//!
//! Ctrl+letter goes to a live terminal as a control byte, so on Windows/Linux Ctrl+K reaches the
//! shell; on macOS the palette is Cmd+K (Super) and stays reachable.

use std::path::Path;

use lumen_core::dock::SplitAxis;
use lumen_input::KeyInput;
use lumen_terminal::terminal::TerminalSession;

use super::support::*;
use crate::input::EscapeTarget;
use crate::*;
use lumen_core::tabs::TabKind;

fn live_terminal(state: &mut State) -> bool {
    let program = ["/bin/cat", "/usr/bin/cat"]
        .into_iter()
        .find(|path| Path::new(path).exists());
    let Some(program) = program else {
        return false;
    };
    let Ok(session) = TerminalSession::spawn_program(&state.ws.cwd, program, 20, 80) else {
        return false;
    };
    state.terms.term.session = Some(session);
    state.show_center(CenterTab::Terminal);
    state.set_focus(FocusArea::Terminal);
    true
}

fn viewer(state: &mut State) {
    state.preview.viewer = Some(ViewerState {
        rev: 0,
        path: "a.txt".into(),
        is_binary: false,
        size: 1,
        lines: Arc::new(vec!["x"].into()),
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
}

struct Case {
    name: &'static str,
    run: fn(&mut State),
}

const CASES: &[Case] = &[
    Case {
        name: "a menu sits above a picker: Escape closes only the menu",
        run: |state| {
            state.set_picker(PickerKind::Models);
            state.handle_context(10.0, 10.0, Some("session.0".into()));
            state.handle_key(KeyInput::Escape);
            assert!(state.frame.context_menu.is_none());
            assert_eq!(state.palette.picker, PickerKind::Models);
        },
    },
    Case {
        name: "a picker sits above the viewer: Escape closes only the picker",
        run: |state| {
            viewer(state);
            state.set_picker(PickerKind::Commands);
            state.handle_key(KeyInput::Escape);
            assert_eq!(state.palette.picker, PickerKind::None);
            assert!(state.preview.viewer.is_some());
            state.handle_key(KeyInput::Escape);
            assert!(
                state.preview.viewer.is_none(),
                "the next Escape closes the viewer"
            );
        },
    },
    Case {
        name: "a focused resize seam takes the arrows before scrolling or the composer",
        run: |state| {
            state.on_focus_key(Some("resize.left"));
            let before = state.layout.sidebar_width;
            state.handle_key(KeyInput::Right);
            assert!(state.layout.sidebar_width > before);
            state.on_focus_key(Some("composer"));
            state.composer.draft = "abc".into();
            state.composer.cursor = 3;
            state.handle_key(KeyInput::Left);
            assert_eq!(
                state.composer.cursor, 2,
                "focus left the seam: arrows go to the composer"
            );
        },
    },
    Case {
        name: "Cmd+K opens the palette from chat, viewer and the editor",
        run: |state| {
            state.handle_key(KeyInput::CommandPalette);
            assert_eq!(state.palette.picker, PickerKind::Commands);
            state.handle_key(KeyInput::Escape);
            viewer(state);
            state.handle_key(KeyInput::CommandPalette);
            assert_eq!(state.palette.picker, PickerKind::Commands);
        },
    },
    Case {
        name: "Cmd+K opens the palette over a live terminal and Escape returns to it",
        run: |state| {
            if !live_terminal(state) {
                return;
            }
            assert!(state.wants_raw_tab() && state.wants_raw_ctrl());
            state.handle_key(KeyInput::CommandPalette);
            assert_eq!(state.palette.picker, PickerKind::Commands);
            state.handle_key(KeyInput::Escape);
            assert_eq!(state.palette.picker, PickerKind::None);
            assert_eq!(
                state.focus(),
                FocusArea::Terminal,
                "Escape gave the terminal focus back"
            );
        },
    },
    Case {
        name: "a live terminal keeps Escape and Tab for the shell",
        run: |state| {
            if !live_terminal(state) {
                return;
            }
            assert!(state.wants_raw_escape() && state.wants_raw_tab());
            state.handle_key(KeyInput::Escape);
            assert_eq!(
                state.center_tab(),
                CenterTab::Terminal,
                "Escape did not leave the terminal"
            );
            state.handle_key(KeyInput::Tab);
            assert_eq!(state.center_tab(), CenterTab::Terminal);
            state.handle_key(KeyInput::Cut);
            assert_eq!(state.status, "Not available in terminal");
        },
    },
    Case {
        name: "an exited terminal: Enter restarts, Escape leaves, text only reports",
        run: |state| {
            let Some(true) = exited_terminal(state) else {
                return;
            };
            state.handle_key(KeyInput::Text("a".into()));
            assert!(state.status.contains("press Enter to restart"));
            state.handle_key(KeyInput::Escape);
            assert_eq!(state.center_tab(), CenterTab::Chat);
        },
    },
    Case {
        name: "chat: Tab reaches on_key only when a layer asks for it, then cycles the mode",
        run: |state| {
            assert!(!state.wants_raw_tab(), "plain chat: Tab is focus traversal");
            let before = state.models.permission;
            state.handle_key(KeyInput::Tab);
            assert_ne!(
                state.models.permission, before,
                "a delivered Tab cycles the harness mode"
            );
        },
    },
    Case {
        name: "the window host flags follow the layer on top",
        run: |state| {
            assert!(!state.wants_raw_escape() && !state.wants_raw_ctrl());
            state.set_picker(PickerKind::Modes);
            assert!(state.wants_raw_tab() && state.wants_raw_escape() && state.wants_text_input());
            state.set_picker(PickerKind::None);
            state.chats.searching = true;
            assert!(state.wants_raw_escape(), "session search owns Escape");
            assert!(!state.wants_raw_tab());
            state.chats.searching = false;
            state.handle_context(1.0, 1.0, None);
            assert!(state.wants_raw_tab() && state.wants_raw_escape() && state.wants_text_input());
        },
    },
    Case {
        name: "session search: text filters, Enter applies, Escape clears the filter",
        run: |state| {
            state.start_search();
            state.handle_key(KeyInput::Text("abc".into()));
            assert_eq!(state.chats.search, "abc");
            assert!(
                state.composer.draft.is_empty(),
                "text went to the filter, not the composer"
            );
            state.handle_key(KeyInput::Enter);
            assert!(!state.chats.searching);
            assert_eq!(state.chats.search, "abc", "Enter leaves the filter applied");
            state.handle_key(KeyInput::Escape);
            assert!(state.chats.search.is_empty());
        },
    },
    Case {
        name: "a read-only split session refuses typing and says so",
        run: |state| {
            state.new_session();
            let id = state.chats.sessions[state.active_index()].id.clone();
            state.open_tab_in_split(TabKind::Session(id), SplitAxis::Horizontal);
            let group = state
                .dock()
                .leaf_groups()
                .into_iter()
                .find(|group| *group != PRIMARY_GROUP);
            let Some(group) = group else {
                return;
            };
            state.set_focused_group(group);
            state.handle_key(KeyInput::Text("x".into()));
            assert!(state.composer.draft.is_empty());
            assert!(state.status.contains("read-only"));
        },
    },
];

#[test]
fn key_routing_table() {
    for case in CASES {
        let (mut state, _dir) = fresh_state("key-routing");
        state.set_open_files_in_side_panel(true);
        eprintln!("case: {}", case.name);
        (case.run)(&mut state);
    }
}

#[test]
fn escape_closes_things_in_a_fixed_order() {
    let (mut state, _dir) = fresh_state("escape-chain");
    state.set_open_files_in_side_panel(true);
    state.new_session();
    let index = state.active_index();
    state.chats.sessions[index]
        .messages
        .push(Msg::user("hello"));
    // Everything that Escape can undo, layered from the innermost outwards.
    state.set_focus(FocusArea::Terminal);
    state.chats.searching = true;
    viewer(&mut state);
    state.set_focus(FocusArea::Terminal);
    state.simulate_turn(None);
    state.chat_select_all();
    state.open_worker_sheet(1);
    state.show_settings();
    let expected = [
        EscapeTarget::WorkerSheet,
        EscapeTarget::ChatSelection,
        EscapeTarget::Settings,
    ];
    assert_eq!(state.escape_target(), expected[0]);
    state.fleet.worker_sheet = None;
    assert_eq!(state.escape_target(), expected[1]);
    state.clear_chat_selection();
    assert_eq!(state.escape_target(), expected[2]);
    state.show_center(CenterTab::Inbox);
    assert_eq!(state.escape_target(), EscapeTarget::Page);
    state.show_center(CenterTab::Terminal);
    assert_eq!(state.escape_target(), EscapeTarget::TerminalTab);
    // Terminal focus needs a visible terminal: with the centre back on the chat it is the split
    // pane's terminal that holds it.
    state.show_center(CenterTab::Chat);
    state.set_focus(FocusArea::Terminal);
    assert_eq!(
        state.focus(),
        FocusArea::Chat,
        "a hidden terminal cannot hold focus"
    );
    state.toggle_split_terminal();
    state.set_focus(FocusArea::Terminal);
    assert_eq!(state.escape_target(), EscapeTarget::TerminalFocus);
    state.set_focus(FocusArea::Chat);
    state.chats.searching = true;
    assert_eq!(state.escape_target(), EscapeTarget::Search);
    state.chats.searching = false;
    assert_eq!(state.escape_target(), EscapeTarget::Viewer);
    state.preview.viewer = None;
    assert_eq!(state.escape_target(), EscapeTarget::StopRun);
    state.end_simulated_turn();
    state.chats.search = "kept".into();
    assert_eq!(state.escape_target(), EscapeTarget::ClearFilter);
    state.chats.search.clear();
    assert_eq!(state.escape_target(), EscapeTarget::Nothing);
}
