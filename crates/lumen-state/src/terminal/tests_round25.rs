//! State tests for find across terminal tabs, the command history picker, multi-line paste
//! confirmation, bell flash + notification, broadcast input, split ratio drag persistence and
//! terminal typography preferences.

use std::time::{Duration, Instant};

use lumen_input::{Chord, ChordKey, ChordMods, KeyInput, RawChord};
use lumen_terminal::terminal::{Highlight, TerminalSession};

use super::TerminalState;
use super::tests::{CMD, Harness, PROBE, fresh_dir};
use super::view::TerminalGrid;
use crate::{NotifyEvent, State, TerminalFontFamily};

fn open_history(state: &mut State) -> bool {
    if cfg!(target_os = "macos") {
        state.handle_chord(Chord {
            key: ChordKey::Char('r'),
            mods: CMD,
        })
    } else {
        state.handle_raw_chord(RawChord {
            key: ChordKey::Char('r'),
            mods: ChordMods {
                shift: true,
                alt: false,
                cmd: false,
            },
            ctrl: true,
        })
    }
}

/// The marks + read loop script: two finished commands, then a prompt waiting on stdin.
const HISTORY_SCRIPT: &str = "\
stty -echo;
printf '\\033]133;A\\007P> \\033]133;B\\007echo old1\\n';
printf '\\033]133;C\\007old1\\n\\033]133;D;0\\007';
printf '\\033]133;A\\007P> \\033]133;B\\007echo old2\\n';
printf '\\033]133;C\\007old2\\n\\033]133;D;0\\007';
printf '\\033]133;A\\007P> \\033]133;B\\007';
echo READY;
read line;
echo RAN:$line;
sleep 60";

#[test]
fn find_all_tabs_searches_inactive_tabs_and_switches_to_their_hits() {
    let mut h = Harness::run("echo ACTIVE_TOKEN; sleep 60");
    h.wait_text("ACTIVE_TOKEN");
    h.state.set_terminal_shell("/bin/sh");
    assert!(h.state.terminal_new_tab(), "a second shell starts");
    assert!(h.state.terminal_active_tab() == 1);
    let state = &mut h.state;
    // Wait for the interactive shell's prompt, then run a command unique to this tab.
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        state.poll_terminal_session();
        let ready = state
            .terminal_screen()
            .is_some_and(|(lines, ..)| lines.iter().any(|line| !line.trim().is_empty()));
        if ready || Instant::now() >= end {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    state.terminal_send(b"echo STASHED_TOKEN\r");
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        state.poll_terminal_session();
        if state
            .terminal_screen()
            .is_some_and(|(lines, ..)| lines.join("\n").contains("STASHED_TOKEN"))
        {
            break;
        }
        assert!(Instant::now() < end, "second tab output timed out");
        std::thread::sleep(Duration::from_millis(5));
    }
    // Back to the first tab; it does not contain the second tab's token.
    state.terminal_select_tab(0);
    assert_eq!(state.terminal_active_tab(), 0);
    assert!(
        !state
            .terminal_screen()
            .is_some_and(|(lines, ..)| lines.join("\n").contains("STASHED_TOKEN"))
    );
    state.terminal_search_open();
    assert!(!state.terminal_search_all_tabs());
    state.terminal_search_toggle_all_tabs();
    assert!(state.terminal_search_all_tabs());
    for ch in "STASHED_TOKEN".chars() {
        state.handle_key(KeyInput::Text(ch.to_string()));
    }
    // The query only exists in the other tab: the search switches there and reports both rows.
    assert_eq!(
        state.terminal_active_tab(),
        1,
        "search switched to the hit tab"
    );
    let bar = state
        .terminal_view()
        .and_then(|view| view.search)
        .expect("search bar");
    assert!(bar.all_tabs);
    assert!(bar.summary.contains(" of "), "{}", bar.summary);
    assert!(
        bar.summary.ends_with("of 2"),
        "the echoed command and its output are two hits: {}",
        bar.summary
    );
    // Stepping keeps the search open across the tab boundary and wraps.
    state.handle_key(KeyInput::Enter);
    let after_enter = state
        .terminal_view()
        .and_then(|view| view.search)
        .expect("still open")
        .summary;
    assert!(after_enter.starts_with("2 of 2"), "{after_enter}");
    state.handle_key(KeyInput::Text("n".into()));
    let bar = state
        .terminal_view()
        .and_then(|view| view.search)
        .expect("still open");
    assert!(bar.summary.starts_with("1 of 2"), "{}", bar.summary);
    // Escape closes as usual.
    state.handle_key(KeyInput::Escape);
    assert_eq!(state.terminal_search_query(), None);
    // Restrict back to one tab: the first tab has no hit.
    state.terminal_select_tab(0);
    state.terminal_search_open();
    for ch in "STASHED_TOKEN".chars() {
        state.handle_key(KeyInput::Text(ch.to_string()));
    }
    let bar = state
        .terminal_view()
        .and_then(|view| view.search)
        .expect("search bar");
    assert_eq!(bar.summary, "No matches");
}

