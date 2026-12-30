//! Chord text: parsing (`Mod+Shift+T`), canonical form and platform display (`⌘⇧T`, `Ctrl+Shift+T`).
//!
//! `Mod` is the platform primary modifier (Command on macOS, Control elsewhere), the same one
//! [`ChordMods::cmd`] carries, so one stored chord means the right key everywhere.

use crate::{Chord, ChordKey, ChordMods};

/// US-layout pairs of (shifted symbol, key without shift).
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

/// Names accepted for punctuation keys, besides the character itself.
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

/// The canonical form of a chord: letters lowercase, a shifted symbol folded into its base key
/// plus `shift` (`Cmd+{` becomes `Cmd+Shift+[`), so a chord compares equal however the layout
/// reported it.
#[must_use]
pub fn normalize(chord: Chord) -> Chord {
    let ChordKey::Char(ch) = chord.key else {
        return chord;
    };
    if let Some(&(_, base)) = SHIFTED.iter().find(|(shifted, _)| *shifted == ch) {
        return Chord {
            key: ChordKey::Char(base),
            mods: ChordMods {
                shift: true,
                ..chord.mods
            },
        };
    }
    Chord {
        key: ChordKey::Char(ch.to_ascii_lowercase()),
        mods: chord.mods,
    }
}

/// Parse `Mod+Shift+T`, `Alt+Up`, `Mod+Alt+BracketLeft`, `Mod++`. Modifiers and names are
/// case-insensitive; a chord needs at least one modifier (plain keys are text).
pub fn parse(text: &str) -> Result<Chord, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("empty chord".to_owned());
    }
    let mut mods = ChordMods::default();
    let (head, key_part) = match text.strip_suffix('+') {
        // `Mod++`: the key is the plus sign itself.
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
            "mod" | "cmd" | "command" | "ctrl" | "control" | "meta" => mods.cmd = true,
            "alt" | "option" | "opt" => mods.alt = true,
            "shift" => mods.shift = true,
            other => return Err(format!("unknown modifier `{other}`")),
        }
    }
    let key = parse_key(key_part)?;
    let chord = normalize(Chord { key, mods });
    let named = !matches!(chord.key, ChordKey::Char(_));
    if !chord.mods.cmd
        && !(named && (chord.mods.alt || chord.mods.shift))
        && !function_key(chord.key)
    {
        return Err("a shortcut needs Mod (or Alt/Shift with a named key)".to_owned());
    }
    Ok(chord)
}

fn function_key(key: ChordKey) -> bool {
    matches!(key, ChordKey::F(_))
}

/// A key as the keybindings file names it: one ASCII character or a key name.
///
/// # Errors
/// A sentence naming the unsupported or unknown key.
pub fn parse_key(text: &str) -> Result<ChordKey, String> {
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

/// Key name as stored in the file: the character, or a name `parse` reads back.
#[must_use]
pub fn key_name(key: ChordKey) -> String {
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

/// Portable text stored in the keybindings file: `Mod+Alt+Shift+T`.
#[must_use]
pub fn to_text(chord: Chord) -> String {
    let mut out = String::new();
    if chord.mods.cmd {
        out.push_str("Mod+");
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

/// Glyph or short word shown for the key itself.
fn key_label(key: ChordKey, mac: bool) -> String {
    match key {
        ChordKey::Left if mac => "\u{2190}".to_owned(),
        ChordKey::Right if mac => "\u{2192}".to_owned(),
        ChordKey::Up if mac => "\u{2191}".to_owned(),
        ChordKey::Down if mac => "\u{2193}".to_owned(),
        ChordKey::Backspace if mac => "\u{232b}".to_owned(),
        ChordKey::Delete if mac => "\u{2326}".to_owned(),
        ChordKey::Enter if mac => "\u{21a9}".to_owned(),
        other => key_name(other),
    }
}

/// The key caps of a chord: `["\u{2318}", "\u{21e7}", "T"]` on macOS, `["Ctrl", "Shift", "T"]`
/// elsewhere.
#[must_use]
pub fn display_parts(chord: Chord, mac: bool) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    if chord.mods.cmd {
        parts.push(if mac { "\u{2318}" } else { "Ctrl" }.to_owned());
    }
    if chord.mods.alt {
        parts.push(if mac { "\u{2325}" } else { "Alt" }.to_owned());
    }
    if chord.mods.shift {
        parts.push(if mac { "\u{21e7}" } else { "Shift" }.to_owned());
    }
    parts.push(key_label(chord.key, mac));
    parts
}

/// Text shown to the user: `\u{2318}\u{21e7}T` on macOS, `Ctrl+Shift+T` elsewhere.
#[must_use]
pub fn display(chord: Chord, mac: bool) -> String {
    display_parts(chord, mac).join(if mac { "" } else { "+" })
}

/// Whether `pressed` fires a binding stored as `binding`. A digit binding stands for 1 to 9.
#[must_use]
pub fn matches(binding: Chord, pressed: Chord, digit_range: bool) -> bool {
    let pressed = normalize(pressed);
    if binding.mods != pressed.mods {
        return false;
    }
    match (binding.key, pressed.key) {
        (ChordKey::Char(a), ChordKey::Char(b)) if digit_range => {
            a.is_ascii_digit() && b.is_ascii_digit() && b != '0'
        }
        (a, b) => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn randomized_chord_texts_parse_without_panics_and_round_trip() {
        let alphabet: Vec<char> = "ModShiftAltCtrl+F1234567890[]{}<>?/\\+-=.,'\"é\u{1b}"
            .chars()
            .collect();
        let mut state = 0x1234_5678_9abc_def0_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let started = std::time::Instant::now();
        for _ in 0..3_000 {
            let len = (next() % 24) as usize;
            let input: String = (0..len)
                .map(|_| alphabet[(next() as usize) % alphabet.len()])
                .collect();
            if let Ok(chord) = parse(&input) {
                let text = to_text(chord);
                let again = parse(&text);
                assert_eq!(again, Ok(chord), "round trip for {input:?} -> {text:?}");
            }
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }
}
