//! Translate app key/IME input into CDP `Input.*` commands for the live page.

use lumen_input::{Chord, ChordKey, ChordMods, KeyInput};
use lumen_integrations::browser::{LiveCommand, LiveKey};

/// CDP modifier bits: alt 1, ctrl 2, meta 4, shift 8.
pub(super) fn modifier_bits(shift: bool, alt: bool, cmd: bool) -> u32 {
    let mut bits = 0;
    if alt {
        bits |= 1;
    }
    if shift {
        bits |= 8;
    }
    if cmd {
        bits |= if cfg!(target_os = "macos") { 4 } else { 2 };
    }
    bits
}

/// CDP modifier bits of a chord's modifiers.
pub(super) fn chord_modifier_bits(mods: ChordMods) -> u32 {
    modifier_bits(mods.shift, mods.alt, mods.cmd)
}

fn char_code(ch: char) -> (String, String, u32) {
    let upper = ch.to_ascii_uppercase();
    if ch.is_ascii_alphabetic() {
        (ch.to_string(), format!("Key{upper}"), u32::from(upper))
    } else if ch.is_ascii_digit() {
        (ch.to_string(), format!("Digit{ch}"), u32::from(ch))
    } else {
        let code = match ch {
            ' ' => "Space",
            ',' => "Comma",
            '.' => "Period",
            '/' => "Slash",
            ';' => "Semicolon",
            '\'' => "Quote",
            '[' => "BracketLeft",
            ']' => "BracketRight",
            '\\' => "Backslash",
            '-' => "Minus",
            '=' => "Equal",
            '`' => "Backquote",
            _ => "",
        };
        (ch.to_string(), code.to_owned(), u32::from(ch))
    }
}

fn named(key: &str, code: &str, key_code: u32, modifiers: u32, text: Option<&str>) -> LiveKey {
    LiveKey {
        key: key.to_owned(),
        code: code.to_owned(),
        key_code,
        text: text.map(str::to_owned),
        modifiers,
    }
}

pub(super) fn primary_shortcut(ch: char) -> LiveCommand {
    let (key, code, key_code) = char_code(ch);
    LiveCommand::Key(LiveKey {
        key: key.to_ascii_uppercase(),
        code,
        key_code,
        text: None,
        modifiers: modifier_bits(false, false, true),
    })
}

/// Map one app key input to a live page command. `None` means the app owns
/// the key (palette shortcuts, tab switching, settings, ...).
pub(super) fn key_to_live(key: &KeyInput) -> Option<LiveCommand> {
    let command = match key {
        KeyInput::Text(text) => {
            if text.is_empty() {
                return None;
            }
            let mut chars = text.chars();
            if let (Some(ch), None) = (chars.next(), chars.next())
                && ch.is_ascii()
                && !ch.is_ascii_control()
            {
                let (key_text, code, key_code) = char_code(ch);
                LiveCommand::Key(LiveKey {
                    key: key_text,
                    code,
                    key_code,
                    text: Some(text.clone()),
                    modifiers: 0,
                })
            } else {
                LiveCommand::InsertText(text.clone())
            }
        }
        KeyInput::Preedit(text) => LiveCommand::ImeComposition(text.clone()),
        KeyInput::Backspace => LiveCommand::Key(named("Backspace", "Backspace", 8, 0, None)),
        KeyInput::Delete => LiveCommand::Key(named("Delete", "Delete", 46, 0, None)),
        KeyInput::Enter => LiveCommand::Key(named("Enter", "Enter", 13, 0, Some("\r"))),
        KeyInput::Newline => LiveCommand::Key(named(
            "Enter",
            "Enter",
            13,
            modifier_bits(true, false, false),
            Some("\r"),
        )),
        KeyInput::Escape => LiveCommand::Key(named("Escape", "Escape", 27, 0, None)),
        KeyInput::Tab => LiveCommand::Key(named("Tab", "Tab", 9, 0, None)),
        KeyInput::BackTab => LiveCommand::Key(named(
            "Tab",
            "Tab",
            9,
            modifier_bits(true, false, false),
            None,
        )),
        KeyInput::Up => LiveCommand::Key(named("ArrowUp", "ArrowUp", 38, 0, None)),
        KeyInput::Down => LiveCommand::Key(named("ArrowDown", "ArrowDown", 40, 0, None)),
        KeyInput::Left => LiveCommand::Key(named("ArrowLeft", "ArrowLeft", 37, 0, None)),
        KeyInput::Right => LiveCommand::Key(named("ArrowRight", "ArrowRight", 39, 0, None)),
        KeyInput::Home => LiveCommand::Key(named("Home", "Home", 36, 0, None)),
        KeyInput::End => LiveCommand::Key(named("End", "End", 35, 0, None)),
        KeyInput::PageUp => LiveCommand::Key(named("PageUp", "PageUp", 33, 0, None)),
        KeyInput::PageDown => LiveCommand::Key(named("PageDown", "PageDown", 34, 0, None)),
        KeyInput::Copy => primary_shortcut('c'),
        KeyInput::Cut => primary_shortcut('x'),
        KeyInput::Paste => primary_shortcut('v'),
        KeyInput::Undo => primary_shortcut('z'),
        KeyInput::Redo => primary_shortcut('y'),
        KeyInput::SelectAll => primary_shortcut('a'),
        KeyInput::CommandPalette
        | KeyInput::QuickOpen
        | KeyInput::JumpPalette
        | KeyInput::CloseTab
        | KeyInput::PreviousTab
        | KeyInput::NextTab
        | KeyInput::OpenSettings
        | KeyInput::NewSession
        | KeyInput::ToggleSidebar
        | KeyInput::ToggleInspector
        | KeyInput::Stop
        | KeyInput::HoldPressed(_)
        | KeyInput::HoldReleased => return None,
    };
    Some(command)
}

