use crate::input::{ChordKey, ChordMods, HoldChord};
use crate::window::WindowState;
use crate::window::pointer::ime_area_for_focus;
use crate::{KeyInput, window::chord};
use winit::dpi::LogicalSize;
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};

/// A clipboard paste on its own: text goes in directly, an image-only clipboard reaches the app
/// as `Paste` so it can read an image without changing the text path.
fn paste_input(text: Option<String>) -> Option<KeyInput> {
    match text {
        Some(text) if !text.is_empty() => Some(KeyInput::Text(text)),
        Some(_) => None,
        None => Some(KeyInput::Paste),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hold_chord_separates_control_from_the_primary_modifier() {
        let space = PhysicalKey::Code(KeyCode::Space);
        let logical = Key::Named(NamedKey::Space);
        let ctrl_only = ModifiersState::CONTROL;
        let mac = hold_chord_for(&logical, &space, ctrl_only, true)
            .expect("Ctrl+Space on macOS is a hold chord");
        assert_eq!(mac.key, ChordKey::Char(' '));
        assert!(mac.ctrl && !mac.mods.cmd);
        let other = hold_chord_for(&logical, &space, ctrl_only, false)
            .expect("Ctrl+Space elsewhere is a hold chord");
        assert_eq!(other.key, ChordKey::Char(' '));
        assert!(other.mods.cmd && !other.ctrl);
        assert_eq!(mac_norm(&mac), other_norm(&other));
        let shift_a = Key::Character("A".into());
        let key_a = PhysicalKey::Code(KeyCode::KeyA);
        assert!(hold_chord_for(&shift_a, &key_a, ModifiersState::SHIFT, true).is_none());
        assert!(
            hold_chord_for(
                &Key::Named(NamedKey::Control),
                &PhysicalKey::Code(KeyCode::ControlLeft),
                ctrl_only,
                true
            )
            .is_none()
        );
        let cmd_space = hold_chord_for(&logical, &space, ModifiersState::SUPER, true)
            .expect("Cmd+Space on macOS");
        assert!(cmd_space.mods.cmd && !cmd_space.ctrl);
        assert_ne!(cmd_space, mac);
    }

    fn mac_norm(chord: &HoldChord) -> (ChordKey, bool) {
        (chord.key, chord.ctrl)
    }

    fn other_norm(chord: &HoldChord) -> (ChordKey, bool) {
        (chord.key, chord.mods.cmd)
    }

    #[test]
    fn clipboard_text_becomes_text_and_an_empty_text_clipboard_stays_paste() {
        assert_eq!(
            paste_input(Some("hello".to_string())),
            Some(KeyInput::Text("hello".to_string()))
        );
        assert_eq!(paste_input(None), Some(KeyInput::Paste));
        assert_eq!(paste_input(Some(String::new())), None);
    }
}

impl<S: 'static> WindowState<S> {
    /// Deliver a hold-style press for a modified key (press-and-hold actions). Plain keys,
    /// bare modifiers and chords without a primary/Control modifier are not hold candidates.
    pub(super) fn hold_press(&mut self, event: &winit::event::KeyEvent) {
        if event.repeat {
            return;
        }
        if let Some(chord) = hold_chord_for(
            &event.logical_key,
            &event.physical_key,
            self.modifiers,
            cfg!(target_os = "macos"),
        ) {
            self.hold_key_down = true;
            self.deliver_key(KeyInput::HoldPressed(chord));
        }
    }

    /// End a delivered hold press on any key release or focus loss (one release per press).
    pub(super) fn hold_release(&mut self) {
        if self.hold_key_down {
            self.hold_key_down = false;
            self.deliver_key(KeyInput::HoldReleased);
        }
    }

    pub(super) fn deliver_key(&mut self, key: KeyInput) {
        // A focused text input (`El::text_input`) takes editing keys first.
        if self.runtime.input_key(&key) {
            self.runtime.mark_dirty();
            self.window.request_redraw();
            return;
        }
        if let Some(on_key) = self.on_key {
            on_key(self.runtime.state_mut_clean(), key);
            self.runtime.mark_dirty();
            self.window.request_redraw();
        }
        self.apply_window_commands();
    }

    pub(super) fn paste_clipboard(&mut self) {
        if self.on_key.is_none() && self.runtime.focused_input().is_none() {
            return;
        }
        if let Some(key) = paste_input(lumen_input::clipboard_text()) {
            self.deliver_key(key);
        }
    }

    /// Tell the platform where the caret is (candidate window anchor): the
    /// focused text input's caret, else the app's own report, else the
    /// focused text widget's box. When `wants_ime` is false the IME is off and
    /// no candidate area is sent.
    pub(super) fn sync_ime_area(&mut self) {
        self.sync_ime_allowed();
        let wanted = self
            .wants_ime
            .is_none_or(|wants| wants(self.runtime.state()));
        let area = ime_area(
            wanted,
            self.runtime.ime_cursor_area(),
            self.ime_cursor_area
                .and_then(|callback| callback(self.runtime.state())),
            ime_area_for_focus(self.runtime.scene(), self.runtime.focused_key()),
        );
        let key = area.map(|r| (r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits()));
        if self.last_ime_area == key {
            return;
        }
        self.last_ime_area = key;
        if let Some(rect) = area {
            self.window.set_ime_cursor_area(
                winit::dpi::LogicalPosition::new(f64::from(rect.x), f64::from(rect.y)),
                LogicalSize::new(f64::from(rect.w), f64::from(rect.h)),
            );
        }
    }

    /// Switch the OS input method on or off with the app's `wants_ime`.
    fn sync_ime_allowed(&mut self) {
        let wanted = self
            .wants_ime
            .is_none_or(|wants| wants(self.runtime.state()));
        if super::ime::ime_allowed_change(self.ime_allowed, wanted).is_some() {
            self.ime_allowed = wanted;
            self.window.set_ime_allowed(wanted);
            // Allowing the IME again needs the area re-sent (winit forgets it).
            self.last_ime_area = None;
        }
    }

    /// Drain the app's announcement queue into the runtime (one drain per frame).
    pub(super) fn drain_announcements(&mut self) {
        let Some(callback) = self.announce else {
            return;
        };
        let notes = callback(self.runtime.state_mut_clean());
        if notes.is_empty() {
            return;
        }
        for note in notes {
            self.runtime.announce(&note.text, note.assertive);
        }
        self.runtime.mark_dirty();
        self.window.request_redraw();
    }

    /// Apply the app's pending focus request, if any.
    pub(super) fn apply_focus_request(&mut self) {
        let Some(request) = self.focus_request else {
            return;
        };
        match request(self.runtime.state_mut_clean()) {
            Some(crate::FocusRequest::Key(key)) => {
                self.runtime.request_focus(&key);
                self.window.request_redraw();
            }
            Some(crate::FocusRequest::TreeId(id)) => {
                self.runtime.request_focus_id(id);
                self.window.request_redraw();
            }
            Some(crate::FocusRequest::Clear) => {
                self.runtime.clear_focus();
                self.window.request_redraw();
            }
            None => {}
        }
    }

    pub(super) fn sync_focus_callback(&mut self) {
        let current = self.runtime.focused_key().map(str::to_owned);
        if self.last_focus_sent.as_ref() == Some(&current) {
            return;
        }
        self.last_focus_sent = Some(current.clone());
        if let Some(on_focus_change) = self.on_focus_change {
            on_focus_change(self.runtime.state_mut_clean(), current.as_deref());
            self.runtime.mark_dirty();
        }
    }
}