#[test]
fn command_history_picker_lists_finished_commands_and_runs_the_selection() {
    let mut h = Harness::run(HISTORY_SCRIPT);
    h.wait_text("READY");
    assert!(open_history(&mut h.state));
    let picker = h
        .state
        .terminal_view()
        .and_then(|view| view.history)
        .expect("history picker");
    assert_eq!(picker.total, 2);
    assert_eq!(
        picker.rows,
        vec!["echo old2".to_owned(), "echo old1".to_owned()]
    );
    assert_eq!(picker.selected, 0);
    // Down selects the older command; typing filters by substring.
    h.state.handle_key(KeyInput::Down);
    let picker = h
        .state
        .terminal_view()
        .and_then(|v| v.history)
        .expect("open");
    assert_eq!(picker.selected, 1);
    for ch in "old1".chars() {
        h.state.handle_key(KeyInput::Text(ch.to_string()));
    }
    let picker = h
        .state
        .terminal_view()
        .and_then(|v| v.history)
        .expect("open");
    assert_eq!(picker.rows, vec!["echo old1".to_owned()]);
    assert_eq!(picker.total, 1);
    h.state.handle_key(KeyInput::Enter);
    assert!(h.state.terminal_view().is_some_and(|v| v.history.is_none()));
    h.wait_text("RAN:echo old1");
    // The picker also opens from Escape and closes without running anything.
    assert!(open_history(&mut h.state));
    h.state.handle_key(KeyInput::Text("old".into()));
    h.state.handle_key(KeyInput::Escape);
    assert!(h.state.terminal_view().is_some_and(|v| v.history.is_none()));
    // No finished commands in a plain session says so instead of opening an empty picker.
    let mut plain = Harness::run("echo NO_MARKS; sleep 60");
    plain.wait_text("NO_MARKS");
    assert!(open_history(&mut plain.state));
    let picker = plain
        .state
        .terminal_view()
        .and_then(|v| v.history)
        .expect("picker opens with its empty-state message");
    assert_eq!(picker.total, 0);
    assert!(picker.rows.is_empty());
}

