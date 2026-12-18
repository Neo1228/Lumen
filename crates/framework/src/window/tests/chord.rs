use crate::KeyInput;
use crate::input::{Chord, ChordKey, ChordMods};
use crate::window::chord::{chord_for, chord_repeats};
use crate::window::keys::{KeyCommand, KeyFlags, resolve_key};
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};

fn named(key: NamedKey, code: KeyCode, mods: ModifiersState, mac: bool) -> Option<Chord> {
    chord_for(&Key::Named(key), &PhysicalKey::Code(code), mods, mac)
}

fn ch(text: &str, code: KeyCode, mods: ModifiersState, mac: bool) -> Option<Chord> {
    chord_for(
        &Key::Character(text.into()),
        &PhysicalKey::Code(code),
        mods,
        mac,
    )
}

fn mods(shift: bool, alt: bool, cmd: bool) -> ChordMods {
    ChordMods { shift, alt, cmd }
}

#[test]
fn plain_keys_are_not_chords() {
    for mac in [true, false] {
        let none = ModifiersState::empty();
        assert_eq!(
            named(NamedKey::ArrowLeft, KeyCode::ArrowLeft, none, mac),
            None
        );
        assert_eq!(named(NamedKey::Enter, KeyCode::Enter, none, mac), None);
        assert_eq!(ch("a", KeyCode::KeyA, none, mac), None);
        // Shift+letter and Alt+letter are text, not chords.
        assert_eq!(ch("A", KeyCode::KeyA, ModifiersState::SHIFT, mac), None);
        assert_eq!(ch("å", KeyCode::KeyA, ModifiersState::ALT, mac), None);
    }
}

#[test]
fn navigation_chords_carry_their_modifiers() {
    let mac = true;
    let shift_right = named(
        NamedKey::ArrowRight,
        KeyCode::ArrowRight,
        ModifiersState::SHIFT,
        mac,
    )
    .unwrap();
    assert!(shift_right.is(ChordKey::Right, true, false, false));
    let word_left = named(
        NamedKey::ArrowLeft,
        KeyCode::ArrowLeft,
        ModifiersState::ALT,
        mac,
    )
    .unwrap();
    assert!(word_left.is(ChordKey::Left, false, true, false));
    let line_start = named(
        NamedKey::ArrowLeft,
        KeyCode::ArrowLeft,
        ModifiersState::SUPER,
        mac,
    )
    .unwrap();
    assert!(line_start.is(ChordKey::Left, false, false, true));
    let select_word = named(
        NamedKey::ArrowLeft,
        KeyCode::ArrowLeft,
        ModifiersState::SHIFT | ModifiersState::ALT,
        mac,
    )
    .unwrap();
    assert!(select_word.is(ChordKey::Left, true, true, false));
    let del_word = named(
        NamedKey::Backspace,
        KeyCode::Backspace,
        ModifiersState::ALT,
        mac,
    )
    .unwrap();
    assert!(del_word.is(ChordKey::Backspace, false, true, false));
    let del_line = named(
        NamedKey::Backspace,
        KeyCode::Backspace,
        ModifiersState::SUPER,
        mac,
    )
    .unwrap();
    assert!(del_line.is(ChordKey::Backspace, false, false, true));
    let doc_end = named(
        NamedKey::ArrowDown,
        KeyCode::ArrowDown,
        ModifiersState::SUPER,
        mac,
    )
    .unwrap();
    assert!(doc_end.is(ChordKey::Down, false, false, true));
    let alt_enter = named(NamedKey::Enter, KeyCode::Enter, ModifiersState::ALT, mac).unwrap();
    assert!(alt_enter.is(ChordKey::Enter, false, true, false));
    let sel_home = named(NamedKey::Home, KeyCode::Home, ModifiersState::SHIFT, mac).unwrap();
    assert!(sel_home.is(ChordKey::Home, true, false, false));
    assert_eq!(sel_home.mods, mods(true, false, false));
}

#[test]
fn character_chords_use_the_primary_modifier_and_lowercase() {
    let save = ch("s", KeyCode::KeyS, ModifiersState::SUPER, true).unwrap();
    assert!(save.is(ChordKey::Char('s'), false, false, true));
    let redo = ch(
        "Z",
        KeyCode::KeyZ,
        ModifiersState::SUPER | ModifiersState::SHIFT,
        true,
    )
    .unwrap();
    assert!(redo.is(ChordKey::Char('z'), true, false, true));
    for letter in ["a", "x", "c", "v"] {
        let code = match letter {
            "a" => KeyCode::KeyA,
            "x" => KeyCode::KeyX,
            "c" => KeyCode::KeyC,
            _ => KeyCode::KeyV,
        };
        let c = ch(letter, code, ModifiersState::SUPER, true).unwrap();
        assert_eq!(c.key, ChordKey::Char(letter.chars().next().unwrap()));
    }
    // Non-ASCII layout: the physical letter identifies the shortcut.
    let cyr = ch("ы", KeyCode::KeyS, ModifiersState::SUPER, true).unwrap();
    assert_eq!(cyr.key, ChordKey::Char('s'));
}

