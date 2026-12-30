//! What is drawn on top owns the keyboard: menus do not open behind a dialog, the keys meant
//! for a menu never confirm one, and an open menu takes keys before any dialog.

use std::cell::Cell;
use std::rc::Rc;

use lumen_input::KeyInput;

use super::support::*;
use crate::*;
use lumen_git::scm::ScmArea;

fn keyboard_menu(state: &mut State, key: &str) {
    state.handle_keyboard_context(40.0, 40.0, Some(key.to_owned()), false);
}

/// The reported sequence: move to the destructive button, ask for a menu, step down, confirm.
fn right_menu_down_enter(state: &mut State, key: &str) {
    state.handle_key(KeyInput::Right);
    state.handle_context(40.0, 40.0, Some(key.to_owned()));
    keyboard_menu(state, key);
    state.handle_key(KeyInput::Down);
    state.handle_key(KeyInput::Enter);
}

fn trust_state(tag: &str) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    let lumen = state.ws.cwd.join(".lumen");
    std::fs::create_dir_all(&lumen).expect("folder");
    std::fs::write(
        lumen.join("hooks.json"),
        r#"{"on_turn_complete":["echo hi"]}"#,
    )
    .expect("hooks");
    state.open_trust_workspace_dialog();
    assert!(state.trust_dialog_open());
    (state, dir)
}

#[test]
fn menu_keys_over_the_trust_dialog_never_trust_the_workspace() {
    let (mut state, _dir) = trust_state("modal-input-trust");
    right_menu_down_enter(&mut state, "trust.accept");
    assert!(state.input().context_menu.is_none());
    assert!(
        lumen_workspace::hooks::pending_trust(&state.host.data_dir, &state.ws.cwd).is_some(),
        "the workspace was trusted"
    );
}

#[test]
fn menu_keys_over_the_delete_dialog_never_delete_the_session() {
    let (mut state, _dir) = fresh_state("modal-input-delete");
    state.new_session();
    state.new_session();
    let sessions = state.chats.sessions.len();
    state.open_confirm_delete_session(state.active_index());
    right_menu_down_enter(&mut state, "confirm.accept");
    assert!(state.input().context_menu.is_none());
    assert_eq!(
        state.chats.sessions.len(),
        sessions,
        "the session was deleted"
    );
}

