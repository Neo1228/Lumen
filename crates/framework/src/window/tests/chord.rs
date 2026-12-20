use crate::input::{Chord, ChordKey, ChordMods};
use crate::window::chord::{chord_for, chord_repeats};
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

mod raw {
    use super::*;
    use crate::input::RawChord;
    use crate::window::chord::raw_chord_for;

    fn raw_char(text: &str, code: KeyCode, mods: ModifiersState, mac: bool) -> Option<RawChord> {
        raw_chord_for(
            &Key::Character(text.into()),
            &PhysicalKey::Code(code),
            mods,
            mac,
        )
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
}