/// Map a modifier chord to a key-down/up pair for the page.
pub(super) fn chord_to_live(chord: Chord) -> LiveCommand {
    let modifiers = chord_modifier_bits(chord.mods);
    let (key, code, key_code, text) = match chord.key {
        ChordKey::Left => ("ArrowLeft".to_owned(), "ArrowLeft".to_owned(), 37, None),
        ChordKey::Right => ("ArrowRight".to_owned(), "ArrowRight".to_owned(), 39, None),
        ChordKey::Up => ("ArrowUp".to_owned(), "ArrowUp".to_owned(), 38, None),
        ChordKey::Down => ("ArrowDown".to_owned(), "ArrowDown".to_owned(), 40, None),
        ChordKey::Home => ("Home".to_owned(), "Home".to_owned(), 36, None),
        ChordKey::End => ("End".to_owned(), "End".to_owned(), 35, None),
        ChordKey::PageUp => ("PageUp".to_owned(), "PageUp".to_owned(), 33, None),
        ChordKey::PageDown => ("PageDown".to_owned(), "PageDown".to_owned(), 34, None),
        ChordKey::Backspace => ("Backspace".to_owned(), "Backspace".to_owned(), 8, None),
        ChordKey::Delete => ("Delete".to_owned(), "Delete".to_owned(), 46, None),
        ChordKey::Enter => (
            "Enter".to_owned(),
            "Enter".to_owned(),
            13,
            (modifiers & 0b0011 == 0).then(|| "\r".to_owned()),
        ),
        ChordKey::Insert => ("Insert".to_owned(), "Insert".to_owned(), 45, None),
        ChordKey::F(n) => (format!("F{n}"), format!("F{n}"), 111 + u32::from(n), None),
        ChordKey::Char(ch) => {
            let (_, code, key_code) = char_code(ch);
            let key = if chord.mods.shift {
                ch.to_ascii_uppercase().to_string()
            } else {
                ch.to_string()
            };
            (key, code, key_code, None)
        }
    };
    LiveCommand::Key(LiveKey {
        key,
        code,
        key_code,
        text,
        modifiers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printable_text_uses_key_events_and_non_ascii_uses_insert_text() {
        match key_to_live(&KeyInput::Text("a".into())) {
            Some(LiveCommand::Key(key)) => {
                assert_eq!(key.key, "a");
                assert_eq!(key.code, "KeyA");
                assert_eq!(key.key_code, 65);
                assert_eq!(key.text.as_deref(), Some("a"));
            }
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(
            key_to_live(&KeyInput::Text("한".into())),
            Some(LiveCommand::InsertText("한".into()))
        );
        assert_eq!(
            key_to_live(&KeyInput::Text("hello".into())),
            Some(LiveCommand::InsertText("hello".into()))
        );
        assert_eq!(key_to_live(&KeyInput::Text(String::new())), None);
    }

    #[test]
    fn named_keys_and_ime_preedit_map_to_cdp() {
        assert_eq!(
            key_to_live(&KeyInput::Backspace),
            Some(LiveCommand::Key(LiveKey {
                key: "Backspace".into(),
                code: "Backspace".into(),
                key_code: 8,
                text: None,
                modifiers: 0,
            }))
        );
        assert_eq!(
            key_to_live(&KeyInput::Preedit("무".into())),
            Some(LiveCommand::ImeComposition("무".into()))
        );
        assert_eq!(
            key_to_live(&KeyInput::Preedit(String::new())),
            Some(LiveCommand::ImeComposition(String::new()))
        );
        assert_eq!(key_to_live(&KeyInput::CommandPalette), None);
        assert_eq!(key_to_live(&KeyInput::OpenSettings), None);
    }

    #[test]
    fn chords_carry_platform_modifiers_and_char_keys() {
        let chord = Chord {
            key: ChordKey::Char('a'),
            mods: ChordMods {
                shift: true,
                alt: false,
                cmd: true,
            },
        };
        match chord_to_live(chord) {
            LiveCommand::Key(key) => {
                assert_eq!(key.key, "A");
                assert_eq!(key.code, "KeyA");
                assert_eq!(key.key_code, 65);
                assert_eq!(
                    key.modifiers,
                    if cfg!(target_os = "macos") { 12 } else { 10 }
                );
            }
            other => panic!("unexpected {other:?}"),
        }
        let enter = Chord {
            key: ChordKey::Enter,
            mods: ChordMods {
                shift: true,
                alt: false,
                cmd: false,
            },
        };
        match chord_to_live(enter) {
            LiveCommand::Key(key) => {
                assert_eq!(key.key, "Enter");
                assert_eq!(key.text.as_deref(), Some("\r"));
                assert_eq!(key.modifiers, 8);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn mouse_modifier_bits_match_cdp() {
        assert_eq!(modifier_bits(true, true, false), 9);
        assert_eq!(
            modifier_bits(false, false, true),
            if cfg!(target_os = "macos") { 4 } else { 2 }
        );
    }
}
