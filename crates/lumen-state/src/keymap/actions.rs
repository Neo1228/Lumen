//! Running keymap actions: chord dispatch from `handle_chord`, shortcut recording and the state
//! the new shortcuts need (closed-tab stack, tab move/rename, UI zoom).

use lumen_core::tabs::TabKind;
use lumen_input::{Chord, KeyInput};

use crate::State;
use crate::composer_field::TextTarget;
use crate::status::StatusMessage;
use crate::types::{CenterTab, FocusArea, PickerKind};

use super::{Resolved, ZOOM_MAX, ZOOM_MIN, ZOOM_STEP, normalize_chord};

/// Closed tabs remembered for `Mod+Shift+T`.
const CLOSED_TABS_MAX: usize = 20;

impl State {
    // ---- chord dispatch ----

    /// Keymap actions that run before the focused text target reads the chord.
    pub(crate) fn keymap_before(&mut self, chord: Chord, target: TextTarget) -> bool {
        if self.picker != PickerKind::None {
            return false;
        }
        let Some(hit) = self.keys.map.resolve(chord) else {
            // A chord the table no longer binds must not fall back to the built-in meaning.
            return chord.mods.cmd && self.keys.map.is_vacated_default(chord);
        };
        // Option/Alt chords without Command are editing keys for a program, the file editor
        // and a composer holding text; the keymap only gets them when the target passes.
        let editing = match target {
            TextTarget::Terminal | TextTarget::Editor => true,
            TextTarget::Composer => !self.draft.is_empty(),
            _ => false,
        };
        if hit.def.after_target || (!chord.mods.cmd && editing) {
            return false;
        }
        self.run_action(hit);
        true
    }

    /// Keymap actions the focused text target did not take.
    pub(crate) fn keymap_after(&mut self, chord: Chord) -> bool {
        if self.picker != PickerKind::None {
            return false;
        }
        match self.keys.map.resolve(chord) {
            Some(hit) => {
                self.run_action(hit);
                true
            }
            None => false,
        }
    }

    /// Ctrl+Shift+`ch` while a live terminal has the keyboard on Windows/Linux, where Ctrl+key
    /// belongs to the shell: only the Shift layer can reach the keymap.
    pub(crate) fn keymap_terminal_chord(&mut self, ch: char) -> bool {
        if cfg!(target_os = "macos") || self.picker != PickerKind::None {
            return false;
        }
        let chord = Chord {
            key: lumen_input::ChordKey::Char(ch),
            mods: lumen_input::ChordMods {
                shift: true,
                alt: false,
                cmd: true,
            },
        };
        match self.keys.map.resolve(chord) {
            Some(hit) => {
                self.run_action(hit);
                true
            }
            None => false,
        }
    }

    fn run_action(&mut self, hit: Resolved) {
        let digit = hit.digit.map_or(0, usize::from);
        match hit.def.id {
            "tab.selectByIndex" => self.select_tab_number(digit),
            "workspace.selectByIndex" => self.select_session_number(digit),
            id => self.run_keymap_action_id(id),
        }
    }

    /// Run a keymap action by its table id, the same path chords and the menu bar use.
    pub(crate) fn run_keymap_action_id(&mut self, id: &str) {
        match id {
            "app.settings" => self.handle_key(KeyInput::OpenSettings),
            "palette.commands" => self.handle_key(KeyInput::CommandPalette),
            "palette.quickOpen" => self.handle_key(KeyInput::QuickOpen),
            "palette.jump" => self.handle_key(KeyInput::JumpPalette),
            "session.new" => self.handle_key(KeyInput::NewSession),
            "window.new" => self.new_window(),
            "sidebar.toggle" => self.handle_key(KeyInput::ToggleSidebar),
            "inspector.toggle" => self.handle_key(KeyInput::ToggleInspector),
            "run.stop" => self.handle_key(KeyInput::Stop),
            "tab.close" => {
                if self.viewer.is_some() && self.focus() == FocusArea::Viewer {
                    self.close_active_editor_tab();
                } else {
                    self.handle_key(KeyInput::CloseTab);
                }
            }
            "tab.next" => self.handle_key(KeyInput::NextTab),
            "tab.previous" => self.handle_key(KeyInput::PreviousTab),
            "zoom.in" => self.zoom_by(ZOOM_STEP),
            "zoom.out" => self.zoom_by(-ZOOM_STEP),
            "zoom.reset" => self.set_zoom(1.0),
            "tab.newTerminal" => self.new_terminal_tab(),
            "tab.reopenClosed" => self.reopen_closed_tab(),
            "tab.rename" => self.rename_active_tab(),
            "tab.moveLeft" => self.move_active_tab(-1),
            "tab.moveRight" => self.move_active_tab(1),
            "workspace.previous" => self.step_session(-1),
            "workspace.next" => self.step_session(1),
            "history.back" => self.go_back_session(),
            "history.forward" => self.go_forward_session(),
            "sidebar.search.toggle" => self.toggle_search_panel(),
            "sidebar.sourceControl.toggle" => self.toggle_source_control(),
            "find" => self.find_in_view(),
            "chat.previousMessage" => self.step_chat_message(-1),
            "chat.nextMessage" => self.step_chat_message(1),
            "chat.dictation" => self.toggle_dictation(),
            "terminal.splitRight" => self.execute_palette_command("split_terminal"),
            "terminal.splitDown" => self.execute_palette_command("split_vertical"),
            "editor.gotoSymbol" => self.open_go_to_symbol(),
            "editor.split" => self.toggle_split_editor(),
            _ => {}
        }
    }

