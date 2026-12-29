//! Product dialogs beyond onboarding: the keyboard shortcut sheet, what's new notes, update
//! availability, workspace trust, rename/delete/discard confirmations, session export, the
//! notification setup card, large paste handling.
//!
//! One modal owns the keyboard at a time. The view paints the active dialog over the same dim
//! scrim as the pickers; Esc and the scrim close it, except for a destructive confirmation whose
//! initial focus is Cancel and a busy export.

use std::fs;
use std::path::PathBuf;

use lumen_common::trust::Pending;
use lumen_workspace::folder_review::{self, Entry};
pub use lumen_workspace::folder_review::{
    Change as TrustChange, Gate as TrustGate, Source as TrustKind,
};
use lumen_workspace::repo_config::{self, PendingRepoTrust};

use lumen_input::{Chord, ChordKey, KeyInput};
use serde::{Deserialize, Serialize};

use crate::keymap::ShortcutGroup;
use crate::status::StatusMessage;
use crate::{SettingsPane, State};
use lumen_i18n::{Arg, tr, tr_args};
use lumen_integrations::links::attach::{LinkTab, WorkspaceLink, append_link, parse_reference};

mod confirm;
mod edit_details;
mod export;
mod notifications;
mod paste;
mod scenes;
mod shortcuts;
mod trust;
mod update;
mod whats_new;
pub use confirm::{ConfirmFocus, ConfirmKind, ConfirmState};
pub use edit_details::{WORKSPACE_COLORS, WorkspaceDetails};
pub use export::ExportDialog;
pub use notifications::NotificationCard;
pub use paste::{LARGE_PASTE_CHARS, LARGE_PASTE_PREVIEW_CHARS, LargePaste};
pub use shortcuts::ShortcutsSheet;
use trust::TrustHeld;
pub use trust::{TrustItem, TrustState};
pub use update::UpdateDialog;

/// Persisted small dialog state in the data directory.
pub const FILE: &str = "overlay_state.json";
const MAX_BYTES: u64 = 16 * 1024;

/// Every product dialog owned by this module.
#[derive(Debug, Default)]
pub struct OverlayDialogs {
    pub shortcuts: ShortcutsSheet,
    pub whats_new: bool,
    pub update: UpdateDialog,
    pub trust: TrustState,
    trust_held: TrustHeld,
    pub confirm: Option<ConfirmState>,
    pub export: ExportDialog,
    pub notifications: NotificationCard,
    pub large_paste: LargePaste,
    state_file: PathBuf,
    persisted: Persisted,
    /// Horizontal swipe on a toast card: (toast id, press x, current x).
    toast_swipe: Option<(u64, f32, f32)>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Persisted {
    whats_new_seen: String,
    update_dismissed: String,
    skip_remove_workspace: bool,
}

impl OverlayDialogs {
    /// Load persisted dismissals from `data_dir`, ignoring missing or damaged files.
    pub(crate) fn load(data_dir: &std::path::Path) -> Self {
        let state_file = data_dir.join(FILE);
        let persisted = fs::metadata(&state_file)
            .ok()
            .filter(|meta| meta.len() <= MAX_BYTES)
            .and_then(|_| fs::read_to_string(&state_file).ok())
            .and_then(|text| serde_json::from_str::<Persisted>(&text).ok())
            .unwrap_or_default();
        let update = UpdateDialog {
            open: false,
            popover: false,
            dismissed: persisted.update_dismissed.clone(),
        };
        Self {
            update,
            state_file,
            persisted,
            ..Self::default()
        }
    }

    fn save(&self) {
        if let Some(parent) = self.state_file.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(&self.persisted) {
            let _ = lumen_core::fsutil::write_atomic(&self.state_file, text);
        }
    }

    pub const fn any_open(&self) -> bool {
        self.shortcuts.open
            || self.whats_new
            || self.update.open
            || self.trust.open
            || self.confirm.is_some()
            || self.export.open
            || self.notifications.open
            || self.large_paste.open
    }
}

impl State {
    // ---- modal routing -------------------------------------------------------------

    /// Every product dialog's state, for the view.
    pub fn overlay_dialogs_state(&self) -> &OverlayDialogs {
        &self.app.overlay_dialogs
    }

    /// Handle Cmd+/ before any other chord; returns true when consumed.
    pub(crate) fn overlay_chord(&mut self, chord: Chord) -> bool {
        if chord.mods.cmd
            && !chord.mods.alt
            && !chord.mods.shift
            && chord.key == ChordKey::Char('/')
        {
            // The editor keeps Mod+/ for Toggle line comment while editing.
            if self.code.edit_mode && !self.app.overlay_dialogs.shortcuts.open {
                return false;
            }
            if self.app.overlay_dialogs.shortcuts.open {
                self.close_shortcuts_sheet();
            } else if !self.modal_open() {
                self.open_shortcuts_sheet();
            }
            return true;
        }
        false
    }