#[test]
fn multi_line_paste_prompt_cancels_and_confirms_while_single_line_goes_through() {
    let mut h = Harness::run(PROBE);
    h.wait_text("PROBE");
    h.wait("bracketed paste mode", |h| {
        h.state
            .term
            .session
            .as_ref()
            .is_some_and(|s| s.modes().bracketed_paste)
    });
    // Single-line paste never prompts.
    h.state.handle_key(KeyInput::Text("single".into()));
    assert!(
        h.state
            .terminal_view()
            .is_some_and(|view| view.paste.is_none()),
        "single-line paste goes straight through"
    );
    h.wait_text("^[[200~single^[[201~");
    // Multi-line paste waits; ordinary keys do not reach the shell while it waits.
    h.state.handle_key(KeyInput::Text("one\ntwo\nthree".into()));
    let prompt = h
        .state
        .terminal_view()
        .and_then(|view| view.paste)
        .expect("paste prompt");
    assert_eq!(prompt.lines, 3);
    assert!(
        prompt.preview.contains("one\ntwo\nthree"),
        "{:?}",
        prompt.preview
    );
    h.state.handle_key(KeyInput::Text("LEAK".into()));
    assert!(
        !h.screen().contains("LEAK"),
        "keys are held during the prompt"
    );
    h.state.handle_key(KeyInput::Escape);
    assert!(
        h.state
            .terminal_view()
            .is_some_and(|view| view.paste.is_none()),
        "Escape cancels"
    );
    assert!(!h.screen().contains("one"), "cancelled paste sent nothing");
    // A second request is confirmed with Enter and reaches the program bracketed.
    h.state.handle_key(KeyInput::Text("one\ntwo".into()));
    h.state.handle_key(KeyInput::Enter);
    h.wait_text("^[[200~one");
    h.wait_text("two^[[201~");
    // An empty clipboard asks the image reader (a stub that finds nothing) and reports it.
    h.state
        .set_clipboard_image_program(Some(crate::clipboard_image::PasteProgram {
            program: "/bin/sh".to_string(),
            args: vec!["-c".to_string(), "exit 0".to_string()],
            captures_stdout: false,
            env: Vec::new(),
        }));
    h.state.terminal_paste_clipboard();
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.state.clipboard_image_pending() && Instant::now() < deadline {
        h.state.tick();
        std::thread::sleep(Duration::from_millis(4));
    }
    assert!(
        h.state.status.text().contains("no image"),
        "{}",
        h.state.status.text()
    );
}

#[test]
fn bell_flashes_the_pane_and_notifies_only_when_unfocused() {
    let mut h = Harness::run("echo BELL_READY; read go; printf '\\007'; sleep 60");
    h.wait_text("BELL_READY");
    h.state.set_window_focused(false);
    h.state.terminal_send(b"go\n");
    h.wait("the bell flash", |h| {
        h.state.terminal_view().is_some_and(|view| view.bell_flash)
    });
    let view = h.state.terminal_view().expect("live");
    assert!(view.bell_flash, "the pane flashes for a bell");
    assert!(
        h.state
            .inbox
            .first()
            .is_some_and(|entry| entry.kind == "bell" && entry.title == "Terminal bell"),
        "bell inbox entry: {:?}",
        h.state.inbox.first()
    );
    assert!(
        h.state
            .toasts()
            .iter()
            .any(|toast| toast.title == "Terminal bell"),
        "an in-app toast is raised too"
    );
    // The flash clears on its own.
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        h.state.poll_terminal_session();
        if h.state.terminal_view().is_some_and(|view| !view.bell_flash) {
            break;
        }
        assert!(Instant::now() < end, "bell flash stayed on");
        std::thread::sleep(Duration::from_millis(10));
    }
    // A focused, foreground bell flashes but raises no inbox entry.
    let mut focused = Harness::run("echo FOCUS_READY; read go; printf '\\007'; sleep 60");
    focused.wait_text("FOCUS_READY");
    focused.state.terminal_send(b"go\n");
    focused.wait("the focused bell flash", |h| {
        h.state.terminal_view().is_some_and(|view| view.bell_flash)
    });
    assert!(focused.state.inbox.is_empty(), "focused bell stays quiet");
}