    // ---- zoom ----

    /// The UI zoom factor the window multiplies into its display scale.
    pub fn ui_zoom(&self) -> f32 {
        self.keys.zoom
    }

    pub(crate) fn zoom_by(&mut self, delta: f32) {
        self.set_zoom(self.keys.zoom + delta);
    }

    pub(crate) fn set_zoom(&mut self, zoom: f32) {
        // Round to the step so repeated presses return to exactly 1.0.
        let zoom = (zoom / ZOOM_STEP).round() * ZOOM_STEP;
        self.keys.zoom = zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.zoom_arg0",
            &[(
                "arg0",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(
                    &((self.keys.zoom * 100.0).round()),
                )),
            )],
        ));
        self.save();
    }

    // ---- tabs ----

    /// Remember a closed tab so `Mod+Shift+T` can bring it back.
    pub(crate) fn note_tab_closed(&mut self, kind: TabKind) {
        self.keys.closed_tabs.retain(|tab| *tab != kind);
        self.keys.closed_tabs.push(kind);
        if self.keys.closed_tabs.len() > CLOSED_TABS_MAX {
            self.keys.closed_tabs.remove(0);
        }
    }

    /// Reopen the most recently closed tab that can still open.
    pub fn reopen_closed_tab(&mut self) {
        if self.reopen_closed_buffer() {
            return;
        }
        while let Some(kind) = self.keys.closed_tabs.pop() {
            let gone = match &kind {
                TabKind::Session(id) => !self.sessions.iter().any(|session| &session.id == id),
                _ => false,
            };
            if gone || self.bench.contains(&kind) {
                continue;
            }
            self.select_tab_kind(kind);
            return;
        }
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.no_closed_tab_to_reopen"));
    }

    pub fn can_reopen_closed_tab(&self) -> bool {
        self.keys.closed_tabs.iter().any(|kind| match kind {
            TabKind::Session(id) => {
                self.sessions.iter().any(|session| &session.id == id) && !self.bench.contains(kind)
            }
            _ => !self.bench.contains(kind),
        })
    }

    fn new_terminal_tab(&mut self) {
        if self.center_tab() != CenterTab::Terminal {
            self.open_terminal();
        }
        self.set_focus(FocusArea::Terminal);
        self.save();
    }

    /// Move the active tab of the focused pane one place left (`-1`) or right (`1`).
    pub fn move_active_tab(&mut self, delta: i32) {
        let group = self.focused_dock_group();
        let Some(model) = self.bench.group(group) else {
            return;
        };
        let Some(from) = model.tabs.iter().position(|tab| *tab == model.active) else {
            return;
        };
        let last = model.tabs.len().saturating_sub(1);
        let to = if delta < 0 {
            from.saturating_sub(1)
        } else {
            (from + 1).min(last)
        };
        if self.bench.reorder(group, from, to) {
            self.save();
        }
    }

    /// Rename the active session tab: the composer takes `/rename <title>` ready to edit.
    pub fn rename_active_tab(&mut self) {
        let TabKind::Session(_) = self.bench.center() else {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.only_session_tabs_can_be_renamed",
            ));
            return;
        };
        let Some(title) = self.active_session().map(|session| session.title.clone()) else {
            return;
        };
        self.set_focus(FocusArea::Chat);
        self.set_focused_group(lumen_core::dock::PRIMARY_GROUP);
        let text = format!("/rename {title}");
        self.edit_draft(|field| field.replace_all(&text));
        self.status =
            StatusMessage::info(crate::i18n::tr("state.msg.edit_the_title_and_press_enter"));
    }

    /// Show tab number `number` (1 to 9) of the focused pane.
    fn select_tab_number(&mut self, number: usize) {
        let group = self.focused_dock_group();
        let Some(kind) = self
            .bench
            .group(group)
            .and_then(|model| model.tabs.get(number.saturating_sub(1)))
            .cloned()
        else {
            return;
        };
        if group == lumen_core::dock::PRIMARY_GROUP {
            self.select_tab_kind(kind);
        } else {
            self.select_group_tab(group, &kind);
        }
    }

    // ---- sessions ----

    fn select_session_number(&mut self, number: usize) {
        if number >= 1 && number <= self.sessions.len() {
            self.select_session(number - 1);
            self.save();
        }
    }

    fn step_session(&mut self, delta: i32) {
        let len = self.sessions.len();
        if len < 2 {
            return;
        }
        let next = (self.active as i64 + i64::from(delta)).rem_euclid(len as i64) as usize;
        self.select_session(next);
        self.save();
    }

    /// `Mod+F`: the session search field (the editor and terminal own their own find bars).
    fn find_in_view(&mut self) {
        match self.center_tab() {
            CenterTab::Settings => {
                self.status = StatusMessage::info(crate::i18n::tr(
                    "state.msg.search_is_not_available_on_this_page",
                ));
            }
            CenterTab::Chat => self.open_chat_find(),
            _ => self.focus_search(),
        }
    }

    // ---- recording ----

    pub(crate) fn keys_recording(&self) -> bool {
        self.keys.recording.is_some()
    }

    /// Wait for a chord to bind to `slot` of `action` (`slot == chord count` adds one).
    pub fn start_shortcut_recording(&mut self, action: &str, slot: usize) {
        if super::action(action).is_none_or(|def| def.kind == super::Kind::Fixed) {
            return;
        }
        self.keys.recording = Some((action.to_owned(), slot));
        self.keys.error = None;
        self.picker = PickerKind::None;
        self.status = StatusMessage::info(crate::i18n::tr(
            "state.msg.press_the_new_shortcut_or_esc_to_cancel",
        ));
    }

    /// Scene: the New session row waiting for keys after a refused chord (Cmd+K is the palette's).
    pub(crate) fn scene_shortcut_recording(&mut self) {
        self.start_shortcut_recording("session.new", 0);
        self.record_chord(Chord {
            key: lumen_input::ChordKey::Char('k'),
            mods: lumen_input::ChordMods {
                shift: false,
                alt: false,
                cmd: true,
            },
        });
    }

    pub fn cancel_shortcut_recording(&mut self) {
        self.keys.error = None;
        if self.keys.recording.take().is_some() {
            self.status = StatusMessage::ready();
        }
    }

    /// While recording: take the chord. A refused chord keeps the recorder waiting.
    pub(crate) fn record_chord(&mut self, chord: Chord) -> bool {
        let Some((action, slot)) = self.keys.recording.clone() else {
            return false;
        };
        let chord = normalize_chord(chord);
        match self.keys.map.bind(&action, slot, chord) {
            Ok(()) => {
                self.keys.recording = None;
                self.keys.error = None;
                self.persist_keymap();
                self.status = StatusMessage::success(crate::i18n::tr("state.msg.shortcut_saved"));
            }
            Err(why) => self.keys.error = Some((action, why)),
        }
        true
    }

    /// Keys that are not chords while recording: Escape cancels, the rest is swallowed.
    pub(crate) fn recording_key(&mut self, key: &KeyInput) -> bool {
        if self.keys.recording.is_none() {
            return false;
        }
        if *key == KeyInput::Escape {
            self.cancel_shortcut_recording();
        }
        true
    }

    pub fn remove_shortcut(&mut self, action: &str, slot: usize) {
        self.keys.recording = None;
        self.keys.map.unbind(action, slot);
        self.persist_keymap();
    }

    pub fn reset_shortcut(&mut self, action: &str) {
        self.keys.recording = None;
        self.keys.error = None;
        self.keys.map.reset(action);
        self.persist_keymap();
    }

    pub fn reset_all_shortcuts(&mut self) {
        self.keys.recording = None;
        self.keys.error = None;
        self.keys.map.reset_all();
        self.persist_keymap();
        self.status =
            StatusMessage::success(crate::i18n::tr("state.msg.shortcuts_reset_to_defaults"));
    }

    /// Re-read `keybindings.json` (after the user edited it by hand).
    pub fn reload_shortcuts(&mut self) {
        self.keys.map = super::Keymap::load(&self.data_dir);
        self.keys.recording = None;
        self.keys.error = None;
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.shortcuts_reloaded"));
    }

    pub(super) fn persist_keymap(&mut self) {
        if let Err(why) = self.keys.map.save(&self.data_dir) {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.could_not_save_shortcuts_why",
                &[(
                    "why",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&why)),
                )],
            ));
        }
    }
}