    /// Keys of the topmost product dialog. True when consumed.
    pub fn overlay_modal_key(&mut self, key: &KeyInput) -> bool {
        if self.app.overlay_dialogs.shortcuts.open {
            return self.shortcuts_sheet_key(key);
        }
        if self.app.overlay_dialogs.whats_new {
            return self.whats_new_key(key);
        }
        if self.app.overlay_dialogs.update.open {
            return self.update_dialog_key(key);
        }
        if self.app.overlay_dialogs.trust.open {
            return self.trust_key(key);
        }
        if self.app.overlay_dialogs.confirm.is_some() {
            return self.confirm_key(key);
        }
        if self.app.overlay_dialogs.export.open {
            return self.export_key(key);
        }
        if self.app.overlay_dialogs.notifications.open {
            return self.notifications_key(key);
        }
        if self.app.overlay_dialogs.large_paste.open {
            return self.large_paste_key(key);
        }
        false
    }

    // ---- toast swipe ---------------------------------------------------------------

    /// A press on a toast card starts a swipe candidate.
    pub(crate) fn toast_pointer_down(&mut self, key: Option<&str>, x: f32) {
        let Some(id) = key
            .and_then(|key| key.strip_prefix("toast.card."))
            .and_then(|rest| rest.parse::<u64>().ok())
        else {
            return;
        };
        self.app.overlay_dialogs.toast_swipe = Some((id, x, x));
    }

    /// Track a swipe in progress; true when the offset changed.
    pub(crate) fn toast_pointer_move(&mut self, x: f32) -> bool {
        let Some((_, _, current)) = self.app.overlay_dialogs.toast_swipe.as_mut() else {
            return false;
        };
        if (*current - x).abs() < 0.01 {
            return false;
        }
        *current = x;
        true
    }

    /// Finish a swipe: past the 72px threshold the card is dismissed.
    pub(crate) fn toast_pointer_up(&mut self) -> bool {
        let Some((id, start_x, current_x)) = self.app.overlay_dialogs.toast_swipe.take() else {
            return false;
        };
        if (current_x - start_x).abs() >= 72.0 {
            return self.dismiss_toast(id);
        }
        false
    }

    /// Toast whose card the pointer is over, from the hovered key (`toast.*.<id>`).
    pub fn hovered_toast(&self) -> Option<u64> {
        let key = self.frame.hovered.as_deref()?;
        let rest = key.strip_prefix("toast.")?;
        let (_, id) = rest.split_once('.')?;
        id.parse::<u64>().ok()
    }

    /// Close every other dialog before opening a new modal.
    pub(crate) fn close_other_modals(&mut self) {
        self.frame.context_menu = None;
        self.palette.close();
        if self.about_dialog_open() {
            self.close_about_dialog();
        }
        if self.app_menu_open().is_some() {
            self.close_app_menu();
        }
        self.app.overlay_dialogs.shortcuts.open = false;
        self.app.overlay_dialogs.whats_new = false;
        self.app.overlay_dialogs.update.open = false;
        self.app.overlay_dialogs.trust.open = false;
        self.app.overlay_dialogs.confirm = None;
        self.app.overlay_dialogs.export.open = false;
        self.app.overlay_dialogs.notifications.open = false;
        self.app.overlay_dialogs.large_paste = LargePaste::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::State;
    fn temp_dir(name: &str) -> lumen_common::testutil::TestDir {
        lumen_common::testutil::TestDir::with_prefix("lumen-overlay", name)
    }

    #[test]
    fn confirm_rename_validates_and_saves_session_title() {
        let dir = temp_dir("overlay-confirm-rename");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.new_session();
        let index = state.active_index();
        state.open_confirm_rename_session(index);
        assert!(state.confirm_state().is_some());
        for _ in 0..16 {
            state.handle_key(KeyInput::Backspace);
        }
        state.handle_key(KeyInput::Enter);
        assert!(
            state
                .confirm_state()
                .and_then(|c| c.error.as_ref())
                .is_some()
        );
        for ch in "Renamed".chars() {
            state.handle_key(KeyInput::Text(ch.to_string()));
        }
        assert_eq!(
            state.confirm_state().and_then(|c| c.input.as_deref()),
            Some("Renamed")
        );
        state.handle_key(KeyInput::Enter);
        assert!(state.confirm_state().is_none());
        assert_eq!(
            state.active_session().map(|s| s.title.as_str()),
            Some("Renamed")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn confirm_delete_defaults_to_cancel_and_deletes_on_confirm() {
        let dir = temp_dir("overlay-confirm-delete");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.new_session();
        let count = state.chats.sessions.len();
        state.open_confirm_delete_session(0);
        let confirm = state.confirm_state().expect("confirm open");
        assert!(confirm.destructive);
        assert_eq!(confirm.focus, ConfirmFocus::Cancel);
        state.handle_key(KeyInput::Enter);
        assert!(state.confirm_state().is_none());
        assert_eq!(state.chats.sessions.len(), count, "Cancel kept the session");
        state.open_confirm_delete_session(0);
        state.handle_key(KeyInput::Tab);
        assert_eq!(
            state.confirm_state().map(|c| c.focus),
            Some(ConfirmFocus::Confirm)
        );
        state.handle_key(KeyInput::Enter);
        assert!(state.confirm_state().is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