#[test]
fn broadcast_input_reaches_selected_panes_and_stops_when_the_source_is_deselected() {
    let mut h = Harness::run("while IFS= read -r line; do echo \"A:$line\"; done");
    h.state.terminal_send(b"ping\n");
    h.wait_text("A:ping");
    let dir = fresh_dir();
    let second = TerminalSession::spawn_with_args(
        &dir.0,
        "/bin/sh",
        &["-c", "while IFS= read -r line; do echo \"B:$line\"; done"],
        12,
        50,
    )
    .expect("second shell");
    let pane = TerminalState {
        group: 9,
        session: Some(second),
        broadcast: true,
        ..Default::default()
    };
    h.state.term_panes.insert(9, pane);
    h.state.report_terminal_grid(Some(TerminalGrid {
        x: 100.0,
        y: 200.0,
        cell_w: 8.0,
        row_h: 19.0,
        rows: 12,
        cols: 50,
        track: None,
    }));
    h.state.terminal_toggle_broadcast();
    assert!(h.state.terminal_broadcast());
    // Type a command: the active pane and the selected second pane both receive it.
    h.state.handle_key(KeyInput::Text("both".into()));
    h.state.handle_key(KeyInput::Enter);
    h.wait_text("A:both");
    wait_for_session(9, &mut h.state, "B:both");
    // Deselecting the source pane stops fan-out even while the other pane stays selected.
    h.state.terminal_toggle_broadcast();
    assert!(!h.state.terminal_broadcast());
    h.state.handle_key(KeyInput::Text("only".into()));
    h.state.handle_key(KeyInput::Enter);
    h.wait_text("A:only");
    let lines = screen_snapshot(9, &mut h.state);
    assert!(lines.contains("B:both"), "{lines}");
    assert!(
        !lines.contains("B:only"),
        "deselected source stopped broadcast: {lines}"
    );
}

fn screen_snapshot(group: u32, state: &mut State) -> String {
    if let Some(session) = state
        .term_panes
        .get_mut(&group)
        .and_then(|pane| pane.session.as_mut())
    {
        session.poll();
        return session.lines().join("\n");
    }
    String::new()
}