#[test]
fn windows_and_linux_map_ctrl_to_cmd_and_ignore_super_and_altgr() {
    let mac = false;
    let save = ch("s", KeyCode::KeyS, ModifiersState::CONTROL, mac).unwrap();
    assert!(save.is(ChordKey::Char('s'), false, false, true));
    let word = named(
        NamedKey::ArrowLeft,
        KeyCode::ArrowLeft,
        ModifiersState::CONTROL | ModifiersState::SHIFT,
        mac,
    )
    .unwrap();
    assert!(word.is(ChordKey::Left, true, false, true));
    // The Windows key is the OS's.
    assert_eq!(ch("s", KeyCode::KeyS, ModifiersState::SUPER, mac), None);
    assert_eq!(
        named(
            NamedKey::ArrowLeft,
            KeyCode::ArrowLeft,
            ModifiersState::SUPER,
            mac
        ),
        None
    );
    // Ctrl+Alt is AltGr text input.
    assert_eq!(
        ch(
            "@",
            KeyCode::KeyQ,
            ModifiersState::CONTROL | ModifiersState::ALT,
            mac
        ),
        None
    );
}

#[test]
fn mac_control_is_not_a_chord_modifier() {
    assert_eq!(ch("a", KeyCode::KeyA, ModifiersState::CONTROL, true), None);
    assert_eq!(
        named(
            NamedKey::ArrowLeft,
            KeyCode::ArrowLeft,
            ModifiersState::CONTROL,
            true
        ),
        None
    );
}

#[test]
fn only_navigation_and_delete_chords_repeat() {
    let repeats = |key| {
        chord_repeats(&Chord {
            key,
            mods: mods(false, false, true),
        })
    };
    assert!(repeats(ChordKey::Left));
    assert!(repeats(ChordKey::Backspace));
    assert!(repeats(ChordKey::Delete));
    assert!(!repeats(ChordKey::Char('s')));
    assert!(!repeats(ChordKey::Enter));
}

fn editing_flags(text_input: bool) -> KeyFlags {
    KeyFlags {
        on_key: true,
        focus_visible: false,
        focused_has_key: true,
        focused_is_text: text_input,
        ..KeyFlags::default()
    }
}

/// Defect 1: a button focused by a mouse click must not turn Space/Enter
/// into an activation while the app is editing text.
#[test]
fn text_input_focus_keeps_space_and_enter_for_the_editor() {
    let space = |flags| {
        resolve_key(
            &Key::Named(NamedKey::Space),
            &PhysicalKey::Code(KeyCode::Space),
            Some(" "),
            ModifiersState::empty(),
            flags,
        )
    };
    let enter = |flags, mods| {
        resolve_key(
            &Key::Named(NamedKey::Enter),
            &PhysicalKey::Code(KeyCode::Enter),
            None,
            mods,
            flags,
        )
    };
    // Button focused, app not editing: activation (unchanged).
    assert!(matches!(
        space(editing_flags(false)),
        KeyCommand::Activate { .. }
    ));
    assert!(matches!(
        enter(editing_flags(false), ModifiersState::empty()),
        KeyCommand::Activate { .. }
    ));
    // Button focused, app editing text: keys go to the app.
    assert_eq!(
        space(editing_flags(true)),
        KeyCommand::Deliver(KeyInput::Text(" ".into()))
    );
    assert_eq!(
        enter(editing_flags(true), ModifiersState::empty()),
        KeyCommand::Deliver(KeyInput::Enter)
    );
    assert_eq!(
        enter(editing_flags(true), ModifiersState::SHIFT),
        KeyCommand::Deliver(KeyInput::Newline)
    );
    // Escape belongs to the editor too (no focus-clear while editing).
    let esc = |flags| {
        resolve_key(
            &Key::Named(NamedKey::Escape),
            &PhysicalKey::Code(KeyCode::Escape),
            None,
            ModifiersState::empty(),
            flags,
        )
    };
    let mut visible = editing_flags(true);
    visible.focus_visible = true;
    assert_eq!(esc(visible), KeyCommand::Deliver(KeyInput::Escape));
    // Arrow keys are never activations, editing or not.
    let left = resolve_key(
        &Key::Named(NamedKey::ArrowLeft),
        &PhysicalKey::Code(KeyCode::ArrowLeft),
        None,
        ModifiersState::empty(),
        editing_flags(true),
    );
    assert_eq!(left, KeyCommand::Deliver(KeyInput::Left));
}