/// A dialog by name, and how to put it on screen.
type Dialog = (&'static str, fn(&mut State));

/// Every kind of dialog this crate can put on screen without a live process.
fn dialogs() -> Vec<Dialog> {
    vec![
        ("delete session", |s| {
            s.new_session();
            s.open_confirm_delete_session(s.active_index());
        }),
        ("agent hooks consent", |s| s.agent_status_toggle_hooks(true)),
        ("discard changes", |s| {
            s.scm_request_discard(ScmArea::Changes, "a.txt");
        }),
        ("delete automation", |s| {
            s.pages.automations.delete_target = Some("nightly".to_owned());
        }),
        ("shortcuts sheet", State::open_shortcuts_sheet),
        ("onboarding", State::open_onboarding),
        ("quick open", |s| s.set_picker(PickerKind::Quick)),
    ]
}

#[test]
fn no_menu_opens_behind_a_dialog() {
    for (name, open) in dialogs() {
        let (mut state, _dir) = fresh_state("modal-input-any");
        open(&mut state);
        assert!(state.dialog_open(), "{name}: dialog is up");
        state.handle_context(40.0, 40.0, Some("session.0".into()));
        assert!(state.input().context_menu.is_none(), "{name}: right click");
        keyboard_menu(&mut state, "session.0");
        assert!(state.input().context_menu.is_none(), "{name}: Shift+F10");
        state.handle_keyboard_context(40.0, 40.0, None, false);
        assert!(state.input().context_menu.is_none(), "{name}: app menu");
    }
}

#[test]
fn an_open_menu_takes_enter_before_any_dialog() {
    for (name, open) in dialogs() {
        let (mut state, _dir) = fresh_state("modal-input-top");
        open(&mut state);
        let sessions = state.chats.sessions.len();
        // A menu that was open when the dialog arrived is drawn over it.
        state.frame.context_menu = Some(ContextMenuState {
            x: 40.0,
            y: 40.0,
            key: None,
        });
        assert!(state.wants_text_input(), "{name}: Enter goes to the app");
        state.handle_key(KeyInput::Enter);
        assert!(state.dialog_open(), "{name}: the dialog was answered");
        assert_eq!(state.chats.sessions.len(), sessions, "{name}");
        assert!(!state.agent_status_hooks_consented(), "{name}");
        state.handle_key(KeyInput::Escape);
        assert!(state.input().context_menu.is_none(), "{name}: Escape");
        assert!(state.dialog_open(), "{name}: Escape closed only the menu");
    }
}

#[test]
fn a_confirmation_outside_the_product_dialogs_keeps_every_key() {
    let (mut state, _dir) = fresh_state("modal-input-side");
    state.scm_request_discard(ScmArea::Changes, "a.txt");
    assert!(state.modal_open());
    assert!(
        !state.wants_text_input(),
        "Enter presses the focused button"
    );
    state.handle_key(KeyInput::Text("x".into()));
    state.handle_key(KeyInput::Enter);
    assert!(state.composer.draft.is_empty(), "typed behind the dialog");
    assert!(state.scm.confirm.is_some());
    state.handle_key(KeyInput::Escape);
    assert!(state.scm.confirm.is_none());
}

#[test]
fn a_dialog_field_has_its_own_edit_menu() {
    let (mut state, _dir) = fresh_state("modal-input-field");
    state.new_session();
    state.open_confirm_rename_session(state.active_index());
    state.handle_keyboard_context(40.0, 40.0, Some("confirm.input".into()), true);
    let menu = state.input().context_menu.expect("edit menu");
    let rows = state.context_menu_entries(menu.key.as_deref().unwrap_or(""));
    let labels: Vec<&str> = rows.iter().map(|row| row.label.as_str()).collect();
    assert_eq!(labels, ["Cut", "Copy", "Paste", "Select All"]);
}

#[test]
fn a_text_field_gets_edit_rows_and_other_controls_get_no_app_menu() {
    let (mut state, _dir) = fresh_state("modal-input-text");
    state.handle_keyboard_context(40.0, 40.0, Some("skills.search".into()), true);
    let menu = state.input().context_menu.expect("edit menu");
    let rows = state.context_menu_entries(menu.key.as_deref().unwrap_or(""));
    assert!(rows.iter().any(|row| row.label == "Paste"));
    assert!(rows.iter().all(|row| row.label != "New session"));
    let paste = rows
        .iter()
        .find(|row| row.label == "Paste")
        .map(|row| row.action.clone())
        .expect("paste");
    state.run_menu_action(paste);
    assert_eq!(state.take_queued_key(), Some(KeyInput::Paste));
    assert_eq!(state.take_queued_key(), None);

    keyboard_menu(&mut state, "approval.deny");
    assert!(state.input().context_menu.is_none());
}

#[test]
fn a_missing_transcription_endpoint_names_the_pane_that_has_the_field() {
    use lumen_i18n::{Arg, Language, text, text_args};
    for lang in Language::ALL {
        let said = text_args(
            lang,
            "err.provider.transcribe_unsupported",
            &[("provider", Arg::Str("gemini"))],
        );
        let pane = text(lang, "ui_polish.pane.voice_title");
        assert!(said.contains(&pane), "{}: {said} / {pane}", lang.code());
    }
}

#[test]
fn open_as_an_action_reads_as_a_verb() {
    use lumen_i18n::{Language, text};
    for (lang, verb) in [
        (Language::Ru, "Открыть"),
        (Language::Es, "Abrir"),
        (Language::Fr, "Ouvrir"),
        (Language::Pt, "Abrir"),
        (Language::Tr, "Aç"),
        (Language::Ja, "開く"),
        (Language::ZhHant, "開啟"),
    ] {
        for id in [
            "board.open",
            "history.open",
            "skills.open",
            "settings.open",
            "toast.open",
        ] {
            assert_eq!(text(lang, id), verb, "{id}");
        }
    }
}

struct Pasted(Rc<Cell<usize>>);

impl Clipboard for Pasted {
    fn set_text(&self, _text: &str) -> bool {
        true
    }

    fn text(&self) -> Option<String> {
        self.0.set(self.0.get() + 1);
        Some("echo pasted".to_owned())
    }
}

#[test]
fn the_menu_key_on_the_terminal_opens_its_menu_and_pastes_nothing() {
    let (mut state, _dir) = fresh_state("modal-input-terminal");
    let reads = Rc::new(Cell::new(0));
    state.set_clipboard_backend(Box::new(Pasted(Rc::clone(&reads))));
    state.set_terminal_right_click_paste(true);
    state.report_terminal_grid(Some(TerminalGrid {
        x: 0.0,
        y: 0.0,
        cell_w: 8.0,
        row_h: 16.0,
        rows: 24,
        cols: 80,
        track: None,
    }));
    state.handle_keyboard_context(40.0, 40.0, Some("terminal.screen".into()), true);
    assert_eq!(reads.get(), 0, "the Menu key read the clipboard to paste");
    assert!(state.input().context_menu.is_some());
}
