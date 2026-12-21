//! Hold-to-talk shortcut text: parsing (`Ctrl+Space`), canonical form and display (`⌃Space` on
//! macOS, `Ctrl+Space` elsewhere). A hold shortcut keeps the explicit Control key separate from
//! the platform primary modifier, so `Ctrl+Space` and `Cmd+Space` stay distinct on macOS. The
//! stored text is portable: `Ctrl` always names the Control key, `Mod` the platform primary.

use lumen_input::{Chord, ChordKey, ChordMods, HoldChord};

/// US-layout shifted symbols folded into base key plus `shift`.
const SHIFTED: &[(char, char)] = &[
    ('{', '['),
    ('}', ']'),
    ('+', '='),
    ('_', '-'),
    ('<', ','),
    ('>', '.'),
    ('?', '/'),
    ('"', '\''),
    (':', ';'),
    ('|', '\\'),
    ('~', '`'),
    ('!', '1'),
    ('@', '2'),
    ('#', '3'),
    ('$', '4'),
    ('%', '5'),
    ('^', '6'),
    ('&', '7'),
    ('*', '8'),
    ('(', '9'),
    (')', '0'),
];

/// Long key names accepted in shortcut text.
const KEY_NAMES: &[(&str, char)] = &[
    ("comma", ','),
    ("period", '.'),
    ("dot", '.'),
    ("slash", '/'),
    ("backslash", '\\'),
    ("minus", '-'),
    ("equal", '='),
    ("equals", '='),
    ("bracketleft", '['),
    ("bracketright", ']'),
    ("semicolon", ';'),
    ("quote", '\''),
    ("backquote", '`'),
    ("space", ' '),
];

/// Canonical form: lowercase ASCII letters, shifted symbols folded into base key + shift.
pub(crate) fn normalize(chord: HoldChord) -> HoldChord {
    let ChordKey::Char(ch) = chord.key else {
        return chord;
    };
    if let Some(&(_, base)) = SHIFTED.iter().find(|(shifted, _)| *shifted == ch) {
        return HoldChord {
            key: ChordKey::Char(base),
            mods: ChordMods {
                shift: true,
                ..chord.mods
            },
            ctrl: chord.ctrl,
        };
    }
    HoldChord {
        key: ChordKey::Char(ch.to_ascii_lowercase()),
        ..chord
    }
}

/// Parse a hold shortcut (`Ctrl+Space`, `Mod+Shift+M`, `Alt+F2`). `Ctrl` is the Control key on
/// every platform; `Mod`/`Cmd` is the platform primary modifier (Command on macOS, Control
/// elsewhere).
pub(crate) fn parse(text: &str) -> Result<HoldChord, String> {
    parse_for(text, cfg!(target_os = "macos"))
}

fn parse_for(text: &str, mac: bool) -> Result<HoldChord, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("empty shortcut".to_owned());
    }
    let mut mods = ChordMods::default();
    let mut ctrl = false;
    let (head, key_part) = match text.strip_suffix('+') {
        Some(rest) if rest.is_empty() || rest.ends_with('+') => {
            (rest.strip_suffix('+').unwrap_or(rest), "+")
        }
        _ => match text.rsplit_once('+') {
            Some((head, key)) => (head, key),
            None => ("", text),
        },
    };
    for token in head.split('+').filter(|token| !token.is_empty()) {
        match token.to_ascii_lowercase().as_str() {
            "mod" | "cmd" | "command" | "meta" => mods.cmd = true,
            "ctrl" | "control" => {
                if mac {
                    ctrl = true;
                } else {
                    mods.cmd = true;
                }
            }
            "alt" | "option" | "opt" => mods.alt = true,
            "shift" => mods.shift = true,
            other => return Err(format!("unknown modifier `{other}`")),
        }
    }
    if !(mods.cmd || ctrl) {
        return Err("a hold shortcut needs Ctrl or Mod".to_owned());
    }
    let key = parse_key(key_part)?;
    Ok(normalize(HoldChord { key, mods, ctrl }))
}