/// The caret area the platform should anchor to, when the app allows IME.
/// `runtime` is the framework text input's caret, `app` the app-drawn caret,
/// `focus` the focused text-role box. Pure: the window host just forwards it.
pub(crate) fn ime_area(
    wanted: bool,
    runtime: Option<lumen_ui::Rect>,
    app: Option<lumen_ui::Rect>,
    focus: Option<lumen_ui::Rect>,
) -> Option<lumen_ui::Rect> {
    wanted.then(|| runtime.or(app).or(focus)).flatten()
}

fn control_letter(logical: &Key) -> Option<u8> {
    if let Key::Character(ch) = logical {
        let bytes = ch.as_bytes();
        if bytes.len() == 1 && bytes[0].is_ascii_alphabetic() {
            return Some(bytes[0].to_ascii_lowercase() & 0x1f);
        }
    }
    None
}

fn physical_control_byte(physical: &PhysicalKey) -> Option<u8> {
    let code = match physical {
        PhysicalKey::Code(code) => code,
        _ => return None,
    };
    Some(match code {
        KeyCode::KeyA => 0x01,
        KeyCode::KeyB => 0x02,
        KeyCode::KeyC => 0x03,
        KeyCode::KeyD => 0x04,
        KeyCode::KeyE => 0x05,
        KeyCode::KeyF => 0x06,
        KeyCode::KeyG => 0x07,
        KeyCode::KeyH => 0x08,
        KeyCode::KeyI => 0x09,
        KeyCode::KeyJ => 0x0a,
        KeyCode::KeyK => 0x0b,
        KeyCode::KeyL => 0x0c,
        KeyCode::KeyM => 0x0d,
        KeyCode::KeyN => 0x0e,
        KeyCode::KeyO => 0x0f,
        KeyCode::KeyP => 0x10,
        KeyCode::KeyQ => 0x11,
        KeyCode::KeyR => 0x12,
        KeyCode::KeyS => 0x13,
        KeyCode::KeyT => 0x14,
        KeyCode::KeyU => 0x15,
        KeyCode::KeyV => 0x16,
        KeyCode::KeyW => 0x17,
        KeyCode::KeyX => 0x18,
        KeyCode::KeyY => 0x19,
        KeyCode::KeyZ => 0x1a,
        KeyCode::Space | KeyCode::Digit2 | KeyCode::Backquote => 0x00,
        KeyCode::Digit3 | KeyCode::BracketLeft => 0x1b,
        KeyCode::Digit4 | KeyCode::Backslash => 0x1c,
        KeyCode::Digit5 | KeyCode::BracketRight => 0x1d,
        KeyCode::Digit6 => 0x1e,
        KeyCode::Digit7 | KeyCode::Minus | KeyCode::Slash => 0x1f,
        KeyCode::Digit8 => 0x7f,
        _ => return None,
    })
}

