//! The keymap: table consistency, chord text, conflicts, the keybindings file, dispatch of the
//! new shortcuts and shortcut recording.

use std::fs;

use lumen_core::tabs::TabKind;
use lumen_input::{Chord, ChordKey, ChordMods, KeyInput};

use super::support::*;
use crate::keymap::chord::{display, normalize, parse, to_text};
use crate::keymap::table::{ACTIONS, Kind, scopes_overlap};
use crate::keymap::{KEYBINDINGS_FILE, Keymap};
use crate::*;

fn mods(shift: bool, alt: bool, cmd: bool) -> ChordMods {
    ChordMods { shift, alt, cmd }
}

fn cmd_char(ch: char) -> Chord {
    Chord {
        key: ChordKey::Char(ch),
        mods: mods(false, false, true),
    }
}

/// The first effective chord of `action`, pressed as the host reports it.
fn press(state: &mut State, action: &str, digit: Option<char>) -> bool {
    let chord = state.keys.map.chords(action)[0];
    let chord = match digit {
        Some(d) => Chord {
            key: ChordKey::Char(d),
            ..chord
        },
        None => chord,
    };
    state.handle_chord(chord)
}

#[test]
fn every_default_parses_and_round_trips() {
    for def in ACTIONS {
        for list in [def.mac, def.other] {
            for text in list {
                if def.kind == Kind::Fixed && parse(text).is_err() {
                    continue;
                }
                let chord = parse(text).unwrap_or_else(|why| panic!("{} {text}: {why}", def.id));
                assert_eq!(parse(&to_text(chord)), Ok(chord), "{} {text}", def.id);
            }
        }
    }
}

