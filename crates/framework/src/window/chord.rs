//! Modifier-carrying key chords (`AppSpec::on_chord`).
//!
//! `KeyInput` has no modifiers. A chord is offered to the app first; when the
//! app returns `false` (or has no `on_chord`) the key takes the historic
//! `KeyInput` path unchanged. The platform primary modifier (Command on
//! macOS, Control elsewhere) is decided here and nowhere else.

use crate::input::{Chord, ChordKey, ChordMods, RawChord};
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};

/// Modifier flags with the platform primary modifier mapped to `cmd`.
pub(super) fn mods_from_state(modifiers: ModifiersState, mac: bool) -> ChordMods {
    ChordMods {
        shift: modifiers.shift_key(),
        alt: modifiers.alt_key(),
        cmd: if mac {
            modifiers.super_key()
        } else {
            modifiers.control_key()
        },
    }
}

/// Build the chord for a key press, or `None` when the press is plain text /
/// a plain navigation key that needs no chord.
///
/// - Named keys (arrows, Home/End, Page, Backspace, Delete, Enter) form a
///   chord with any of Shift / Alt / primary held.
/// - Character keys form a chord only with the primary modifier (Alt+letter
///   and Shift+letter are text), optionally with Shift/Alt.
/// - macOS: Control is a separate emacs-style modifier and never a chord
///   here. Windows/Linux: Super is the OS key (never a chord) and Ctrl+Alt is
///   AltGr text input.
pub(super) fn chord_for(
    logical: &Key,
    physical: &PhysicalKey,
    modifiers: ModifiersState,
    mac: bool,
) -> Option<Chord> {
    let shift = modifiers.shift_key();
    let alt = modifiers.alt_key();
    let ctrl = modifiers.control_key();
    let sup = modifiers.super_key();
    let cmd = if mac {
        if ctrl {
            return None;
        }
        sup
    } else {
        if sup || (ctrl && alt) {
            return None;
        }
        ctrl
    };
    let mods = ChordMods { shift, alt, cmd };
    if !(shift || alt || cmd) {
        return None;
    }
    if let Some(key) = named_chord_key(logical, physical) {
        return Some(Chord { key, mods });
    }
    if cmd && let Some(ch) = chord_char(logical, physical) {
        return Some(Chord {
            key: ChordKey::Char(ch),
            mods,
        });
    }
    None
}

pub(super) fn named_chord_key(logical: &Key, physical: &PhysicalKey) -> Option<ChordKey> {
    if let Key::Named(named) = logical {
        return Some(match named {
            NamedKey::ArrowLeft => ChordKey::Left,
            NamedKey::ArrowRight => ChordKey::Right,
            NamedKey::ArrowUp => ChordKey::Up,
            NamedKey::ArrowDown => ChordKey::Down,
            NamedKey::Home => ChordKey::Home,
            NamedKey::End => ChordKey::End,
            NamedKey::PageUp => ChordKey::PageUp,
            NamedKey::PageDown => ChordKey::PageDown,
            NamedKey::Backspace => ChordKey::Backspace,
            NamedKey::Delete => ChordKey::Delete,
            NamedKey::Enter => ChordKey::Enter,
            NamedKey::Insert => ChordKey::Insert,
            other => return function_key(other).map(ChordKey::F),
        });
    }
    match physical {
        PhysicalKey::Code(KeyCode::Enter | KeyCode::NumpadEnter) => Some(ChordKey::Enter),
        _ => None,
    }
}

/// `1..=12` for `F1`..`F12`.
fn function_key(key: &NamedKey) -> Option<u8> {
    Some(match key {
        NamedKey::F1 => 1,
        NamedKey::F2 => 2,
        NamedKey::F3 => 3,
        NamedKey::F4 => 4,
        NamedKey::F5 => 5,
        NamedKey::F6 => 6,
        NamedKey::F7 => 7,
        NamedKey::F8 => 8,
        NamedKey::F9 => 9,
        NamedKey::F10 => 10,
        NamedKey::F11 => 11,
        NamedKey::F12 => 12,
        _ => return None,
    })
}