fn parse_key(text: &str) -> Result<ChordKey, String> {
    let mut chars = text.chars();
    if let (Some(ch), None) = (chars.next(), chars.next()) {
        return if ch.is_ascii() && !ch.is_ascii_control() {
            Ok(ChordKey::Char(ch))
        } else {
            Err(format!("unsupported key `{text}`"))
        };
    }
    let lower = text.to_ascii_lowercase();
    if let Some(&(_, ch)) = KEY_NAMES.iter().find(|(name, _)| *name == lower) {
        return Ok(ChordKey::Char(ch));
    }
    if lower == "plus" {
        return Ok(ChordKey::Char('+'));
    }
    if let Some(number) = lower.strip_prefix('f')
        && let Ok(n) = number.parse::<u8>()
        && (1..=12).contains(&n)
    {
        return Ok(ChordKey::F(n));
    }
    Ok(match lower.as_str() {
        "left" | "arrowleft" => ChordKey::Left,
        "right" | "arrowright" => ChordKey::Right,
        "up" | "arrowup" => ChordKey::Up,
        "down" | "arrowdown" => ChordKey::Down,
        "home" => ChordKey::Home,
        "end" => ChordKey::End,
        "pageup" => ChordKey::PageUp,
        "pagedown" => ChordKey::PageDown,
        "backspace" => ChordKey::Backspace,
        "delete" | "del" => ChordKey::Delete,
        "enter" | "return" => ChordKey::Enter,
        "insert" => ChordKey::Insert,
        _ => return Err(format!("unknown key `{text}`")),
    })
}

fn key_name(key: ChordKey) -> String {
    match key {
        ChordKey::Char(' ') => "Space".to_owned(),
        ChordKey::Char(ch) => ch.to_ascii_uppercase().to_string(),
        ChordKey::Left => "Left".to_owned(),
        ChordKey::Right => "Right".to_owned(),
        ChordKey::Up => "Up".to_owned(),
        ChordKey::Down => "Down".to_owned(),
        ChordKey::Home => "Home".to_owned(),
        ChordKey::End => "End".to_owned(),
        ChordKey::PageUp => "PageUp".to_owned(),
        ChordKey::PageDown => "PageDown".to_owned(),
        ChordKey::Backspace => "Backspace".to_owned(),
        ChordKey::Delete => "Delete".to_owned(),
        ChordKey::Enter => "Enter".to_owned(),
        ChordKey::Insert => "Insert".to_owned(),
        ChordKey::F(n) => format!("F{n}"),
    }
}

/// Text stored in `keybindings.json`: `Ctrl+Space`, `Mod+Alt+Space`.
pub(crate) fn to_text(chord: HoldChord) -> String {
    let mut out = String::new();
    if chord.ctrl {
        out.push_str("Ctrl+");
    }
    if chord.mods.cmd {
        if !chord.ctrl && !cfg!(target_os = "macos") {
            out.push_str("Ctrl+");
        } else {
            out.push_str("Mod+");
        }
    }
    if chord.mods.alt {
        out.push_str("Alt+");
    }
    if chord.mods.shift {
        out.push_str("Shift+");
    }
    out.push_str(&key_name(chord.key));
    out
}

fn key_label(key: ChordKey) -> String {
    key_name(key)
}

/// Key caps shown to the user: `["⌃", "Space"]` on macOS, `["Ctrl", "Space"]` elsewhere.
pub(crate) fn display_parts(chord: HoldChord, mac: bool) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    if chord.ctrl {
        parts.push(if mac { "\u{2303}" } else { "Ctrl" }.to_owned());
    }
    if chord.mods.cmd {
        parts.push(if mac { "\u{2318}" } else { "Ctrl" }.to_owned());
    }
    if chord.mods.alt {
        parts.push(if mac { "\u{2325}" } else { "Alt" }.to_owned());
    }
    if chord.mods.shift {
        parts.push(if mac { "\u{21e7}" } else { "Shift" }.to_owned());
    }
    parts.push(key_label(chord.key));
    parts
}

/// Text shown to the user: `⌃Space` on macOS, `Ctrl+Space` elsewhere.
pub(crate) fn display(chord: HoldChord, mac: bool) -> String {
    display_parts(chord, mac).join(if mac { "" } else { "+" })
}