#[test]
fn defaults_have_no_conflicts_on_either_platform() {
    for mac in [true, false] {
        let lists: Vec<(usize, Vec<Chord>)> = ACTIONS
            .iter()
            .enumerate()
            .map(|(i, def)| {
                let texts = if mac { def.mac } else { def.other };
                (i, texts.iter().filter_map(|t| parse(t).ok()).collect())
            })
            .collect();
        for (i, a) in &lists {
            for (j, b) in &lists {
                if j <= i || !scopes_overlap(ACTIONS[*i].scope, ACTIONS[*j].scope) {
                    continue;
                }
                for x in a {
                    for y in b {
                        let digits = ACTIONS[*i].digits || ACTIONS[*j].digits;
                        let same = x == y
                            || (digits
                                && x.mods == y.mods
                                && matches!((x.key, y.key), (ChordKey::Char(p), ChordKey::Char(q))
                                    if p.is_ascii_digit() && q.is_ascii_digit() && p != '0' && q != '0'));
                        assert!(
                            !same,
                            "mac={mac}: {} and {} share {}",
                            ACTIONS[*i].id,
                            ACTIONS[*j].id,
                            to_text(*x)
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn action_ids_are_unique_and_titled() {
    for (i, def) in ACTIONS.iter().enumerate() {
        assert!(!def.title.is_empty());
        assert!(
            ACTIONS[i + 1..].iter().all(|other| other.id != def.id),
            "{}",
            def.id
        );
    }
}

#[test]
fn chord_text_normalizes_shifted_symbols() {
    let shifted = Chord {
        key: ChordKey::Char('{'),
        mods: mods(false, false, true),
    };
    assert_eq!(to_text(normalize(shifted)), "Mod+Shift+[");
    assert_eq!(parse("mod+shift+bracketleft"), Ok(normalize(shifted)));
    assert_eq!(to_text(parse("Mod++").expect("plus")), "Mod+Shift+=");
    assert_eq!(parse("Alt+Up").map(to_text), Ok("Alt+Up".to_owned()));
    assert!(parse("T").is_err(), "a plain key is text, not a shortcut");
    assert!(parse("Mod+Hyper").is_err());
    assert!(parse("Ctrl+").is_err());
}

#[test]
fn chords_display_per_platform() {
    let chord = parse("Mod+Shift+T").expect("chord");
    assert_eq!(display(chord, true), "\u{2318}\u{21e7}T");
    assert_eq!(display(chord, false), "Ctrl+Shift+T");
}

#[test]
fn bind_rejects_conflicts_and_reserved_chords_then_resets() {
    let mut map = Keymap::defaults();
    let palette = parse("Mod+K").expect("chord");
    let err = map.bind("session.new", 0, palette).expect_err("taken");
    assert!(err.contains("Command palette"), "{err}");
    let save = parse("Mod+S").expect("chord");
    assert!(
        map.bind("session.new", 0, save).is_err(),
        "Mod+S is the editor's"
    );
    assert!(
        map.bind("app.quit", 0, palette).is_err(),
        "fixed rows never rebind"
    );
    let free = parse("Mod+Shift+Y").expect("chord");
    map.bind("session.new", 0, free).expect("free chord");
    assert!(map.is_modified("session.new"));
    assert_eq!(map.chords("session.new"), &[free]);
    // The chord session.new gave up is free for another action now.
    let old = parse("Mod+N").expect("chord");
    map.bind("sidebar.toggle", 1, old).expect("freed");
    map.reset("session.new");
    assert!(!map.is_modified("session.new"));
    assert!(
        map.chords("session.new").is_empty(),
        "a default chord another action took stays with it"
    );
    assert!(
        map.diagnostics()
            .iter()
            .all(|line| !line.starts_with("Conflict:"))
    );
}

#[test]
fn keybindings_file_round_trips_and_reports_problems() {
    let dir = fresh_dir("keymap-file");
    let data = dir.join("data");
    let mut map = Keymap::load(&data);
    assert!(map.diagnostics().is_empty());
    map.bind("session.new", 0, parse("Mod+Shift+Y").expect("chord"))
        .expect("bind");
    map.unbind("zoom.in", 1);
    map.save(&data).expect("save");
    let reloaded = Keymap::load(&data);
    assert_eq!(reloaded.chords("session.new"), map.chords("session.new"));
    assert_eq!(reloaded.chords("zoom.in").len(), 1);
    map.reset_all();
    map.save(&data).expect("save");
    assert!(
        !data.join(KEYBINDINGS_FILE).exists(),
        "defaults need no file"
    );

    fs::write(
        data.join(KEYBINDINGS_FILE),
        r#"{"bindings":{"nope":["Mod+Z"],"app.quit":["Mod+Y"],"tab.close":["Hyper+W"],"find":[]}}"#,
    )
    .expect("write");
    let bad = Keymap::load(&data);
    let text = bad.diagnostics().join("\n");
    assert!(text.contains("unknown action `nope`"), "{text}");
    assert!(text.contains("`app.quit` cannot be rebound"), "{text}");
    assert!(text.contains("`tab.close`"), "{text}");
    assert!(
        bad.chords("find").is_empty(),
        "an empty list turns the action off"
    );

    fs::write(data.join(KEYBINDINGS_FILE), "{ not json").expect("write");
    let broken = Keymap::load(&data);
    assert!(broken.diagnostics()[0].starts_with("keybindings.json:"));
    assert!(
        !broken.chords("session.new").is_empty(),
        "defaults survive a broken file"
    );
}

#[test]
fn digit_bindings_fire_for_every_digit() {
    let map = Keymap::defaults();
    let first = map.chords("tab.selectByIndex")[0];
    for digit in '1'..='9' {
        let hit = map
            .resolve(Chord {
                key: ChordKey::Char(digit),
                ..first
            })
            .expect("digit resolves");
        assert_eq!(hit.def.id, "tab.selectByIndex");
        assert_eq!(hit.digit, digit.to_digit(10).map(|d| d as u8));
    }
    assert!(
        map.resolve(Chord {
            key: ChordKey::Char('0'),
            ..first
        })
        .is_none_or(|hit| hit.def.id != "tab.selectByIndex"),
        "zero is not a tab number"
    );
}

#[test]
fn a_chord_the_user_took_stops_firing_its_old_action() {
    let (mut state, _dir) = fresh_state("keymap-vacated");
    state.start_shortcut_recording("session.new", 0);
    let free = Chord {
        key: ChordKey::Char('y'),
        mods: mods(true, false, true),
    };
    assert!(state.handle_chord(free), "recording takes the chord");
    assert!(state.keys.recording.is_none());
    let sessions = state.sessions.len();
    assert!(
        state.handle_chord(cmd_char('n')),
        "the old chord is swallowed, not passed on"
    );
    assert_eq!(state.sessions.len(), sessions);
    assert!(state.handle_chord(free));
    // A new State reads the saved file.
    let again = Keymap::load(&state.data_dir);
    assert_eq!(again.chords("session.new"), &[normalize(free)]);
}

#[test]
fn recording_refuses_taken_chords_and_escape_cancels() {
    let (mut state, _dir) = fresh_state("keymap-record");
    state.start_shortcut_recording("session.new", 0);
    // A chord owned by another bindable action opens a pending conflict, not an error.
    assert!(state.handle_chord(cmd_char('k')));
    assert!(state.keys.recording.is_some());
    assert!(
        state
            .keys
            .conflict
            .as_ref()
            .is_some_and(|pending| pending.other.title == "Command palette")
    );
    state.dismiss_shortcut_conflict();
    // A chord owned by a fixed action is refused with a message and the recorder keeps waiting.
    assert!(state.handle_chord(cmd_char('q')));
    assert!(
        state.keys.recording.is_some(),
        "a refused chord keeps the recorder waiting"
    );
    let rows = state.shortcut_groups();
    let row = rows
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.id == "session.new")
        .expect("row");
    assert!(row.error.as_deref().is_some_and(|e| e.contains("Quit")));
    assert_eq!(row.recording, Some(0));
    state.handle_key(KeyInput::Escape);
    assert!(state.keys.recording.is_none());
    assert!(!state.shortcuts_modified());
    state.start_shortcut_recording("app.quit", 0);
    assert!(
        state.keys.recording.is_none(),
        "fixed rows cannot be recorded"
    );
}

#[test]
fn reset_restores_defaults_and_rows_report_modified() {
    let (mut state, _dir) = fresh_state("keymap-reset");
    state.start_shortcut_recording("sidebar.toggle", 0);
    state.handle_chord(Chord {
        key: ChordKey::Char('q'),
        mods: mods(true, false, true),
    });
    assert!(state.shortcuts_modified());
    assert!(state.shortcut_label("sidebar.toggle").contains('Q'));
    state.reset_shortcut("sidebar.toggle");
    assert!(!state.shortcuts_modified());
    assert!(!state.data_dir.join(KEYBINDINGS_FILE).exists());
    state.start_shortcut_recording("sidebar.toggle", 1);
    state.handle_chord(Chord {
        key: ChordKey::Char('l'),
        mods: mods(true, false, true),
    });
    assert_eq!(
        state.keys.map.chords("sidebar.toggle").len(),
        2,
        "a new slot appends"
    );
    state.reset_all_shortcuts();
    assert_eq!(state.keys.map.chords("sidebar.toggle").len(), 1);
}

#[test]
fn keys_listing_and_palette_labels_come_from_the_table() {
    let (mut state, _dir) = fresh_state("keymap-listing");
    state.handle_command("/keys");
    let last = state
        .sessions
        .last()
        .and_then(|session| session.messages.last())
        .map(|message| message.text.clone())
        .unwrap_or_default();
    for title in [
        "Command palette",
        "Reopen closed tab",
        "Zoom in",
        "Send message",
    ] {
        assert!(last.contains(title), "{title} missing from /keys");
    }
    let label = state.shortcut_label("palette.commands");
    assert!(last.contains(&label), "{label}");
    let new_session = state
        .filtered_palette_commands()
        .into_iter()
        .find(|command| command.id == "new_session")
        .expect("palette row");
    assert_eq!(
        state.palette_shortcut(&new_session),
        state.shortcut_label("session.new")
    );
    let split = state
        .filtered_palette_commands()
        .into_iter()
        .find(|command| command.id == "split_terminal")
        .expect("palette row");
    assert_eq!(
        state.palette_shortcut(&split),
        state.shortcut_label("terminal.splitRight")
    );
    state.reset_all_shortcuts();
    state.start_shortcut_recording("session.new", 0);
    state.handle_chord(Chord {
        key: ChordKey::Char('y'),
        mods: mods(true, false, true),
    });
    assert!(state.palette_shortcut(&new_session).contains('Y'));
    assert_ne!(state.palette_shortcut(&new_session), "");
}

#[test]
fn zoom_steps_clamp_and_reset() {
    let (mut state, _dir) = fresh_state("keymap-zoom");
    assert!((state.ui_zoom() - 1.0).abs() < 1e-6);
    assert!(press(&mut state, "zoom.in", None));
    assert!((state.ui_zoom() - 1.1).abs() < 1e-4);
    assert!(press(&mut state, "zoom.out", None));
    assert!(press(&mut state, "zoom.out", None));
    assert!((state.ui_zoom() - 0.9).abs() < 1e-4);
    for _ in 0..40 {
        press(&mut state, "zoom.out", None);
    }
    assert!((state.ui_zoom() - 0.5).abs() < 1e-4);
    for _ in 0..40 {
        press(&mut state, "zoom.in", None);
    }
    assert!((state.ui_zoom() - 3.0).abs() < 1e-4);
    assert!(press(&mut state, "zoom.reset", None));
    assert!((state.ui_zoom() - 1.0).abs() < 1e-6);
    // The second zoom-in chord (Cmd+Shift+=, reported as Cmd+Plus) works too.
    assert!(state.handle_chord(Chord {
        key: ChordKey::Char('+'),
        mods: mods(true, false, true),
    }));
    assert!((state.ui_zoom() - 1.1).abs() < 1e-4);
}

#[test]
fn zoom_survives_a_restart() {
    let dir = fresh_dir("keymap-zoom-persist");
    let data = dir.join("data");
    {
        let mut state = State::new_with_data_dir(data.clone());
        state.set_zoom(1.5);
        state.flush_saves();
    }
    let state = State::new_with_data_dir(data);
    assert!((state.ui_zoom() - 1.5).abs() < 1e-4);
}

#[test]
fn closed_tabs_reopen_newest_first_and_skip_gone_sessions() {
    let (mut state, _dir) = fresh_state("keymap-reopen");
    state.new_session();
    state.new_session();
    let ids: Vec<String> = state.sessions.iter().map(|s| s.id.clone()).collect();
    assert!(ids.len() >= 3);
    state.close_tab(&ids[0]);
    state.close_tab(&ids[1]);
    assert!(
        !state
            .tabs()
            .tabs
            .contains(&TabKind::Session(ids[0].clone()))
    );
    assert!(state.can_reopen_closed_tab());
    assert!(press(&mut state, "tab.reopenClosed", None));
    assert_eq!(state.tabs().active, TabKind::Session(ids[1].clone()));
    assert!(press(&mut state, "tab.reopenClosed", None));
    assert_eq!(state.tabs().active, TabKind::Session(ids[0].clone()));
    assert!(!state.can_reopen_closed_tab());
    press(&mut state, "tab.reopenClosed", None);
    assert_eq!(state.status.text(), "No closed tab to reopen");
    state.check_invariants().expect("workbench stays valid");
}

#[test]
fn number_chords_pick_tabs_and_sessions() {
    let (mut state, _dir) = fresh_state("keymap-digits");
    state.new_session();
    state.new_session();
    let ids: Vec<String> = state.sessions.iter().map(|s| s.id.clone()).collect();
    let tab_ids: Vec<TabKind> = state.tabs().tabs.clone();
    assert!(press(&mut state, "tab.selectByIndex", Some('1')));
    assert_eq!(state.tabs().active, tab_ids[0]);
    assert!(press(&mut state, "tab.selectByIndex", Some('3')));
    assert_eq!(state.tabs().active, tab_ids[2]);
    assert!(
        press(&mut state, "tab.selectByIndex", Some('9')),
        "past the end is a no-op, still handled"
    );
    assert_eq!(state.tabs().active, tab_ids[2]);
    assert!(press(&mut state, "workspace.selectByIndex", Some('2')));
    assert_eq!(
        state.active_session().map(|s| s.id.clone()),
        Some(ids[1].clone())
    );
}

#[test]
fn session_chords_step_and_walk_history() {
    let (mut state, _dir) = fresh_state("keymap-sessions");
    state.new_session();
    state.new_session();
    assert_eq!(state.sessions.len(), 3);
    state.select_session(0);
    state.select_session(1);
    state.select_session(2);
    assert!(press(&mut state, "history.back", None));
    assert_eq!(state.active, 1);
    assert!(press(&mut state, "history.back", None));
    assert_eq!(state.active, 0);
    assert!(press(&mut state, "history.forward", None));
    assert_eq!(state.active, 1);
    assert!(press(&mut state, "workspace.next", None));
    assert_eq!(state.active, 2);
    assert!(press(&mut state, "workspace.next", None));
    assert_eq!(state.active, 0, "wraps around");
    assert!(press(&mut state, "workspace.previous", None));
    assert_eq!(state.active, 2);
}

#[test]
fn find_chord_opens_chat_find_and_tab_move_reorders() {
    let (mut state, _dir) = fresh_state("keymap-find-move");
    state.new_session();
    state.new_session();
    assert!(press(&mut state, "find", None));
    assert!(state.chat_extras.find.open, "Cmd+F opens the chat find bar");
    state.close_chat_find();
    let middle = state.tabs().tabs[1].clone();
    state.select_tab_kind(middle.clone());
    let at = |state: &State| state.tabs().tabs.iter().position(|tab| *tab == middle);
    assert_eq!(at(&state), Some(1));
    state.move_active_tab(-1);
    assert_eq!(at(&state), Some(0));
    state.move_active_tab(-1);
    assert_eq!(at(&state), Some(0), "clamped at the start");
    state.move_active_tab(1);
    state.move_active_tab(1);
    state.move_active_tab(1);
    assert_eq!(
        at(&state),
        Some(state.tabs().tabs.len() - 1),
        "clamped at the end"
    );
    state.check_invariants().expect("workbench stays valid");
}

#[test]
fn rename_chord_prefills_the_composer() {
    let (mut state, _dir) = fresh_state("keymap-rename");
    state.handle_command("/rename Alpha");
    state.rename_active_tab();
    assert_eq!(state.draft, "/rename Alpha");
    state.draft.clear();
}

#[test]
fn chords_do_not_fire_behind_an_open_picker() {
    let (mut state, _dir) = fresh_state("keymap-picker");
    state.handle_key(KeyInput::CommandPalette);
    assert_ne!(state.picker, PickerKind::None);
    let sessions = state.sessions.len();
    assert!(
        !press(&mut state, "session.new", None),
        "the palette's own key path handles it"
    );
    assert_eq!(state.sessions.len(), sessions);
}

#[test]
fn reference_actions_dispatch_to_existing_features() {
    let (mut state, _dir) = fresh_state("keymap-reference-actions");
    assert!(press(&mut state, "view.plugins", None));
    assert_eq!(state.settings_ui().pane(), SettingsPane::Plugins);
    assert!(press(&mut state, "sidebar.explorer.toggle", None));
    assert_eq!(state.focus(), FocusArea::Files);
    assert!(press(&mut state, "tab.nextSameType", None));
    assert!(press(&mut state, "tab.previousSameType", None));
    state.cycle_tab(-1);
    assert!(press(&mut state, "terminal.toggleNativeChat", None));
    assert_eq!(state.center_tab(), CenterTab::Terminal);
    state.show_settings();
    assert!(press(&mut state, "find", None));
    assert_eq!(
        state.settings_ui().focus(),
        Some(SettingsField::Search),
        "Mod+F focuses the settings search box"
    );
}

#[test]
fn export_and_import_keybindings_round_trip() {
    struct NoClipboard;
    impl Clipboard for NoClipboard {
        fn set_text(&self, _text: &str) -> bool {
            true
        }
    }
    let (mut state, dir) = fresh_state("keymap-export-import");
    state.set_clipboard_backend(Box::new(NoClipboard));
    let exported = state.keys.map.export_text();
    let document: serde_json::Value = serde_json::from_str(&exported).expect("json");
    let bindings = document["bindings"].as_object().expect("bindings");
    assert!(bindings.contains_key("tab.close"));
    assert!(
        !bindings.contains_key("editor.save"),
        "fixed rows are not exported"
    );
    let path = dir.join("incoming.json");
    fs::write(
        &path,
        r#"{ "bindings": { "tab.close": ["Mod+Shift+Alt+W"] } }"#,
    )
    .expect("write");
    state.import_shortcuts(path.to_string_lossy().as_ref());
    assert!(state.shortcuts_modified());
    assert_eq!(
        state.keys.map.chords("tab.close")[0],
        parse("Mod+Shift+Alt+W").expect("chord")
    );
    let reloaded = Keymap::load(&dir.join("data"));
    assert_eq!(
        reloaded.chords("tab.close")[0],
        parse("Mod+Shift+Alt+W").expect("chord")
    );
    // Export writes the effective map into the data directory.
    state.export_shortcuts();
    let written = dir.join("data").join(keymap::KEYBINDINGS_EXPORT_FILE);
    assert!(written.is_file());
    let written_doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&written).expect("read")).expect("json");
    assert_eq!(
        written_doc["bindings"]["tab.close"][0],
        to_text(parse("Mod+Shift+Alt+W").expect("chord")),
        "export carries the effective binding"
    );
}

#[test]
fn reference_actions_for_features_lumen_has_are_bindable() {
    for id in [
        "dashboard.toggle",
        "floatingTerminal.toggle",
        "floatingWorkspace.maximize",
        "floatingWorkspace.minimize",
        "workspace.create",
        "workspace.rename",
        "tab.newBrowser",
        "fileExplorer.copyPath",
        "fileExplorer.copyRelativePath",
        "editor.toggleWordWrap",
        "browser.back",
        "browser.forward",
        "browser.reload",
        "browser.find",
    ] {
        let def = ACTIONS.iter().find(|def| def.id == id);
        assert!(def.is_some(), "{id} is in the table");
        assert!(
            def.is_some_and(|def| def.kind == Kind::Bindable),
            "{id} can be rebound"
        );
    }
}

#[test]
fn word_wrap_action_flips_the_preference() {
    let (mut state, _dir) = fresh_state("keymap-wrap");
    let before = state.settings_ui.prefs.word_wrap;
    state.run_keymap_action_id("editor.toggleWordWrap");
    assert_eq!(state.settings_ui.prefs.word_wrap, !before);
    state.run_keymap_action_id("editor.toggleWordWrap");
    assert_eq!(state.settings_ui.prefs.word_wrap, before);
}

#[test]
fn dashboard_action_opens_and_closes_the_dashboard_page() {
    let (mut state, _dir) = fresh_state("keymap-dashboard");
    state.run_keymap_action_id("dashboard.toggle");
    assert_eq!(state.page(), Some(PageKind::Dashboard));
    state.run_keymap_action_id("dashboard.toggle");
    assert_eq!(state.page(), None);
}