/// The chord a terminal-style app gets (see [`RawChord`]), or `None` when the
/// press is ordinary text or a key the regular paths own.
pub(super) fn raw_chord_for(
    logical: &Key,
    physical: &PhysicalKey,
    modifiers: ModifiersState,
    mac: bool,
) -> Option<RawChord> {
    let (shift, alt, ctrl) = (
        modifiers.shift_key(),
        modifiers.alt_key(),
        modifiers.control_key(),
    );
    let sup = modifiers.super_key();
    // Windows/Linux: Super belongs to the OS, Ctrl+Alt is AltGr text.
    if !mac && (sup || (ctrl && alt)) {
        return None;
    }
    let cmd = mac && sup;
    let mods = ChordMods { shift, alt, cmd };
    let named = named_chord_key(logical, physical);
    let key = match named {
        Some(key @ (ChordKey::F(_) | ChordKey::Insert)) => key,
        Some(key) if ctrl => key,
        Some(_) => return None,
        None if ctrl && shift && !alt => ChordKey::Char(chord_char(logical, physical)?),
        // Option+letter is composed text (å) on macOS: use the physical key so
        // the app can treat Alt as Meta. Elsewhere the logical letter is right.
        None if alt && !ctrl && !cmd => {
            let letter = if mac {
                physical_char(physical)?
            } else {
                chord_char(logical, physical)?
            };
            ChordKey::Char(letter)
        }
        None => return None,
    };
    Some(RawChord { key, mods, ctrl })
}

/// The character a physical key prints on a US layout (lowercase).
fn physical_char(physical: &PhysicalKey) -> Option<char> {
    chord_char(
        &Key::Unidentified(winit::keyboard::NativeKey::Unidentified),
        physical,
    )
}

/// Lowercase ASCII character of the key: the logical character first (so
/// non-QWERTY layouts keep their printed shortcut), the physical letter /
/// digit for layouts that type non-ASCII.
pub(super) fn chord_char(logical: &Key, physical: &PhysicalKey) -> Option<char> {
    if let Key::Character(value) = logical {
        let mut chars = value.chars();
        if let (Some(ch), None) = (chars.next(), chars.next())
            && ch.is_ascii()
            && !ch.is_ascii_control()
        {
            return Some(ch.to_ascii_lowercase());
        }
    }
    let PhysicalKey::Code(code) = physical else {
        return None;
    };
    Some(match code {
        KeyCode::KeyA => 'a',
        KeyCode::KeyB => 'b',
        KeyCode::KeyC => 'c',
        KeyCode::KeyD => 'd',
        KeyCode::KeyE => 'e',
        KeyCode::KeyF => 'f',
        KeyCode::KeyG => 'g',
        KeyCode::KeyH => 'h',
        KeyCode::KeyI => 'i',
        KeyCode::KeyJ => 'j',
        KeyCode::KeyK => 'k',
        KeyCode::KeyL => 'l',
        KeyCode::KeyM => 'm',
        KeyCode::KeyN => 'n',
        KeyCode::KeyO => 'o',
        KeyCode::KeyP => 'p',
        KeyCode::KeyQ => 'q',
        KeyCode::KeyR => 'r',
        KeyCode::KeyS => 's',
        KeyCode::KeyT => 't',
        KeyCode::KeyU => 'u',
        KeyCode::KeyV => 'v',
        KeyCode::KeyW => 'w',
        KeyCode::KeyX => 'x',
        KeyCode::KeyY => 'y',
        KeyCode::KeyZ => 'z',
        KeyCode::Digit0 => '0',
        KeyCode::Digit1 => '1',
        KeyCode::Digit2 => '2',
        KeyCode::Digit3 => '3',
        KeyCode::Digit4 => '4',
        KeyCode::Digit5 => '5',
        KeyCode::Digit6 => '6',
        KeyCode::Digit7 => '7',
        KeyCode::Digit8 => '8',
        KeyCode::Digit9 => '9',
        KeyCode::Comma => ',',
        KeyCode::Period => '.',
        KeyCode::Slash => '/',
        KeyCode::Minus => '-',
        KeyCode::Equal => '=',
        KeyCode::BracketLeft => '[',
        KeyCode::BracketRight => ']',
        KeyCode::Backslash => '\\',
        KeyCode::Semicolon => ';',
        KeyCode::Quote => '\'',
        KeyCode::Backquote => '`',
        _ => return None,
    })
}

/// Whether a chord should be skipped while a key auto-repeats: held character
/// chords (Cmd+S) fire once, navigation/deletion chords repeat.
pub(super) fn chord_repeats(chord: &Chord) -> bool {
    !matches!(chord.key, ChordKey::Char(_) | ChordKey::Enter)
}