fn wait_for_session(group: u32, state: &mut State, wanted: &str) {
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        let lines = screen_snapshot(group, state);
        if lines.contains(wanted) {
            return;
        }
        assert!(
            Instant::now() < end,
            "timed out waiting for {wanted} in pane {group}: {lines}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
#[cfg(unix)]
fn dragging_a_terminal_split_seam_persists_its_ratio() {
    let dir = fresh_dir();
    let mut state = State::new_with_data_dir(dir.0.clone());
    state.set_terminal_shell("/bin/sh");
    state.handle_resize(1400.0, 900.0);
    state.open_terminal();
    state.toggle_split_terminal();
    assert!(state.dock().is_split());
    let geometry = state.dock_geometry_abs();
    let seam = geometry
        .seams
        .first()
        .cloned()
        .expect("a seam between the terminal panes");
    let before = state.dock().split_ratio(seam.id).expect("split ratio");
    let (x, y) = (
        seam.rect.x + seam.rect.w / 2.0,
        seam.rect.y + seam.rect.h / 2.0,
    );
    state.handle_pointer_down(x, y, None);
    assert_eq!(
        state.input().drag_split,
        Some(seam.id),
        "press grabbed the seam"
    );
    assert!(state.handle_pointer_move(x + 110.0, y));
    state.handle_pointer_up(x + 110.0, y, None);
    let after = state.dock().split_ratio(seam.id).expect("split ratio");
    assert!(
        after > before + 0.05,
        "dragging right widens the first terminal pane: {before} -> {after}"
    );
    state.save();
    drop(state);
    let reloaded = State::new_with_data_dir(dir.0.clone());
    let restored = reloaded
        .dock()
        .split_ratio(seam.id)
        .expect("persisted split ratio");
    assert!(
        (restored - after).abs() < 0.001,
        "terminal split ratio persisted independently: {after} vs {restored}"
    );
    assert_eq!(reloaded.dock().leaf_groups().len(), 2);
    let _ = std::fs::remove_dir_all(&dir.0);
}

#[test]
fn terminal_font_family_and_line_height_preferences_drive_metrics_and_round_trip() {
    let dir = fresh_dir();
    let mut state = State::new_with_data_dir(dir.0.clone());
    let prefs = state.settings_ui.prefs();
    assert_eq!(prefs.terminal_font_family, TerminalFontFamily::Default);
    assert!(prefs.terminal_font_family().is_none());
    assert_eq!(
        prefs.terminal_row_height(),
        19.0,
        "the default row height is 19 px"
    );
    assert!(prefs.notifies(NotifyEvent::TerminalBell));
    state.set_terminal_font_family(TerminalFontFamily::Menlo);
    state.set_terminal_line_height(1.8);
    assert_eq!(
        state.settings_ui().prefs().terminal_font_family(),
        Some("Menlo")
    );
    assert_eq!(
        state.settings_ui().prefs().terminal_row_height(),
        22.5,
        "12.5 px * 1.8"
    );
    let (_, row_h) = state.terminal_metrics();
    assert_eq!(row_h, 22.5);
    state.set_terminal_font_size(18.0);
    assert_eq!(
        state.settings_ui().prefs().terminal_row_height(),
        32.4,
        "line height follows the font size"
    );
    // Clamping and non-finite input.
    state.set_terminal_line_height(f32::NAN);
    assert_eq!(
        state.settings_ui().prefs().terminal_line_height(),
        crate::TERMINAL_LINE_HEIGHT_DEFAULT
    );
    state.set_terminal_line_height(9.0);
    assert_eq!(
        state.settings_ui().prefs().terminal_line_height(),
        crate::TERMINAL_LINE_HEIGHT_MAX
    );
    state.set_notify_terminal_bell(false);
    assert!(
        !state
            .settings_ui()
            .prefs()
            .notifies(NotifyEvent::TerminalBell)
    );
    // The ids and labels are stable and unknown ids deserialize to the default face.
    assert_eq!(TerminalFontFamily::ALL.len(), 11);
    assert_eq!(
        TerminalFontFamily::from_id("jetbrains-mono"),
        Some(TerminalFontFamily::JetBrainsMono)
    );
    assert_eq!(
        serde_json::from_str::<TerminalFontFamily>("\"no-such-face\"").unwrap_or_default(),
        TerminalFontFamily::Default
    );
    let stored = std::fs::read_to_string(dir.0.join(lumen_core::paths::PREFERENCES_FILE))
        .unwrap_or_default();
    assert!(stored.contains("menlo"), "{stored}");
    assert!(stored.contains("terminal_line_height"), "{stored}");
    let _ = std::fs::remove_dir_all(&dir.0);
}

#[test]
fn search_highlights_and_counts_hits_across_history_and_the_live_screen() {
    let mut h = Harness::run(super::tests::HISTORY);
    h.wait_text("ENDMARK");
    h.state.terminal_search_open();
    for ch in "line9".chars() {
        h.state.handle_key(KeyInput::Text(ch.to_string()));
    }
    let bar = h.state.terminal_view().and_then(|v| v.search).expect("bar");
    assert!(bar.summary.ends_with("of 11"), "{}", bar.summary);
    let view = h.state.terminal_view().expect("live");
    let current = view
        .snapshot
        .cells
        .iter()
        .flat_map(|row| row.iter())
        .filter(|cell| cell.highlight == Highlight::Current)
        .count();
    assert_eq!(current, "line9".len());
    // A broader query with several hits on screen marks the non-current hits as found.
    h.state.handle_key(KeyInput::Escape);
    h.state.terminal_search_open();
    for ch in "line".chars() {
        h.state.handle_key(KeyInput::Text(ch.to_string()));
    }
    h.state.terminal_scroll(1000);
    let view = h.state.terminal_view().expect("live");
    let found = view
        .snapshot
        .cells
        .iter()
        .flat_map(|row| row.iter())
        .filter(|cell| cell.highlight == Highlight::Found)
        .count();
    assert!(found > 0, "other hits are marked as found");
}