/// Defect 12 (framework half): with `wants_raw_escape` Escape reaches the
/// app even when a focus ring is showing; the window layer never eats it.
#[test]
fn raw_escape_is_delivered_not_used_to_clear_focus() {
    let flags = KeyFlags {
        on_key: true,
        focus_visible: true,
        focused_has_key: true,
        raw_escape: true,
        ..KeyFlags::default()
    };
    let cmd = resolve_key(
        &Key::Named(NamedKey::Escape),
        &PhysicalKey::Code(KeyCode::Escape),
        None,
        ModifiersState::empty(),
        flags,
    );
    assert_eq!(cmd, KeyCommand::Deliver(KeyInput::Escape));
}

#[test]
fn pointer_mods_map_the_primary_modifier_per_platform() {
    use crate::window::chord::mods_from_state;
    let all = ModifiersState::SHIFT | ModifiersState::ALT | ModifiersState::SUPER;
    assert_eq!(mods_from_state(all, true), mods(true, true, true));
    assert_eq!(
        mods_from_state(ModifiersState::CONTROL, true),
        mods(false, false, false)
    );
    assert_eq!(
        mods_from_state(ModifiersState::CONTROL, false),
        mods(false, false, true)
    );
    assert_eq!(
        mods_from_state(ModifiersState::SUPER, false),
        mods(false, false, false)
    );
}

mod raw {
    use super::*;
    use crate::input::RawChord;
    use crate::window::chord::raw_chord_for;

    fn raw_named(
        key: NamedKey,
        code: KeyCode,
        mods: ModifiersState,
        mac: bool,
    ) -> Option<RawChord> {
        raw_chord_for(&Key::Named(key), &PhysicalKey::Code(code), mods, mac)
    }

    fn raw_char(text: &str, code: KeyCode, mods: ModifiersState, mac: bool) -> Option<RawChord> {
        raw_chord_for(
            &Key::Character(text.into()),
            &PhysicalKey::Code(code),
            mods,
            mac,
        )
    }

    #[test]
    fn function_keys_and_insert_arrive_with_or_without_modifiers() {
        for mac in [true, false] {
            let f5 = raw_named(NamedKey::F5, KeyCode::F5, ModifiersState::empty(), mac).unwrap();
            assert_eq!((f5.key, f5.ctrl), (ChordKey::F(5), false));
            let f12 = raw_named(NamedKey::F12, KeyCode::F12, ModifiersState::SHIFT, mac).unwrap();
            assert_eq!(f12.key, ChordKey::F(12));
            assert!(f12.mods.shift);
            let insert = raw_named(
                NamedKey::Insert,
                KeyCode::Insert,
                ModifiersState::empty(),
                mac,
            )
            .unwrap();
            assert_eq!(insert.key, ChordKey::Insert);
        }
        assert_eq!(
            raw_named(NamedKey::F13, KeyCode::F13, ModifiersState::empty(), true),
            None
        );
    }

    #[test]
    fn ctrl_navigation_is_reported_with_the_ctrl_flag_on_every_platform() {
        for mac in [true, false] {
            let left = raw_named(
                NamedKey::ArrowLeft,
                KeyCode::ArrowLeft,
                ModifiersState::CONTROL,
                mac,
            )
            .unwrap();
            assert_eq!(left.key, ChordKey::Left);
            assert!(left.ctrl);
            assert!(!left.mods.cmd, "Control is not the primary modifier here");
            assert_eq!(
                raw_named(
                    NamedKey::ArrowLeft,
                    KeyCode::ArrowLeft,
                    ModifiersState::empty(),
                    mac
                ),
                None
            );
            assert_eq!(
                raw_named(
                    NamedKey::ArrowLeft,
                    KeyCode::ArrowLeft,
                    ModifiersState::SHIFT,
                    mac
                ),
                None
            );
        }
        let ctrl_shift = ModifiersState::CONTROL | ModifiersState::SHIFT;
        let page = raw_named(NamedKey::PageUp, KeyCode::PageUp, ctrl_shift, false).unwrap();
        assert!(page.ctrl && page.mods.shift);
    }

