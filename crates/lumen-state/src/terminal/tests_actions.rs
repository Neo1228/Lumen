//! The terminal's context menu, clear / reset, rename, dropped files, find options and the
//! directory label, driven through `State` against real shells on a PTY.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use lumen_input::KeyInput;

use super::tests::{CMD, Harness, PROBE, at, fresh_dir};
use super::{TerminalAction, tests::NO_MODS};
use crate::clipboard::Clipboard;
use crate::menus::MenuAction;
use crate::util::tilde_display;

/// A clipboard that holds text a test put there and records what the app writes.
#[derive(Clone, Default)]
struct Board(Rc<RefCell<Option<String>>>);

impl Clipboard for Board {
    fn set_text(&self, text: &str) -> bool {
        *self.0.borrow_mut() = Some(text.to_owned());
        true
    }

    fn text(&self) -> Option<String> {
        self.0.borrow().clone()
    }
}

fn labels(h: &Harness) -> Vec<String> {
    h.state
        .context_menu_entries("terminal.body")
        .into_iter()
        .map(|entry| entry.label)
        .collect()
}

fn enabled(h: &Harness, label: &str) -> bool {
    h.state
        .context_menu_entries("terminal.body")
        .into_iter()
        .find(|entry| entry.label == label)
        .is_some_and(|entry| entry.enabled)
}

fn run_row(h: &mut Harness, label: &str) {
    let Some(entry) = h
        .state
        .context_menu_entries("terminal.body")
        .into_iter()
        .find(|entry| entry.label == label)
    else {
        panic!("no menu row {label}: {:?}", labels(h));
    };
    assert!(entry.enabled, "{label} is enabled");
    h.state.run_menu_action(entry.action);
}

#[test]
fn the_context_menu_follows_the_selection_and_the_link_under_the_pointer() {
    let mut h = Harness::run("echo see https://docs.test/page now; sleep 60");
    h.wait_text("now");
    let board = Board::default();
    h.state.set_clipboard_backend(Box::new(board.clone()));
    // Away from any link: copy, select all, paste, clear screen, reset; Copy disabled until something is selected.
    let (x, y) = at(8, 2);
    h.state.handle_context(x, y, Some("terminal.body".into()));
    assert_eq!(
        labels(&h),
        [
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
        ]
    );
    assert!(!enabled(&h, "Copy"));
    h.state.close_context_menu();
    // On the URL (row 0, "see https://..." starts at column 4): link rows appear.
    let row = h
        .lines()
        .iter()
        .position(|line| line.contains("https://docs.test/page"))
        .expect("the url is on screen");
    let row = u16::try_from(row).unwrap_or(0);
    let (x, y) = at(row, 10);
    h.state.handle_context(x, y, Some("terminal.body".into()));
    assert!(labels(&h).contains(&"Open link".to_owned()));
    run_row(&mut h, "Copy link");
    assert_eq!(
        board.0.borrow().as_deref(),
        Some("https://docs.test/page"),
        "Copy link puts the target on the clipboard"
    );
    // Select All makes Copy available; it copies the selection.
    h.state.handle_context(x, y, Some("terminal.body".into()));
    run_row(&mut h, "Select All");
    h.state.handle_context(x, y, Some("terminal.body".into()));
    assert!(enabled(&h, "Copy"));
    run_row(&mut h, "Copy");
    assert!(
        board
            .0
            .borrow()
            .as_deref()
            .is_some_and(|text| text.contains("see https://docs.test/page now"))
    );
    // The same menu opens from a dock pane's copy of the body.
    assert_eq!(
        h.state.context_menu_entries("dock.2.terminal.body").len(),
        labels(&h).len()
    );
}

#[test]
fn the_paste_row_pastes_the_clipboard_bracketed_for_programs_that_ask() {
    let mut h = Harness::run(PROBE);
    h.wait_text("PROBE");
    let board = Board::default();
    board.set_text("echo hi\nsecond");
    h.state.set_clipboard_backend(Box::new(board));
    let (x, y) = at(3, 3);
    h.state.handle_context(x, y, Some("terminal.body".into()));
    run_row(&mut h, "Paste");
    assert!(
        h.state
            .terminal_view()
            .is_some_and(|view| view.paste.is_some()),
        "a multi-line clipboard paste waits for confirmation"
    );
    h.state.handle_key(KeyInput::Enter);
    // `cat -v` shows the bracketed-paste markers (the probe switched mode 2004 on).
    h.wait_text("^[[200~echo hi");
    h.wait_text("second^[[201~");
}

