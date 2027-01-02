//! Keyboard input routing: `handle_key` hands each key to the first layer that owns it.
//!
//! Order (the key-routing table in `tests/key_routing.rs` pins it). What is drawn on top comes
//! first:
//! 1. open application menu, then open context menu (`menus/session.rs`)
//! 2. open dialog or confirmation (`layers.rs`, `onboarding.rs`)
//! 3. focused resize seam (arrows resize it)
//! 4. picker (`key_picker.rs`: palette, quick open, jump, models, modes, efforts)
//! 5. file editor (`editor/keys.rs`)
//! 6. terminal passthrough (`key_terminal.rs`)
//! 7. read-only split session (editing keys refused)
//! 8. workspace keys: composer, tabs, scrolling, Escape chain (`key_chat.rs`)

use lumen_input::{Chord, ChordKey, KeyInput};

use crate::State;
use crate::composer_field::TextTarget;
use crate::status::StatusMessage;
use crate::types::PickerKind;

impl State {
    pub fn handle_key(&mut self, key: KeyInput) {
        self.note_user_input();
        if !matches!(
            key,
            KeyInput::NextTab | KeyInput::PreviousTab | KeyInput::BackTab
        ) {
            self.dismiss_tab_switcher();
        }
        if self.dictation_hold_key(&key) {
            return;
        }
        if self.recording_key(&key) {
            return;
        }
        // Menus are drawn over dialogs, so an open one takes the key first.
        if self.app_menu_open().is_some() && !self.about_dialog_open() && self.app_menu_key(&key) {
            return;
        }
        if self.frame.context_menu.is_some() && self.context_menu_key(&key) {
            return;
        }
        if self.modal_key(&key) {
            return;
        }
        if self.browser_key(&key) {
            return;
        }
        if self.app_menu_key(&key) {
            return;
        }
        if self.nav_overlay_open() && self.nav_key(&key) {
            return;
        }
        if self.bots_new_key(&key) || self.bots_import_key(&key) || self.bots_share_key(&key) {
            return;
        }
        if self.bots_templates_key(&key) {
            return;
        }
        if self.agent_catalog_key(&key) {
            return;
        }
        if self.orchestration_field_key(&key) {
            return;
        }
        if self.page_key(&key) {
            return;
        }
        if self.tasks_key(&key) || self.pr_key(&key) {
            return;
        }
        if self.seam_key(&key) {
            return;
        }
        if self.palette.picker != PickerKind::None {
            self.picker_key(key);
            return;
        }
        if self.agent_session_nav_key(&key) {
            return;
        }
        if self.scm_key(&key) || self.diff_key(&key) {
            return;
        }
        if self.search_panel_key(&key) {
            return;
        }
        if self.viewer_ext_key(&key) {
            return;
        }
        if self.files_key(&key) {
            return;
        }
        if self.symbol_picker_key(&key) {
            return;
        }
        if self.handle_editor_key(&key) {
            return;
        }
        if self.terminal_input_active() && self.terminal_key(&key) {
            return;
        }
        if self.settings_select_key(&key) {
            return;
        }
        if self.settings_field_key(&key) {
            return;
        }
        if self.settings_nav_key(&key) {
            return;
        }
        if self.readonly_split_refuses(&key) {
            return;
        }
        if self.agent_card_key(&key) {
            return;
        }
        self.workspace_key(key);
    }

    /// Arrow keys on a focused resize seam resize it.
    fn seam_key(&mut self, key: &KeyInput) -> bool {
        let Some(seam) = self.layout.focused_seam else {
            return false;
        };
        if !matches!(
            key,
            KeyInput::Left
                | KeyInput::Right
                | KeyInput::Up
                | KeyInput::Down
                | KeyInput::Home
                | KeyInput::End
        ) {
            return false;
        }
        self.resize_focused_seam(seam, key);
        true
    }

    /// Typing and editing keys on a read-only split session say so instead of editing.
    fn readonly_split_refuses(&mut self, key: &KeyInput) -> bool {
        if !self.focused_group_is_readonly_session()
            || !matches!(
                key,
                KeyInput::Text(_)
                    | KeyInput::Preedit(_)
                    | KeyInput::Backspace
                    | KeyInput::Delete
                    | KeyInput::Newline
                    | KeyInput::Enter
                    | KeyInput::Undo
                    | KeyInput::Redo
            )
        {
            return false;
        }
        self.composer.preedit.clear();
        self.status = StatusMessage::info(lumen_i18n::tr(
            "state.msg.split_session_is_read_only_open_in_primary_to_reply",
        ));
        true
    }