    #[test]
    fn ctrl_shift_letters_reach_terminal_copy_and_paste_but_plain_ctrl_letters_do_not() {
        let ctrl_shift = ModifiersState::CONTROL | ModifiersState::SHIFT;
        for mac in [true, false] {
            let copy = raw_char("C", KeyCode::KeyC, ctrl_shift, mac).unwrap();
            assert_eq!(copy.key, ChordKey::Char('c'));
            assert!(copy.ctrl && copy.mods.shift);
            assert_eq!(
                raw_char("c", KeyCode::KeyC, ModifiersState::CONTROL, mac),
                None
            );
        }
    }

    #[test]
    fn alt_letter_is_meta_even_where_the_layout_composes_text() {
        // macOS Option+A types `å`; the physical key still says `a`.
        let mac = raw_char("å", KeyCode::KeyA, ModifiersState::ALT, true).unwrap();
        assert_eq!(mac.key, ChordKey::Char('a'));
        assert!(mac.mods.alt && !mac.ctrl);
        let other = raw_char("b", KeyCode::KeyB, ModifiersState::ALT, false).unwrap();
        assert_eq!(other.key, ChordKey::Char('b'));
        assert_eq!(
            raw_char("a", KeyCode::KeyA, ModifiersState::empty(), true),
            None
        );
    }

    #[test]
    fn altgr_and_the_windows_key_are_not_terminal_input() {
        let altgr = ModifiersState::CONTROL | ModifiersState::ALT;
        assert_eq!(raw_char("@", KeyCode::KeyQ, altgr, false), None);
        assert_eq!(
            raw_named(NamedKey::F5, KeyCode::F5, ModifiersState::SUPER, false),
            None
        );
        // macOS: Command is reported (so an app can keep its own shortcuts).
        let cmd = raw_named(NamedKey::F5, KeyCode::F5, ModifiersState::SUPER, true).unwrap();
        assert!(cmd.mods.cmd);
    }
}

/// The shapes the Lumen keymap binds: Cmd+digit, Cmd+Option+digit (Option types `¡`), Cmd+Shift
/// with bracket and plus keys, Cmd+= / Cmd+- / Cmd+0 zoom and Alt+Arrow. The app folds shifted
/// symbols back to their base key itself; the host only has to report a stable character.
#[test]
fn keymap_chord_shapes_reach_the_app() {
    let cmd = ModifiersState::SUPER;
    let digit = ch("3", KeyCode::Digit3, cmd, true).unwrap();
    assert!(digit.is(ChordKey::Char('3'), false, false, true));
    // Option+digit prints a non-ASCII character: the physical digit is the key.
    let option_digit = ch("£", KeyCode::Digit3, cmd | ModifiersState::ALT, true).unwrap();
    assert!(option_digit.is(ChordKey::Char('3'), false, true, true));
    let next = ch(
        "}",
        KeyCode::BracketRight,
        cmd | ModifiersState::SHIFT,
        true,
    )
    .unwrap();
    assert_eq!(next.key, ChordKey::Char('}'));
    assert!(next.mods.shift && next.mods.cmd);
    let plus = ch("+", KeyCode::Equal, cmd | ModifiersState::SHIFT, true).unwrap();
    assert_eq!(plus.key, ChordKey::Char('+'));
    for (text, code, expected) in [
        ("=", KeyCode::Equal, '='),
        ("-", KeyCode::Minus, '-'),
        ("0", KeyCode::Digit0, '0'),
        ("t", KeyCode::KeyT, 't'),
    ] {
        let chord = ch(text, code, cmd, true).unwrap();
        assert!(chord.is(ChordKey::Char(expected), false, false, true));
    }
    let up = named(
        NamedKey::ArrowUp,
        KeyCode::ArrowUp,
        ModifiersState::ALT,
        true,
    )
    .unwrap();
    assert!(up.is(ChordKey::Up, false, true, false));
    // Windows/Linux: Ctrl+Shift+T is a chord, Ctrl+Alt+digit is AltGr text.
    let ctrl_shift_t = ch(
        "T",
        KeyCode::KeyT,
        ModifiersState::CONTROL | ModifiersState::SHIFT,
        false,
    )
    .unwrap();
    assert!(ctrl_shift_t.is(ChordKey::Char('t'), true, false, true));
    assert_eq!(
        ch(
            "3",
            KeyCode::Digit3,
            ModifiersState::CONTROL | ModifiersState::ALT,
            false
        ),
        None
    );
}
