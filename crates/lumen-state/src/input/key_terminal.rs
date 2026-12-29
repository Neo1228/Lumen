//! Keys while the terminal owns the keyboard: bytes for the shell (xterm encodings from
//! `lumen_terminal`), the terminal's own shortcuts (Cmd+F search, Cmd+C copy, Shift+PageUp
//! scrollback) and app shortcuts passing through.

use lumen_input::{Chord, ChordKey, ChordMods, KeyInput, RawChord};
use lumen_terminal::terminal::{Key, Mods, NamedKey, encode_key};

use crate::State;
use crate::status::StatusMessage;
use crate::types::{CenterTab, FocusArea};

/// The key a plain (modifier-free) `KeyInput` names, with the modifier `Shift+Enter` and
/// `Shift+Tab` imply.
fn named_key(key: &KeyInput) -> Option<(NamedKey, Mods)> {
    let shift = Mods {
        shift: true,
        ..Mods::NONE
    };
    Some(match key {
        KeyInput::Enter => (NamedKey::Enter, Mods::NONE),
        KeyInput::Newline => (NamedKey::Enter, shift),
        KeyInput::Backspace => (NamedKey::Backspace, Mods::NONE),
        KeyInput::Delete => (NamedKey::Delete, Mods::NONE),
        KeyInput::Tab => (NamedKey::Tab, Mods::NONE),
        KeyInput::BackTab => (NamedKey::Tab, shift),
        KeyInput::Up => (NamedKey::Up, Mods::NONE),
        KeyInput::Down => (NamedKey::Down, Mods::NONE),
        KeyInput::Right => (NamedKey::Right, Mods::NONE),
        KeyInput::Left => (NamedKey::Left, Mods::NONE),
        KeyInput::PageUp => (NamedKey::PageUp, Mods::NONE),
        KeyInput::PageDown => (NamedKey::PageDown, Mods::NONE),
        KeyInput::Home => (NamedKey::Home, Mods::NONE),
        KeyInput::End => (NamedKey::End, Mods::NONE),
        _ => return None,
    })
}

fn named_chord_key(key: ChordKey) -> Option<NamedKey> {
    Some(match key {
        ChordKey::Left => NamedKey::Left,
        ChordKey::Right => NamedKey::Right,
        ChordKey::Up => NamedKey::Up,
        ChordKey::Down => NamedKey::Down,
        ChordKey::Home => NamedKey::Home,
        ChordKey::End => NamedKey::End,
        ChordKey::PageUp => NamedKey::PageUp,
        ChordKey::PageDown => NamedKey::PageDown,
        ChordKey::Backspace => NamedKey::Backspace,
        ChordKey::Delete => NamedKey::Delete,
        ChordKey::Enter => NamedKey::Enter,
        ChordKey::Insert => NamedKey::Insert,
        ChordKey::F(n) => NamedKey::F(n),
        ChordKey::Char(_) => return None,
    })
}

/// App-level shortcuts: the terminal never consumes them, even after the shell exited.
fn is_app_shortcut(key: &KeyInput) -> bool {
    matches!(
        key,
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
    )
}

/// Modifiers of a chord as the program sees them. On macOS the platform modifier is Command
/// (an app key, never sent); elsewhere it is Control.
fn mods_of(mods: ChordMods) -> Mods {
    Mods {
        shift: mods.shift,
        alt: mods.alt,
        ctrl: mods.cmd && !cfg!(target_os = "macos"),
    }
}

impl State {
    /// `true` when the terminal consumed `key`; `false` lets an app shortcut continue.
    pub(super) fn terminal_key(&mut self, key: &KeyInput) -> bool {
        self.sync_terminal_pane();
        if self.terminal_paste_key(key) {
            return true;
        }
        if self.terminal_rename_key(key) {
            return true;
        }
        if self.terminal_history_key(key) {
            return true;
        }
        if self.terminal_search_key(key) {
            return true;
        }
        let exited = self.terminal_exited();
        // Selecting and copying output works after the shell exited too.
        match key {
            KeyInput::SelectAll => {
                self.terminal_select_all();
                return true;
            }
            KeyInput::Copy if exited => {
                if self
                    .terms
                    .term
                    .session
                    .as_ref()
                    .is_some_and(|s| s.has_selection())
                {
                    self.terminal_copy_or_interrupt();
                } else {
                    self.terminal_copy();
                }
                return true;
            }
            _ => {}
        }
        if exited && !matches!(key, KeyInput::Escape) {
            if is_app_shortcut(key) {
                return false;
            }
            if matches!(key, KeyInput::Enter) {
                self.terminal_restart();
            } else {
                self.status = StatusMessage::info(crate::i18n::tr(
                    "state.msg.terminal_exited_press_enter_to_restart",
                ));
            }
            return true;
        }
        match key {
            // A live shell owns Escape (vim, less, fzf); only an exited one leaves to chat.
            KeyInput::Escape if !exited => {
                if self.fleet.worker_sheet.is_some() {
                    self.close_worker_sheet();
                } else {
                    self.terminal_send(b"\x1b");
                }
            }
            KeyInput::Escape => {
                if self.center_tab() == CenterTab::Terminal {
                    self.select_center_chat();
                }
                self.set_focus(FocusArea::Chat);
            }
            KeyInput::Text(text) => self.terminal_text(text),
            // An IME composition is drawn at the cursor; the committed text arrives as `Text`.
            KeyInput::Preedit(text) => self.terms.term.preedit.clone_from(text),
            KeyInput::Stop => self.terminal_send(b"\x03"),
            KeyInput::Cut | KeyInput::Undo | KeyInput::Redo => {
                self.status =
                    StatusMessage::error(crate::i18n::tr("state.msg.not_available_in_terminal"));
            }
            KeyInput::Copy => self.terminal_copy_or_interrupt(),
            // Paste arrives as `Text`; the chord itself does nothing.
            KeyInput::Paste => {}
            other => match named_key(other) {
                Some((named, mods)) => self.terminal_send_key(Key::Named(named), mods),
                None => return false,
            },
        }
        true
    }