fn control_byte(physical: &PhysicalKey, logical: &Key) -> Option<u8> {
    if let Some(byte) = control_letter(logical) {
        return Some(byte);
    }
    if let Key::Character(ch) = logical {
        let mut chars = ch.chars();
        if let (Some(ch), None) = (chars.next(), chars.next()) {
            match ch {
                ' ' | '@' | '`' => return Some(0x00),
                '[' => return Some(0x1b),
                '\\' => return Some(0x1c),
                ']' => return Some(0x1d),
                '^' => return Some(0x1e),
                '_' => return Some(0x1f),
                '?' => return Some(0x7f),
                _ => {}
            }
        }
    }
    if matches!(logical, Key::Named(NamedKey::Space)) {
        return Some(0x00);
    }
    physical_control_byte(physical)
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct KeyFlags {
    pub(super) raw_tab: bool,
    pub(super) raw_ctrl: bool,
    pub(super) raw_escape: bool,
    pub(super) on_key: bool,
    pub(super) focus_visible: bool,
    pub(super) focused_has_key: bool,
    pub(super) focused_is_text: bool,
    pub(super) repeat: bool,
    /// Windows/Linux: the Super (Windows) key is an OS/window-manager
    /// modifier, never the app command key. Chords with it are swallowed.
    pub(super) ignore_super: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum KeyCommand {
    Ignore,
    Consumed,
    Exit,
    FocusNavigate { previous: bool, repeat: bool },
    ClearFocus,
    Paste,
    Activate { fallback: Option<KeyInput> },
    Deliver(KeyInput),
}

/// Resolve the letter through the logical key first so non-QWERTY layouts map
/// to their printed shortcut. Fall back to the physical key for non-Latin
/// layouts and dead keys.
fn key_is(logical: &Key, physical: &PhysicalKey, letter: char, code: KeyCode) -> bool {
    if let Key::Character(value) = logical {
        let mut chars = value.chars();
        if let (Some(ch), None) = (chars.next(), chars.next())
            && ch.is_ascii()
        {
            // A printable ASCII character identifies the shortcut directly.
            // Never fall back to a different physical letter: on AZERTY,
            // pressing the key labeled A (physical KeyQ) must not trigger Cmd+Q.
            return ch.eq_ignore_ascii_case(&letter);
        }
    }
    matches!(physical, PhysicalKey::Code(key) if *key == code)
}

fn punctuation_is(
    logical: &Key,
    physical: &PhysicalKey,
    value: &str,
    shifted_value: &str,
    code: KeyCode,
) -> bool {
    if let Key::Character(ch) = logical
        && !ch.is_empty()
        && ch.is_ascii()
    {
        return ch == value || ch == shifted_value;
    }
    matches!(physical, PhysicalKey::Code(key) if *key == code)
}

/// The hold combination for a modified key press, or `None` when the press is plain text, a bare
/// modifier or carries neither the platform primary modifier nor Control (macOS).
pub(super) fn hold_chord_for(
    logical: &Key,
    physical: &PhysicalKey,
    modifiers: ModifiersState,
    mac: bool,
) -> Option<HoldChord> {
    if matches!(
        logical,
        Key::Named(
            NamedKey::Alt
                | NamedKey::AltGraph
                | NamedKey::CapsLock
                | NamedKey::Control
                | NamedKey::Fn
                | NamedKey::FnLock
                | NamedKey::Meta
                | NamedKey::NumLock
                | NamedKey::ScrollLock
                | NamedKey::Shift
                | NamedKey::Super
                | NamedKey::Symbol
                | NamedKey::SymbolLock
                | NamedKey::Hyper
        )
    ) {
        return None;
    }
    let ctrl = modifiers.control_key();
    let sup = modifiers.super_key();
    let alt = modifiers.alt_key();
    let shift = modifiers.shift_key();
    let primary = if mac { sup } else { ctrl };
    let ctrl_flag = mac && ctrl;
    if !(primary || ctrl_flag) {
        return None;
    }
    let key = if matches!(logical, Key::Named(NamedKey::Space))
        || matches!(physical, PhysicalKey::Code(KeyCode::Space))
    {
        Some(ChordKey::Char(' '))
    } else {
        chord::named_chord_key(logical, physical)
            .or_else(|| chord::chord_char(logical, physical).map(ChordKey::Char))
    }?;
    Some(HoldChord {
        key,
        mods: ChordMods {
            shift,
            alt,
            cmd: primary,
        },
        ctrl: ctrl_flag,
    })
}

fn is_modifier_key(logical: &Key) -> bool {
    matches!(
        logical,
        Key::Named(
            NamedKey::Super
                | NamedKey::Meta
                | NamedKey::Control
                | NamedKey::Shift
                | NamedKey::Alt
                | NamedKey::AltGraph
        )
    )
}

fn named_key_is(logical: &Key, physical: &PhysicalKey, named: NamedKey, code: KeyCode) -> bool {
    matches!(logical, Key::Named(key) if *key == named)
        || matches!(physical, PhysicalKey::Code(key) if *key == code)
}

pub(super) fn resolve_key(
    logical: &Key,
    physical: &PhysicalKey,
    text: Option<&str>,
    modifiers: ModifiersState,
    flags: KeyFlags,
) -> KeyCommand {
    let ctrl = modifiers.control_key();
    let super_key = modifiers.super_key();
    let alt = modifiers.alt_key();
    let shift = modifiers.shift_key();
    // Windows/Linux AltGr reports Ctrl+Alt; macOS Cmd+Option is a shortcut
    // chord and must not be treated as AltGr text input.
    let altgr = ctrl && alt && !super_key;
    let cmd_or_ctrl = (ctrl || super_key) && !altgr;
    let is_tab = named_key_is(logical, physical, NamedKey::Tab, KeyCode::Tab);
    let is_enter = matches!(logical, Key::Named(NamedKey::Enter))
        || matches!(
            physical,
            PhysicalKey::Code(KeyCode::Enter | KeyCode::NumpadEnter)
        );
    let is_escape = named_key_is(logical, physical, NamedKey::Escape, KeyCode::Escape);
    let is_space = matches!(logical, Key::Named(NamedKey::Space))
        || matches!(physical, PhysicalKey::Code(KeyCode::Space));

    // Raw terminal/control input consumes Ctrl+letter before shortcuts so
    // Ctrl+C can reach a terminal. Shift+letter is reserved for terminal
    // shortcuts such as copy/paste instead of control bytes; shifted
    // punctuation and Space still produce their control codes.
    if flags.raw_ctrl
        && flags.on_key
        && ctrl
        && !super_key
        && !alt
        && !(shift && control_letter(logical).is_some())
        && let Some(byte) = control_byte(physical, logical)
    {
        return KeyCommand::Deliver(KeyInput::Text((byte as char).to_string()));
    }

    if flags.ignore_super && super_key && !is_modifier_key(logical) {
        return KeyCommand::Consumed;
    }

    if cmd_or_ctrl {
        return command_chord(logical, physical, shift, is_tab, flags);
    }

    if is_tab && !flags.raw_tab {
        return KeyCommand::FocusNavigate {
            previous: shift,
            repeat: flags.repeat,
        };
    }
    if is_tab && flags.on_key {
        return KeyCommand::Deliver(if shift {
            KeyInput::BackTab
        } else {
            KeyInput::Tab
        });
    }

    if is_escape
        && !flags.raw_escape
        && !flags.repeat
        && flags.focus_visible
        && !flags.focused_is_text
    {
        return KeyCommand::ClearFocus;
    }

    let can_activate = !flags.repeat && flags.focused_has_key && !flags.focused_is_text;
    if can_activate && is_enter {
        let fallback = flags.on_key.then_some(if shift {
            KeyInput::Newline
        } else {
            KeyInput::Enter
        });
        return KeyCommand::Activate { fallback };
    }
    if can_activate && is_space {
        let fallback = flags
            .on_key
            .then(|| KeyInput::Text(text.unwrap_or(" ").to_string()));
        return KeyCommand::Activate { fallback };
    }

    if !flags.on_key {
        if is_escape {
            return KeyCommand::Exit;
        }
        if let Key::Character(value) = logical
            && value.eq_ignore_ascii_case("q")
        {
            return KeyCommand::Exit;
        }
        return KeyCommand::Ignore;
    }

    plain_key(logical, text, shift)
}

/// The command for a Ctrl/Cmd chord (the app owns the key; anything unknown is swallowed).
fn command_chord(
    logical: &Key,
    physical: &PhysicalKey,
    shift: bool,
    is_tab: bool,
    flags: KeyFlags,
) -> KeyCommand {
    if key_is(logical, physical, 'q', KeyCode::KeyQ) {
        return KeyCommand::Exit;
    }
    if !flags.on_key {
        return KeyCommand::Ignore;
    }
    let command = if key_is(logical, physical, 'v', KeyCode::KeyV) {
        KeyCommand::Paste
    } else if key_is(logical, physical, 'n', KeyCode::KeyN) {
        KeyCommand::Deliver(KeyInput::NewSession)
    } else if key_is(logical, physical, 'b', KeyCode::KeyB) {
        KeyCommand::Deliver(KeyInput::ToggleSidebar)
    } else if key_is(logical, physical, 'w', KeyCode::KeyW) {
        KeyCommand::Deliver(KeyInput::CloseTab)
    } else if punctuation_is(logical, physical, ",", "<", KeyCode::Comma) {
        KeyCommand::Deliver(KeyInput::OpenSettings)
    } else if punctuation_is(logical, physical, "[", "{", KeyCode::BracketLeft) {
        KeyCommand::Deliver(KeyInput::PreviousTab)
    } else if punctuation_is(logical, physical, "]", "}", KeyCode::BracketRight) {
        KeyCommand::Deliver(KeyInput::NextTab)
    } else if is_tab {
        KeyCommand::Deliver(if shift {
            KeyInput::PreviousTab
        } else {
            KeyInput::NextTab
        })
    } else if key_is(logical, physical, 'i', KeyCode::KeyI) {
        KeyCommand::Deliver(KeyInput::ToggleInspector)
    } else if key_is(logical, physical, 'k', KeyCode::KeyK) {
        KeyCommand::Deliver(KeyInput::CommandPalette)
    } else if key_is(logical, physical, 'p', KeyCode::KeyP) {
        KeyCommand::Deliver(KeyInput::QuickOpen)
    } else if key_is(logical, physical, 'j', KeyCode::KeyJ) {
        KeyCommand::Deliver(KeyInput::JumpPalette)
    } else if punctuation_is(logical, physical, ".", ">", KeyCode::Period) {
        KeyCommand::Deliver(KeyInput::Stop)
    } else if key_is(logical, physical, 'c', KeyCode::KeyC) {
        KeyCommand::Deliver(KeyInput::Copy)
    } else if key_is(logical, physical, 'x', KeyCode::KeyX) {
        KeyCommand::Deliver(KeyInput::Cut)
    } else if key_is(logical, physical, 'a', KeyCode::KeyA) {
        KeyCommand::Deliver(KeyInput::SelectAll)
    } else if key_is(logical, physical, 'z', KeyCode::KeyZ) {
        KeyCommand::Deliver(if shift {
            KeyInput::Redo
        } else {
            KeyInput::Undo
        })
    } else if key_is(logical, physical, 'y', KeyCode::KeyY) {
        KeyCommand::Deliver(KeyInput::Redo)
    } else {
        return KeyCommand::Consumed;
    };
    let repeatable = matches!(
        command,
        KeyCommand::Deliver(KeyInput::Undo | KeyInput::Redo)
    );
    if flags.repeat && !repeatable {
        return KeyCommand::Consumed;
    }
    command
}

/// A key the app receives as editing/navigation input or text.
fn plain_key(logical: &Key, text: Option<&str>, shift: bool) -> KeyCommand {
    let key = match logical {
        Key::Named(NamedKey::Backspace) => Some(KeyInput::Backspace),
        Key::Named(NamedKey::Delete) => Some(KeyInput::Delete),
        Key::Named(NamedKey::Enter) => Some(if shift {
            KeyInput::Newline
        } else {
            KeyInput::Enter
        }),
        Key::Named(NamedKey::Escape) => Some(KeyInput::Escape),
        Key::Named(NamedKey::Tab) => Some(if shift {
            KeyInput::BackTab
        } else {
            KeyInput::Tab
        }),
        Key::Named(NamedKey::Space) => Some(KeyInput::Text(text.unwrap_or(" ").to_string())),
        Key::Named(NamedKey::ArrowUp) => Some(KeyInput::Up),
        Key::Named(NamedKey::ArrowDown) => Some(KeyInput::Down),
        Key::Named(NamedKey::PageUp) => Some(KeyInput::PageUp),
        Key::Named(NamedKey::PageDown) => Some(KeyInput::PageDown),
        Key::Named(NamedKey::ArrowLeft) => Some(KeyInput::Left),
        Key::Named(NamedKey::ArrowRight) => Some(KeyInput::Right),
        Key::Named(NamedKey::Home) => Some(KeyInput::Home),
        Key::Named(NamedKey::End) => Some(KeyInput::End),
        _ => text
            .filter(|value| !value.is_empty())
            .map(|value| KeyInput::Text(value.to_string())),
    };
    match key {
        Some(key) => KeyCommand::Deliver(key),
        None => KeyCommand::Ignore,
    }
}
