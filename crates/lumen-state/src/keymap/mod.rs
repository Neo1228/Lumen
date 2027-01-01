//! Keymap on the `State`: `actions.rs` runs an action, `view.rs` shapes the Shortcuts pane and
//! `/keys` rows. The table and chord resolution live in `lumen-keymap`.

mod actions;
mod disable;
#[cfg(test)]
mod message_chords;
mod surface_actions;
mod view;

use std::path::Path;

use lumen_core::tabs::TabKind;
use lumen_input::Chord;
use lumen_keymap::Keymap;
use lumen_keymap::table::ActionDef;

pub use self::view::{ShortcutConflict, ShortcutGroup, ShortcutRow};

/// SetPanesC43: file written by the Shortcuts pane's Export button.
pub(crate) const KEYBINDINGS_EXPORT_FILE: &str = "keybindings-export.json";

/// UI zoom bounds and step (`Mod+=` / `Mod+-`).
pub const ZOOM_MIN: f32 = 0.5;
pub const ZOOM_MAX: f32 = 3.0;
pub(crate) const ZOOM_STEP: f32 = 0.1;

/// Keyboard-side state kept on `State`.
#[derive(Debug)]
pub(crate) struct KeyState {
    pub(crate) map: Keymap,
    /// Tabs closed this run, newest last (`Mod+Shift+T` reopens).
    pub(crate) closed_tabs: Vec<TabKind>,
    /// The action and slot a pressed chord will be recorded for.
    pub(crate) recording: Option<(String, usize)>,
    /// Why the last recorded chord was refused, with the action it belongs to.
    pub(crate) error: Option<(String, String)>,
    /// A captured chord another bindable action owns, waiting for Swap, Reassign or Cancel.
    pub(crate) conflict: Option<PendingConflict>,
    /// A key pressed while recording that carries no modifier (the action it was meant for).
    pub(crate) needs_modifier: Option<String>,
    /// Reset all was asked for and waits for its confirmation.
    pub(crate) confirm_reset_all: bool,
    /// UI zoom factor (1.0 = native).
    pub(crate) zoom: f32,
}

/// A captured chord that another action owns.
#[derive(Clone, Debug)]
pub(crate) struct PendingConflict {
    pub(crate) action: String,
    pub(crate) slot: usize,
    pub(crate) chord: Chord,
    pub(crate) other: &'static ActionDef,
}

impl KeyState {
    pub(crate) fn load(data_dir: &Path) -> Self {
        Self {
            map: Keymap::load(data_dir),
            closed_tabs: Vec::new(),
            recording: None,
            error: None,
            conflict: None,
            needs_modifier: None,
            confirm_reset_all: false,
            zoom: 1.0,
        }
    }

    /// Forget the last refused or pending chord.
    pub(crate) fn clear_issue(&mut self) {
        self.error = None;
        self.conflict = None;
        self.needs_modifier = None;
    }
}