    /// Encode `key` for the program's current modes and send it.
    fn terminal_send_key(&mut self, key: Key, mods: Mods) {
        self.terminal_snap_to_bottom();
        let Some(modes) = self
            .terms
            .term
            .session
            .as_ref()
            .map(|session| session.modes())
        else {
            return;
        };
        let quirk = match key {
            Key::Named(named) => {
                self.active_agent_keys()
                    .encode(named, mods, &modes, self.terminal_key_host())
            }
            Key::Char(_) => None,
        };
        let bytes = quirk.unwrap_or_else(|| encode_key(key, mods, &modes));
        if !bytes.is_empty() {
            self.terminal_send(&bytes);
        }
    }

    /// Keys with Shift/Alt/Cmd held (`AppSpec::on_chord`). `true` consumes the key.
    pub(super) fn terminal_chord(&mut self, chord: Chord) -> bool {
        self.sync_terminal_pane();
        let mods = chord.mods;
        if let ChordKey::Char(ch) = chord.key {
            return self.terminal_char_chord(ch, mods);
        }
        // Scrolling the history never reaches the program (xterm: Shift+PageUp/Down).
        let page = self.terminal_page_rows();
        match (chord.key, mods.shift, mods.alt, mods.cmd) {
            (ChordKey::PageUp, true, false, false) => {
                self.terminal_scroll(page);
                return true;
            }
            (ChordKey::PageDown, true, false, false) => {
                self.terminal_scroll(-page);
                return true;
            }
            (ChordKey::Home, _, false, true) => return self.terminal_scroll_edge(true),
            (ChordKey::End, _, false, true) => return self.terminal_scroll_edge(false),
            (ChordKey::Up, _, false, true) => {
                self.terminal_jump_prompt(true);
                return true;
            }
            (ChordKey::Down, _, false, true) => {
                self.terminal_jump_prompt(false);
                return true;
            }
            _ => {}
        }
        if self.terminal_exited() {
            return false;
        }
        if cfg!(target_os = "macos")
            && let (ChordKey::Left | ChordKey::Right, false, false, true) =
                (chord.key, mods.shift, mods.alt, mods.cmd)
            && let Some(modes) = self.terms.term.session.as_ref().map(|s| s.modes())
            && let Some(bytes) = self
                .active_agent_keys()
                .cmd_arrow(chord.key == ChordKey::Left, &modes)
        {
            self.terminal_send(&bytes);
            return true;
        }
        let alt_screen = self
            .terms
            .term
            .session
            .as_ref()
            .is_some_and(|session| session.modes().alt_screen);
        // Readline word/line editing as macOS terminals map Option/Command + arrows and
        // Backspace/Delete. A full-screen program (vim, less) gets the xterm modifier forms.
        let readline: Option<&[u8]> = if alt_screen {
            None
        } else {
            match (chord.key, mods.shift, mods.alt, mods.cmd) {
                (ChordKey::Left, false, true, false) => Some(b"\x1bb"),
                (ChordKey::Right, false, true, false) => Some(b"\x1bf"),
                (ChordKey::Backspace, false, true, false) => Some(b"\x1b\x7f"),
                (ChordKey::Delete, false, true, false) => Some(b"\x1bd"),
                (ChordKey::Left, false, false, true) if cfg!(target_os = "macos") => Some(b"\x01"),
                (ChordKey::Right, false, false, true) if cfg!(target_os = "macos") => Some(b"\x05"),
                (ChordKey::Backspace, false, false, true) if cfg!(target_os = "macos") => {
                    Some(b"\x15")
                }
                (ChordKey::Delete, false, false, true) if cfg!(target_os = "macos") => {
                    Some(b"\x0b")
                }
                _ => None,
            }
        };
        if let Some(bytes) = readline {
            self.terminal_send(bytes);
            return true;
        }
        // Cmd on macOS is an app key: leave it to the app.
        if mods.cmd && cfg!(target_os = "macos") {
            return false;
        }
        match named_chord_key(chord.key) {
            Some(named) => {
                self.terminal_send_key(Key::Named(named), mods_of(mods));
                true
            }
            None => false,
        }
    }

