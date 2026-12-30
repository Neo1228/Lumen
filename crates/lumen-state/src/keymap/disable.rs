//! Disable and re-enable an action's shortcuts.

use crate::State;
use crate::status::StatusMessage;
use lumen_input::HoldChord;
use lumen_keymap::table;

impl State {
    /// Unbind every chord of `action`, keeping them for [`State::enable_shortcut`].
    pub fn disable_shortcut(&mut self, action: &str) {
        self.app.keys.recording = None;
        if table::is_hold_action(action) {
            if self.app.keys.map.hold_chords().is_empty() {
                return;
            }
            self.app
                .settings_ui
                .shortcut_stash
                .insert(action.to_owned(), Vec::new());
            self.app
                .keys
                .map
                .set_hold_chords(action, Vec::<HoldChord>::new());
            self.persist_keymap();
            return;
        }
        let chords = self.app.keys.map.chords(action).to_vec();
        if chords.is_empty() {
            return;
        }
        self.app
            .settings_ui
            .shortcut_stash
            .insert(action.to_owned(), chords);
        self.app.keys.map.set_chords(action, Vec::new());
        self.persist_keymap();
    }

    /// Bring back the chords [`State::disable_shortcut`] removed, or the defaults.
    pub fn enable_shortcut(&mut self, action: &str) {
        self.app.keys.recording = None;
        if table::is_hold_action(action) {
            self.app.settings_ui.shortcut_stash.remove(action);
            self.app.keys.map.reset(action);
            self.persist_keymap();
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.shortcut_saved"));
            return;
        }
        match self.app.settings_ui.shortcut_stash.remove(action) {
            Some(chords) => self.app.keys.map.set_chords(action, chords),
            None => self.app.keys.map.reset(action),
        }
        self.persist_keymap();
        self.status = StatusMessage::info(lumen_i18n::tr("state.msg.shortcut_saved"));
    }
}