impl<S: 'static> super::WindowState<S> {
    /// Key flags for the current runtime/app state.
    pub(super) fn key_flags(&self, repeat: bool) -> super::keys::KeyFlags {
        let wants = |callback: Option<fn(&S) -> bool>| {
            callback.is_some_and(|wants| wants(self.runtime.state()))
        };
        super::keys::KeyFlags {
            ignore_super: !cfg!(target_os = "macos"),
            raw_tab: wants(self.wants_raw_tab),
            raw_ctrl: wants(self.wants_raw_ctrl),
            raw_escape: wants(self.wants_raw_escape),
            // A focused text input consumes keys even in an app without `on_key`.
            on_key: self.on_key.is_some() || self.runtime.focused_input().is_some(),
            focus_visible: self.runtime.focus_visible(),
            focused_has_key: self.runtime.focused_key().is_some(),
            // A text-role target or an app that says it is editing owns
            // Space/Enter/Escape (see `AppSpec::wants_text_input`).
            focused_is_text: wants(self.wants_text_input)
                || self
                    .runtime
                    .focused_key()
                    .and_then(|key| super::pointer::role_for_key(self.runtime.scene(), key))
                    .is_some_and(super::pointer::is_text_role),
            repeat,
        }
    }

    /// Offer a key press to `on_raw_chord` (terminal-style apps; only while
    /// `wants_raw_ctrl`). True when the app consumed it.
    pub(super) fn dispatch_raw_chord(&mut self, logical: &Key, physical: &PhysicalKey) -> bool {
        let Some(on_raw_chord) = self.on_raw_chord else {
            return false;
        };
        let raw = self
            .wants_raw_ctrl
            .is_some_and(|wants| wants(self.runtime.state()));
        if !raw {
            return false;
        }
        let Some(chord) =
            raw_chord_for(logical, physical, self.modifiers, cfg!(target_os = "macos"))
        else {
            return false;
        };
        let handled = on_raw_chord(self.runtime.state_mut_clean(), chord);
        if handled {
            self.runtime.mark_dirty();
            self.window.request_redraw();
            self.apply_window_commands();
        }
        handled
    }

    /// Menu key / Shift+F10: the context menu of the focused element. True when opened.
    pub(super) fn dispatch_context_key(&mut self, logical: &Key, repeat: bool) -> bool {
        if repeat || !crate::context_key::is_context_menu_key(logical, self.modifiers) {
            return false;
        }
        let callbacks = crate::context_key::ContextKey {
            on_context: self.on_context,
            on_keyboard_context: self.on_keyboard_context,
            on_key: self.on_key,
            caret: self.ime_cursor_area,
        };
        let handled = crate::context_key::open(&mut self.runtime, &callbacks);
        if handled {
            self.sync_focus_callback();
            self.window.request_redraw();
            self.apply_window_commands();
        }
        handled
    }

    /// Offer a key press to the focused text input, then `on_chord`. True when handled.
    pub(super) fn dispatch_chord(
        &mut self,
        logical: &Key,
        physical: &PhysicalKey,
        repeat: bool,
    ) -> bool {
        if self.runtime.focused_input().is_some()
            && let Some(chord) =
                chord_for(logical, physical, self.modifiers, cfg!(target_os = "macos"))
            && self.runtime.input_chord(chord)
        {
            self.runtime.mark_dirty();
            self.window.request_redraw();
            return true;
        }
        self.dispatch_app_chord(logical, physical, repeat)
    }

    fn dispatch_app_chord(&mut self, logical: &Key, physical: &PhysicalKey, repeat: bool) -> bool {
        let Some(on_chord) = self.on_chord else {
            return false;
        };
        let raw_ctrl = self
            .wants_raw_ctrl
            .is_some_and(|wants| wants(self.runtime.state()));
        let mods = self.modifiers;
        // Terminal mode: Ctrl+letter is a control byte, not a chord.
        if raw_ctrl && mods.control_key() && !cfg!(target_os = "macos") {
            return false;
        }
        let Some(chord) = chord_for(logical, physical, mods, cfg!(target_os = "macos")) else {
            return false;
        };
        if repeat && !chord_repeats(&chord) {
            // Auto-repeat of a one-shot chord (Cmd+S) is not offered again;
            // the plain path decides (it ignores repeated Cmd chords).
            return false;
        }
        let handled = on_chord(self.runtime.state_mut_clean(), chord);
        if handled {
            self.runtime.mark_dirty();
            self.window.request_redraw();
            self.apply_window_commands();
        }
        handled
    }
}