    /// `AppSpec::on_raw_chord`: the keys a terminal needs that [`Chord`] cannot carry (F1-F12,
    /// Insert, Ctrl+arrows, Ctrl+Shift+letter, Alt+letter as Meta). `true` consumes the key.
    pub fn handle_raw_chord(&mut self, chord: RawChord) -> bool {
        self.note_user_input();
        self.sync_terminal_pane();
        if self.frame.context_menu.is_some()
            || self.layout.focused_seam.is_some()
            || !self.terminal_input_active()
        {
            return false;
        }
        let mods = Mods {
            shift: chord.mods.shift,
            alt: chord.mods.alt,
            ctrl: chord.ctrl,
        };
        let exited = self.terminal_exited();
        if let ChordKey::Char(ch) = chord.key {
            if chord.ctrl && mods.shift && !mods.alt {
                // Ctrl+Shift is the terminal-shortcut layer on every platform: plain Ctrl+letter
                // belongs to the shell.
                return match ch {
                    'f' => {
                        self.terminal_search_open();
                        true
                    }
                    'c' => {
                        if self
                            .terms
                            .term
                            .session
                            .as_ref()
                            .is_some_and(|s| s.has_selection())
                        {
                            self.terminal_copy_or_interrupt();
                        }
                        true
                    }
                    'a' => {
                        self.terminal_select_all();
                        true
                    }
                    'r' => {
                        self.terminal_history_open();
                        true
                    }
                    // Keymap chords with Ctrl+Shift (new tab, reopen, split) reach the app here.
                    _ => self.keymap_terminal_chord(ch),
                };
            }
            if mods.alt && !chord.mods.cmd && !exited {
                self.terminal_send_key(Key::Char(ch), mods);
                return true;
            }
            return false;
        }
        if mods.shift && !mods.alt && !mods.ctrl {
            let page = self.terminal_page_rows();
            match chord.key {
                ChordKey::PageUp => {
                    self.terminal_scroll(page);
                    return true;
                }
                ChordKey::PageDown => {
                    self.terminal_scroll(-page);
                    return true;
                }
                _ => {}
            }
        }
        if exited {
            return false;
        }
        match named_chord_key(chord.key) {
            Some(named) => {
                self.terminal_send_key(Key::Named(named), mods);
                true
            }
            None => false,
        }
    }

    /// Rows of one page of scrolling.
    fn terminal_page_rows(&self) -> i32 {
        i32::from(
            self.terms
                .term
                .session
                .as_ref()
                .map_or(1, |session| session.rows().saturating_sub(1).max(1)),
        )
    }

    /// `Cmd+<letter>` chords the terminal owns, and Alt+letter as Meta.
    fn terminal_char_chord(&mut self, ch: char, mods: ChordMods) -> bool {
        if mods.cmd && !mods.alt && cfg!(target_os = "macos") {
            return match ch {
                'f' if !mods.shift => {
                    self.terminal_search_open();
                    true
                }
                // Clear (Cmd+K itself is the command palette).
                'k' if mods.shift => {
                    self.terminal_clear();
                    true
                }
                'g' => {
                    if self.terminal_search_query().is_some() {
                        self.terminal_search_step(!mods.shift);
                    } else {
                        self.terminal_search_open();
                    }
                    true
                }
                'r' if !mods.shift => {
                    self.terminal_history_open();
                    true
                }
                _ => false,
            };
        }
        // "Option as Alt: Off" keeps the Option key for typing composed characters.
        let option_as_alt =
            !cfg!(target_os = "macos") || self.pane_prefs().terminal_option_as_alt != 3;
        if mods.alt && !mods.cmd && option_as_alt && !self.terminal_exited() {
            self.terminal_send_key(Key::Char(ch), mods_of(mods));
            return true;
        }
        false
    }

    /// Jump to the oldest (`top`) or newest output.
    fn terminal_scroll_edge(&mut self, top: bool) -> bool {
        if let Some(session) = self.terms.term.session.as_mut() {
            if top {
                session.scroll_to_top();
            } else {
                session.scroll_to_bottom();
            }
        }
        true
    }
}