#[test]
fn clear_screen_erases_history_and_the_row_and_slash_command_agree() {
    let mut h = Harness::run(super::tests::HISTORY);
    h.wait_text("ENDMARK");
    assert!(
        h.state
            .term
            .session
            .as_ref()
            .is_some_and(|s| s.history_len() > 0)
    );
    run_row(&mut h, "Clear screen");
    let session = h.state.term.session.as_ref().expect("live");
    assert_eq!(session.history_len(), 0, "the scrollback is gone");
    assert!(!h.screen().contains("line5"), "{}", h.screen());
    assert_eq!(h.state.status, "Terminal cleared");
    // Cmd+Shift+K clears too on macOS (Cmd+K stays the command palette).
    if cfg!(target_os = "macos") {
        h.state.terminal_send(b"");
        assert!(h.state.handle_chord(lumen_input::Chord {
            key: lumen_input::ChordKey::Char('k'),
            mods: lumen_input::ChordMods {
                shift: true,
                alt: false,
                cmd: true,
            },
        }));
    }
    h.state.handle_command("/terminal clear");
    assert_eq!(h.state.status, "Terminal cleared");
}

#[test]
fn reset_terminal_switches_off_modes_a_crashed_program_left_on() {
    let mut h = Harness::run(PROBE);
    h.wait_text("PROBE");
    assert!(
        h.state
            .term
            .session
            .as_ref()
            .is_some_and(|s| s.modes().reports_mouse() && s.modes().bracketed_paste),
        "the probe turned the modes on"
    );
    run_row(&mut h, "Reset terminal");
    let modes = h.state.term.session.as_ref().expect("live").modes();
    assert!(!modes.reports_mouse());
    assert!(!modes.bracketed_paste);
    assert!(!modes.focus_events);
    assert_eq!(h.state.status, "Terminal input modes reset");
    // Plain clicks select again instead of reporting to the program.
    h.click(1, 1, 1, NO_MODS);
    assert!(h.state.terminal_dragging());
}

#[test]
fn rename_names_the_tab_the_toolbar_and_the_menu_prefill_and_empty_restores() {
    let mut h = Harness::run("sleep 60");
    assert_eq!(h.state.terminal_tab_label(), "Terminal");
    h.state.handle_command("/terminal rename   build server  ");
    assert_eq!(h.state.terminal_tab_label(), "build server");
    assert_eq!(
        h.state
            .terminal_view()
            .and_then(|view| view.title)
            .as_deref(),
        Some("build server")
    );
    assert_eq!(h.state.status, "Terminal renamed to build server");
    // The menu row opens the inline rename field with the current name selected.
    h.state.run_terminal_action(TerminalAction::SetTitle);
    assert!(h.state.draft.is_empty(), "rename stays inline");
    assert_eq!(
        h.state
            .terminal_view()
            .and_then(|view| view.rename)
            .map(|rename| rename.text),
        Some("build server".to_owned())
    );
    // The name is selected, so typing replaces it.
    h.state.handle_key(KeyInput::Text("api".into()));
    h.state.handle_key(KeyInput::Enter);
    assert_eq!(h.state.terminal_tab_label(), "api");
    assert!(
        h.state
            .terminal_view()
            .is_some_and(|view| view.rename.is_none())
    );
    h.state.terminal_set_title("build server");
    // Long names are cut, control characters dropped, empty restores the default.
    h.state.terminal_set_title(&"x\u{7}".repeat(80));
    assert_eq!(h.state.terminal_tab_label().chars().count(), 40);
    h.state.handle_command("/terminal rename");
    assert_eq!(h.state.terminal_tab_label(), "Terminal");
    h.state.handle_command("/terminal bogus");
    assert!(h.state.status.contains("Usage: /terminal"));
}