/// Whether a pressed hold combination fires a stored binding.
pub(crate) fn matches(binding: HoldChord, pressed: HoldChord) -> bool {
    let (binding, pressed) = (normalize(binding), normalize(pressed));
    binding.key == pressed.key && binding.mods == pressed.mods && binding.ctrl == pressed.ctrl
}

/// Whether a hold binding collides with a keymap chord (same key and modifiers on this platform).
pub(crate) fn overlaps_chord(hold: HoldChord, chord: Chord, mac: bool) -> bool {
    let hold = normalize(hold);
    if hold.ctrl && mac {
        // Keymap chords never carry explicit Control on macOS.
        return false;
    }
    let chord = super::super::keymap::normalize_chord(chord);
    chord.key == hold.key && chord.mods == hold.mods
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mac_ctrl_space() -> HoldChord {
        HoldChord {
            key: ChordKey::Char(' '),
            mods: ChordMods::default(),
            ctrl: true,
        }
    }

    fn other_ctrl_space() -> HoldChord {
        HoldChord {
            key: ChordKey::Char(' '),
            mods: ChordMods {
                cmd: true,
                ..ChordMods::default()
            },
            ctrl: false,
        }
    }

    #[test]
    fn ctrl_space_parses_per_platform_and_round_trips() {
        assert_eq!(parse_for("Ctrl+Space", true), Ok(mac_ctrl_space()));
        assert_eq!(parse_for("ctrl+space", true), Ok(mac_ctrl_space()));
        assert_eq!(parse_for("Ctrl+Space", false), Ok(other_ctrl_space()));
        assert_eq!(
            parse_for("Mod+Space", true).ok().map(|c| c.mods.cmd),
            Some(true)
        );
        assert_ne!(parse_for("Ctrl+Space", true), parse_for("Mod+Space", true));
        assert!(parse_for("Space", true).is_err());
        assert!(parse_for("Shift+A", true).is_err());
        assert_eq!(to_text(mac_ctrl_space()), "Ctrl+Space");
        let other_text = if cfg!(target_os = "macos") {
            "Mod+Space"
        } else {
            "Ctrl+Space"
        };
        assert_eq!(to_text(other_ctrl_space()), other_text);
        assert_eq!(
            parse_for(&to_text(mac_ctrl_space()), true),
            Ok(mac_ctrl_space())
        );
        assert_eq!(
            parse_for(&to_text(other_ctrl_space()), false),
            Ok(other_ctrl_space())
        );
        let current = parse("Ctrl+Space").expect("current platform");
        assert_eq!(parse(&to_text(current)), Ok(current));
        assert_eq!(display_parts(mac_ctrl_space(), true), ["\u{2303}", "Space"]);
        assert_eq!(display_parts(other_ctrl_space(), false), ["Ctrl", "Space"]);
        assert_eq!(display(mac_ctrl_space(), true), "\u{2303}Space");
        assert_eq!(display(other_ctrl_space(), false), "Ctrl+Space");
    }

    #[test]
    fn shift_folding_and_matching_are_layout_tolerant() {
        let binding = parse_for("Mod+Shift+]", false).expect("binding");
        let pressed = HoldChord {
            key: ChordKey::Char('}'),
            mods: ChordMods {
                shift: true,
                cmd: true,
                ..ChordMods::default()
            },
            ctrl: false,
        };
        assert!(matches(binding, pressed));
        assert!(!matches(binding, other_ctrl_space()));
    }

    #[test]
    fn hold_conflicts_with_chords_only_when_modifiers_can_be_the_same() {
        let space = Chord {
            key: ChordKey::Char(' '),
            mods: ChordMods {
                cmd: true,
                ..ChordMods::default()
            },
        };
        assert!(overlaps_chord(other_ctrl_space(), space, false));
        assert!(!overlaps_chord(mac_ctrl_space(), space, true));
        assert!(overlaps_chord(
            parse_for("Mod+Space", true).expect("cmd space"),
            space,
            true
        ));
    }
}
