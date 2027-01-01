//! No message spells out a chord that the keymap binds. The person can change a binding, and a
//! message that names it then sends them to another command: pass the chord in as an argument.

use lumen_i18n::{Language, catalog};
use lumen_keymap::table::{ACTIONS, Kind};
use std::collections::BTreeSet;

/// Ids whose text is not a shortcut of Lumen.
const NOT_LUMEN_SHORTCUTS: &[&str] = &[
    // Control-C is the byte that stops a program in the terminal.
    "overlay.agent_command.body",
    // The composer sends with this key; it is not one of the keymap's commands.
    "chat.composer.queue_hint",
];

/// The ways a text can write `chord` ("Mod+Shift+M").
fn spellings(chord: &str) -> Vec<String> {
    let parts: Vec<&str> = chord.split('+').collect();
    let Some((key, modifiers)) = parts.split_last() else {
        return Vec::new();
    };
    if modifiers.is_empty() || key.is_empty() {
        return Vec::new();
    }
    let mut heads = vec![String::new()];
    let mut symbols = String::new();
    for modifier in modifiers {
        let names: &[&str] = match *modifier {
            "Mod" => &["Mod", "Ctrl", "Strg", "Cmd", "Cmd/Ctrl", "Ctrl/Cmd"],
            "Alt" => &["Alt", "Option"],
            "Shift" => &["Shift", "Umschalt", "Maj"],
            "Ctrl" => &["Ctrl", "Strg"],
            "Meta" => &["Cmd"],
            _ => return Vec::new(),
        };
        heads = heads
            .iter()
            .flat_map(|head| names.iter().map(move |name| format!("{head}{name}+")))
            .collect();
        symbols.push(match *modifier {
            "Mod" | "Meta" => '⌘',
            "Shift" => '⇧',
            "Alt" => '⌥',
            _ => '⌃',
        });
    }
    let mut found: Vec<String> = heads.iter().map(|head| format!("{head}{key}")).collect();
    // Terminal hints build the modifier from an argument and spell the key.
    if modifiers == ["Mod"]
        && (key.len() > 1 || key.chars().all(|c| c.is_ascii_alphanumeric() || c == '.'))
    {
        found.push(format!("{{key}}{key}"));
    }
    let reversed: String = symbols.chars().rev().collect();
    found.push(format!("{symbols}{key}"));
    found.push(format!("{reversed}{key}"));
    found
}

/// `text` holds `spelling` as a whole chord, not as the start of a longer one.
fn names(text: &str, spelling: &str) -> bool {
    text.match_indices(spelling).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + spelling.len()..].chars().next();
        !before
            .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '⌘' | '⇧' | '⌥' | '⌃'))
            && !after.is_some_and(|c| c.is_ascii_alphanumeric())
    })
}

#[test]
fn no_message_names_a_bound_chord() {
    // Fixed rows cannot change, so a text that names one stays true.
    let bound: BTreeSet<(String, &str)> = ACTIONS
        .iter()
        .filter(|def| def.kind == Kind::Bindable)
        .flat_map(|def| def.mac.iter().chain(def.other).map(|chord| (chord, def.id)))
        .flat_map(|(chord, id)| spellings(chord).into_iter().map(move |s| (s, id)))
        .collect();
    let mut found = BTreeSet::new();
    for message in catalog() {
        if NOT_LUMEN_SHORTCUTS.contains(&message.id) {
            continue;
        }
        let texts = Language::ALL
            .iter()
            .filter_map(|language| language.translation(message.id))
            .chain([message.source]);
        for text in texts {
            for (spelling, action) in &bound {
                if names(text, spelling) {
                    found.insert(format!("{}: {spelling} is bound to {action}", message.id));
                }
            }
        }
    }
    assert!(
        found.is_empty(),
        "{} message(s) name a chord of the keymap; pass it as an argument:\n{}",
        found.len(),
        found.into_iter().collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn a_chord_is_matched_whole() {
    assert!(spellings("Mod+Shift+M").contains(&"Ctrl+Shift+M".to_owned()));
    assert!(names("Dictate (Ctrl+Shift+M)", "Ctrl+Shift+M"));
    assert!(!names("Press Ctrl+Shift+M", "Shift+M"));
    assert!(!names("Ctrl+Enter", "Ctrl+E"));
}