#[test]
fn a_dropped_file_is_typed_quoted_at_the_prompt_and_only_while_the_terminal_has_the_keyboard() {
    let mut h = Harness::run(PROBE);
    h.wait_text("PROBE");
    h.state.attach_dropped_path(Path::new("/tmp/my file's.txt"));
    h.wait_text("'/tmp/my file'\\''s.txt'");
    assert!(h.state.draft.is_empty(), "the composer got nothing");
    // With the chat focused the file attaches to the composer as before.
    h.state.set_focus(crate::types::FocusArea::Chat);
    h.state.select_center_chat();
    h.state.attach_dropped_path(Path::new("/tmp/plain.txt"));
    assert!(h.state.draft.contains("plain.txt"), "{}", h.state.draft);
}

#[test]
fn find_can_match_case_and_read_regular_expressions_and_says_when_a_pattern_is_bad() {
    let mut h = Harness::run("echo Foo foo FOO fOo; echo ERR-12 err-345; sleep 60");
    h.wait_text("err-345");
    h.state.terminal_search_open();
    for ch in "foo".chars() {
        h.state.handle_key(KeyInput::Text(ch.to_string()));
    }
    let summary = |h: &Harness| {
        h.state
            .terminal_view()
            .and_then(|v| v.search)
            .map(|b| b.summary)
    };
    let all = summary(&h).expect("bar");
    assert!(all.ends_with("of 4"), "{all}");
    h.state.terminal_search_toggle_case();
    let bar = h.state.terminal_view().and_then(|v| v.search).expect("bar");
    assert!(bar.case_sensitive && !bar.regex);
    assert!(
        bar.summary.ends_with("of 1"),
        "only the lower-case foo: {} / {}",
        bar.summary,
        h.screen()
    );
    // Regular expression mode: `err-\d+` finds both spellings only while case is off.
    h.state.terminal_search_toggle_case();
    h.state.terminal_search_toggle_regex();
    for _ in 0..3 {
        h.state.handle_key(KeyInput::Backspace);
    }
    for ch in r"err-\d+".chars() {
        h.state.handle_key(KeyInput::Text(ch.to_string()));
    }
    let bar = h.state.terminal_view().and_then(|v| v.search).expect("bar");
    assert!(bar.regex);
    assert!(bar.summary.ends_with("of 2"), "{}", bar.summary);
    // A pattern that does not compile.
    h.state.handle_key(KeyInput::Text("(".into()));
    let bar = h.state.terminal_view().and_then(|v| v.search).expect("bar");
    assert_eq!(bar.summary, "Invalid pattern");
    // Escape closes the bar.
    h.state.handle_key(KeyInput::Escape);
    assert_eq!(h.state.terminal_search_query(), None);
    let _ = CMD;
}

#[test]
fn the_directory_label_follows_the_shell_and_a_reported_directory_wins() {
    let dir = fresh_dir();
    let real = std::fs::canonicalize(&dir.0).unwrap_or_else(|_| dir.0.clone());
    let mut h = Harness::run(&format!(
        "cd '{}' && echo ARRIVED; sleep 60",
        real.display()
    ));
    // A prompt after the `cd` is the output that makes the lookup run again.
    h.wait_text("ARRIVED");
    let expected = tilde_display(&real, crate::util::home_dir().as_deref());
    h.wait("the directory lookup", |h| {
        h.state.terminal_cwd_label().as_deref() == Some(expected.as_str())
    });
    assert_eq!(
        h.state.terminal_view().and_then(|view| view.cwd).as_deref(),
        Some(expected.as_str())
    );
    let mut reported = Harness::run(
        "printf '\\033]7;file://anyhost/opt/reported%%20dir\\007'; echo REPORTED; sleep 60",
    );
    reported.wait_text("REPORTED");
    reported.wait("the OSC 7 report", |h| {
        h.state.terminal_cwd_label().as_deref() == Some("/opt/reported dir")
    });
    reported.state.handle_command("/terminal cwd");
    assert_eq!(
        reported.state.status,
        "Terminal directory: /opt/reported dir"
    );
}

