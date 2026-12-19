//! Disable and re-enable an action's shortcuts, and find the actions that share a chord.

use std::collections::BTreeSet;

use super::{ACTIONS, Keymap, Kind, action, overlap, table};
use crate::State;
use crate::dictation::hold_key;
use crate::status::StatusMessage;
use lumen_input::HoldChord;

impl Keymap {
    /// Replace every chord of `id` with `list` (no conflict check: the list was bound before).
    pub(crate) fn set_chords(&mut self, id: &str, list: Vec<lumen_input::Chord>) {
        if action(id).is_none_or(|def| def.kind == Kind::Fixed) || table::is_hold_action(id) {
            return;
        }
        self.set_override(id, list);
    }

    /// Actions whose chords overlap another action's in the effective map.
    #[must_use]
    pub fn conflicting_actions(&self) -> BTreeSet<&'static str> {
        let mut out = BTreeSet::new();
        let mac = cfg!(target_os = "macos");
        for (i, a) in ACTIONS.iter().enumerate() {
            if table::is_hold_action(a.id) {
                continue;
            }
            for (j, b) in ACTIONS.iter().enumerate().skip(i + 1) {
                if table::is_hold_action(b.id) || !table::scopes_overlap(a.scope, b.scope) {
                    continue;
                }
                let clash = self.effective[i].iter().any(|x| {
                    self.effective[j]
                        .iter()
                        .any(|y| overlap((*x, a.digits), (*y, b.digits)))
                });
                if clash {
                    out.insert(a.id);
                    out.insert(b.id);
                }
            }
        }
        let hold = self.hold_chords();
        if !hold.is_empty() {
            for (i, other) in ACTIONS.iter().enumerate() {
                if table::is_hold_action(other.id)
                    || !table::scopes_overlap(table::Scope::Global, other.scope)
                {
                    continue;
                }
                let clash = self.effective[i]
                    .iter()
                    .any(|y| hold.iter().any(|x| hold_key::overlaps_chord(*x, *y, mac)));
                if clash {
                    out.insert(table::HOLD_ACTION);
                    out.insert(other.id);
                }
            }
        }
        out
    }
}

impl State {
    /// Unbind every chord of `action`, keeping them for [`State::enable_shortcut`].
    pub fn disable_shortcut(&mut self, action: &str) {
        self.keys.recording = None;
        if table::is_hold_action(action) {
            if self.keys.map.hold_chords().is_empty() {
                return;
            }
            self.settings_ui
                .shortcut_stash
                .insert(action.to_owned(), Vec::new());
            self.keys
                .map
                .set_hold_chords(action, Vec::<HoldChord>::new());
            self.persist_keymap();
            return;
        }
        let chords = self.keys.map.chords(action).to_vec();
        if chords.is_empty() {
            return;
        }
        self.settings_ui
            .shortcut_stash
            .insert(action.to_owned(), chords);
        self.keys.map.set_chords(action, Vec::new());
        self.persist_keymap();
    }

    /// Bring back the chords [`State::disable_shortcut`] removed, or the defaults.
    pub fn enable_shortcut(&mut self, action: &str) {
        self.keys.recording = None;
        if table::is_hold_action(action) {
            self.settings_ui.shortcut_stash.remove(action);
            self.keys.map.reset(action);
            self.persist_keymap();
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.shortcut_saved"));
            return;
        }
        match self.settings_ui.shortcut_stash.remove(action) {
            Some(chords) => self.keys.map.set_chords(action, chords),
            None => self.keys.map.reset(action),
        }
        self.persist_keymap();
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.shortcut_saved"));
    }

    /// Actions that share a chord with another action.
    #[must_use]
    pub fn shortcut_conflicts(&self) -> BTreeSet<&'static str> {
        self.keys.map.conflicting_actions()
    }
}