    /// `AppSpec::on_chord`: keys with Shift/Alt/Cmd held. `true` consumes the key; `false` lets
    /// it take the plain `KeyInput` path.
    pub fn handle_chord(&mut self, chord: Chord) -> bool {
        self.note_user_input();
        self.dismiss_tab_switcher();
        if self.keys_recording() {
            return self.record_chord(chord);
        }
        if self.computer_kill_switch_chord(chord) {
            return true;
        }
        self.app_menu_chord();
        if self.jump_row_chord(chord) {
            return true;
        }
        if self.overlay_chord(chord) {
            return true;
        }
        if self.modal_open() {
            return false;
        }
        if self.browser_chord(chord) {
            return true;
        }
        if self.agent_catalog_chord(chord) {
            return true;
        }
        if self.steer_chord(chord) {
            return true;
        }
        if self.frame.context_menu.is_some()
            || self.layout.focused_seam.is_some()
            || self.nav_overlay_open()
        {
            return false;
        }
        if self.orchestration_chord(chord) {
            return true;
        }
        if self.scm_input_active() {
            return self.scm_chord(chord);
        }
        if self.notebook_chord(chord) {
            return true;
        }
        if self.search_panel_chord(chord) {
            return true;
        }
        if self.files_chord(chord) {
            return true;
        }
        if chord.key == ChordKey::Char('b')
            && chord.mods.cmd
            && chord.mods.alt
            && !chord.mods.shift
            && self.editor_has_keys()
        {
            self.toggle_breakpoint_at_caret();
            return true;
        }
        if self.debug_function_chord(chord) {
            return true;
        }
        let target = self.text_target();
        // Fixed editor chords the editor owns: Go to Symbol and Split work in viewer and editor.
        if chord.mods.cmd && !chord.mods.alt && chord.mods.shift && chord.key == ChordKey::Char('o')
        {
            self.open_go_to_symbol();
            return true;
        }
        if chord.mods.cmd
            && !chord.mods.alt
            && !chord.mods.shift
            && chord.key == ChordKey::Char('\\')
        {
            self.toggle_split_editor();
            return true;
        }
        if target == TextTarget::Editor && !self.code.vim_mode && self.multi_editor_chord(chord) {
            return true;
        }
        if target == TextTarget::Terminal
            && self.settings_ui().workflow().terminal_shortcut_policy == "terminal-first"
            && self.terminal_chord(chord)
        {
            return true;
        }
        if self.keymap_before(chord, target) {
            return true;
        }
        self.target_chord(chord, target) || self.keymap_after(chord)
    }

    /// The focused text target's own chords (keymap actions come before or after this).
    fn target_chord(&mut self, chord: Chord, target: TextTarget) -> bool {
        match target {
            TextTarget::Picker => self.picker_chord(chord),
            TextTarget::PickerList => false,
            TextTarget::Editor => self.editor_chord(chord),
            TextTarget::Terminal => self.terminal_chord(chord),
            TextTarget::SettingsField => self.settings_field_chord(chord),
            TextTarget::Composer => {
                let moves = matches!(
                    chord.key,
                    ChordKey::Left
                        | ChordKey::Right
                        | ChordKey::Up
                        | ChordKey::Down
                        | ChordKey::Home
                        | ChordKey::End
                );
                if self.chats.searching
                    || self.focused_group_is_readonly_session()
                    || (moves && !self.composer_has_arrows())
                {
                    return false;
                }
                self.composer_chord(chord)
            }
        }
    }

    fn picker_chord(&mut self, chord: Chord) -> bool {
        let mods = chord.mods;
        match chord.key {
            ChordKey::Backspace if mods.alt && !mods.cmd => {
                self.edit_picker_query(|field| field.delete_word_back());
            }
            ChordKey::Backspace if mods.cmd => {
                self.edit_picker_query(|field| field.delete_to_line_start());
            }
            _ => return false,
        }
        self.picker_query_changed();
        true
    }

    pub fn on_focus_key(&mut self, key: Option<&str>) {
        self.composer.fields.kb_focus = key.map(str::to_owned);
        self.dialog_focus_changed(key);
        self.browser_focus_changed(key);
        self.nav_focus_key_changed(key);
        self.settings_focus_key_changed(key);
        if let Some(key) = key {
            self.agent_session_reveal(key);
        }
        if let Some(key) = key
            && key.starts_with("resize.")
        {
            self.focus_resize_seam(key);
            return;
        }
        self.layout.focused_seam = None;
    }
}
