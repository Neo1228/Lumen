//! The keymap: table consistency, chord text, conflicts, the keybindings file, dispatch of the
//! new shortcuts and shortcut recording.

use std::fs;

use lumen_input::{Chord, ChordKey, ChordMods, KeyInput};

use super::support::*;
use crate::keymap::chord::{normalize, parse, to_text};
use crate::keymap::table::{ACTIONS, Kind, defs_overlap};
use crate::keymap::{KEYBINDINGS_FILE, Keymap};

fn mods(shift: bool, alt: bool, cmd: bool) -> ChordMods {
    ChordMods { shift, alt, cmd }
}

fn cmd_char(ch: char) -> Chord {
    Chord {
        key: ChordKey::Char(ch),
        mods: mods(false, false, true),
    }
}

#[test]
fn every_default_parses_and_round_trips() {
    for def in ACTIONS.iter() {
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
                if j <= i || !defs_overlap(&ACTIONS[*i], &ACTIONS[*j]) {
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
    let free = parse("Mod+Alt+Shift+Y").expect("chord");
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
    map.bind("session.new", 0, parse("Mod+Alt+Shift+Y").expect("chord"))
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
fn a_chord_the_user_took_stops_firing_its_old_action() {
    let (mut state, _dir) = fresh_state("keymap-vacated");
    state.start_shortcut_recording("session.new", 0);
    let free = Chord {
        key: ChordKey::Char('y'),
        mods: mods(true, true, true),
    };
    assert!(state.handle_chord(free), "recording takes the chord");
    assert!(state.app.keys.recording.is_none());
    let sessions = state.chats.sessions.len();
    assert!(
        state.handle_chord(cmd_char('n')),
        "the old chord is swallowed, not passed on"
    );
    assert_eq!(state.chats.sessions.len(), sessions);
    assert!(state.handle_chord(free));
    // A new State reads the saved file.
    let again = Keymap::load(&state.host.data_dir);
    assert_eq!(again.chords("session.new"), &[normalize(free)]);
}

#[test]
fn recording_refuses_taken_chords_and_escape_cancels() {
    let (mut state, _dir) = fresh_state("keymap-record");
    state.start_shortcut_recording("session.new", 0);
    // A chord owned by another bindable action opens a pending conflict, not an error.
    assert!(state.handle_chord(cmd_char('k')));
    assert!(state.app.keys.recording.is_some());
    assert!(
        state
            .app
            .keys
            .conflict
            .as_ref()
            .is_some_and(|pending| pending.other.title == "Command palette")
    );
    state.dismiss_shortcut_conflict();
    // A chord owned by a fixed action is refused with a message and the recorder keeps waiting.
    assert!(state.handle_chord(cmd_char('q')));
    assert!(
        state.app.keys.recording.is_some(),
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
    assert!(state.app.keys.recording.is_none());
    assert!(!state.shortcuts_modified());
    state.start_shortcut_recording("app.quit", 0);
    assert!(
        state.app.keys.recording.is_none(),
        "fixed rows cannot be recorded"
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

/// Conflicts are replaced on every rebuild, whatever language words them.
#[test]
fn rebuilding_never_repeats_a_conflict_in_korean() {
    let dir = std::env::temp_dir().join(format!("lumen-keymap-ko-{}", std::process::id()));
    fs::create_dir_all(&dir).expect("dir");
    let taken = r#"["Mod+Alt+Shift+Y"]"#;
    fs::write(
        dir.join("keybindings.json"),
        format!(r#"{{"bindings":{{"session.new":{taken},"sidebar.toggle":{taken}}}}}"#),
    )
    .expect("write");
    let before = crate::i18n::current();
    crate::i18n::set_current(crate::Language::Ko);
    let mut map = Keymap::load(&dir);
    let listed = map.diagnostics().len();
    map.reset("app.quit");
    map.reset("app.quit");
    crate::i18n::set_current(before);
    assert_eq!(listed, 1, "{:?}", map.diagnostics());
    assert_eq!(map.diagnostics().len(), listed);
    fs::remove_dir_all(dir).ok();
}