#[test]
fn menu_actions_are_data_and_compare() {
    assert_eq!(
        MenuAction::Terminal(TerminalAction::Clear),
        MenuAction::Terminal(TerminalAction::Clear)
    );
}

#[test]
fn copy_on_select_copies_on_release_when_enabled() {
    let mut h = Harness::run("echo alpha beta; sleep 60");
    h.wait_text("alpha beta");
    let row = h
        .lines()
        .iter()
        .position(|line| line.starts_with("alpha beta"))
        .and_then(|row| u16::try_from(row).ok())
        .expect("output row");
    let before = h.clipboard.0.borrow().len();
    h.click(row, 0, 3, NO_MODS);
    h.release(row, 0);
    assert_eq!(
        h.clipboard.0.borrow().len(),
        before,
        "off by default: release alone copies nothing"
    );
    h.state.set_terminal_copy_on_select(true);
    h.click(row, 0, 3, NO_MODS);
    h.release(row, 0);
    let copied = h.clipboard.0.borrow().last().cloned().unwrap_or_default();
    assert!(copied.contains("alpha beta"), "{copied:?}");
}

#[test]
fn osc133_marks_enable_prompt_navigation_and_copy_last_command_output() {
    let script = "printf '\\033]133;A\\007$ \\033]133;B\\007echo hi\\n'; \
        printf '\\033]133;C\\007'; i=1; while [ $i -le 20 ]; do echo line$i; i=$((i+1)); done; \
        printf '\\033]133;D;0\\007'; printf '\\033]133;A\\007$ \\033]133;B\\007'; \
        sh -c 'echo hello; echo world; exit 3'; \
        printf '\\033]133;D;3\\007'; sleep 60";
    let mut h = Harness::run(script);
    h.wait("the marks and the command output", |h| {
        h.state
            .term
            .session
            .as_ref()
            .is_some_and(|s| s.commands().len() == 2 && h.screen().contains("hello"))
    });
    // Exit badges reach the view snapshot.
    let view = h.state.terminal_view().expect("view");
    assert!(
        view.snapshot
            .exit_badges
            .iter()
            .any(|badge| badge.exit == 3 && badge.failed),
        "badges: {:?}",
        view.snapshot.exit_badges
    );
    // Context menu action copies the newest finished command output.
    let board = Board::default();
    h.state.set_clipboard_backend(Box::new(board.clone()));
    let (x, y) = at(3, 3);
    h.state.handle_context(x, y, Some("terminal.body".into()));
    assert!(enabled(&h, "Copy last command output"));
    run_row(&mut h, "Copy last command output");
    let copied = board.0.borrow().clone().unwrap_or_default();
    assert!(
        copied.contains("hello") && copied.contains("world"),
        "{copied:?}"
    );
    assert!(!copied.contains("line20"), "{copied:?}");
    // Cmd+Up jumps to the previous prompt mark in the history; Cmd+Down returns.
    let before = h.state.term.session.as_ref().expect("live").view_offset();
    assert!(h.state.handle_chord(lumen_input::Chord {
        key: lumen_input::ChordKey::Up,
        mods: CMD,
    }));
    let after = h.state.term.session.as_ref().expect("live").view_offset();
    assert!(
        after > before,
        "previous prompt scrolls back: {after} vs {before}"
    );
    assert!(h.state.handle_chord(lumen_input::Chord {
        key: lumen_input::ChordKey::Down,
        mods: CMD,
    }));
    let back = h.state.term.session.as_ref().expect("live").view_offset();
    assert!(back < after || back == 0);
}

#[test]
fn a_printed_file_line_path_opens_the_viewer_at_that_line() {
    let mut h = Harness::run("printf 'crates/app.rs:12:4: error here\\n'; sleep 60");
    h.wait("the path output", |h| {
        h.screen().contains("crates/app.rs:12:4")
    });
    let row = h
        .lines()
        .iter()
        .position(|line| line.contains("crates/app.rs:12:4"))
        .and_then(|row| u16::try_from(row).ok())
        .expect("path row");
    h.click(row, 3, 1, CMD);
    assert!(
        h.state.status.contains("Opening") || h.state.viewer.is_some(),
        "status: {}",
        h.state.status
    );
}
