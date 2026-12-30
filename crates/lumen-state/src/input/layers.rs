//! Which layer is on top. A dialog owns the keyboard, only its own menus open over it, and the
//! keys that follow a refused menu request never reach its destructive button.

use lumen_input::KeyInput;

use crate::menus::EditorMenuAction;
use crate::overlay_dialogs::ConfirmFocus;
use crate::types::PickerKind;
use crate::{NavOverlay, State};

/// Menu key prefix of the Cut, Copy, Paste, Select All menu of a text field.
pub(crate) const TEXT_MENU: &str = "text.menu:";

impl State {
    /// A confirmation drawn outside the product dialogs: discard and other source control
    /// questions, deleting an automation, clearing browser data, a changed agent definition.
    pub(crate) fn side_confirm_open(&self) -> bool {
        self.scm.confirm.is_some()
            || self.scm.stop.is_some()
            || self.scm.depth.confirm.is_some()
            || self.automation_delete_target().is_some()
            || (self.preview.browser_ui.open && self.preview.browser_ui.clear_confirm.is_some())
            || (self.agent_catalog_open() && self.agent_change().is_some())
    }

    /// Keys of a side confirmation: Escape declines, everything else stops here, so no key
    /// reaches the app behind it. Its buttons take Enter and Space through focus.
    pub(crate) fn side_confirm_key(&mut self, key: &KeyInput) -> bool {
        if !self.side_confirm_open() {
            return false;
        }
        if matches!(key, KeyInput::Escape) {
            if self.scm.stop.is_some() {
                self.secret_stop_cancel();
            } else if self.scm.confirm.is_some() {
                self.scm.confirm = None;
            } else if self.scm.depth.confirm.is_some() {
                self.scm.depth.confirm = None;
            } else if self.automation_delete_target().is_some() {
                self.automation_cancel_delete();
            } else if self.preview.browser_ui.clear_confirm.is_some() {
                self.browser_cancel_clear();
            } else {
                self.dismiss_agent_change();
            }
        }
        true
    }

    /// A dialog of any kind covers the app.
    pub(crate) fn dialog_open(&self) -> bool {
        self.modal_open()
            // The other pickers are popovers at the composer, not dialogs.
            || matches!(self.palette.picker, PickerKind::Quick | PickerKind::Jump)
            || self.about_dialog_open()
            || self.image_lightbox_open()
            || matches!(
                self.nav_overlay(),
                NavOverlay::NewWorkspace
                    | NavOverlay::Cleanup
                    | NavOverlay::AddRepo
                    | NavOverlay::SetupGuide
                    | NavOverlay::QuickManage
                    | NavOverlay::Board
                    | NavOverlay::TaskGroup
            )
            || self.agent_catalog_open()
            || self.bots_new_open()
            || self.bots_import_open()
            || self.bots_share_open()
            || self.bots_templates().open
            || self.automation_editor().is_some()
            || self.skills_install_is_open()
            || self.skills_share_path_open().is_some()
            || self.settings_ui().mcp().catalog_open()
            || !self.pane_prefs().browser_dialog.is_empty()
            || self.browser_link_ask().is_some()
            || self.askpass_prompt().is_some()
            || (self.preview.browser_ui.open && self.preview.browser_ui.prompt.is_some())
    }

    /// Whether a request for the menu of element `key` is refused because a dialog covers it.
    /// Only the dialog's own menus open over it: the edit menu of its text field, and the row
    /// menu of the workspace board. A refused request was followed by keys meant for a menu, so
    /// the dialog's choice moves to the safe button.
    pub(crate) fn menu_refused_by_dialog(&mut self, key: Option<&str>, text_field: bool) -> bool {
        let own = text_field
            || (self.nav_overlay() == NavOverlay::Board
                && key.is_some_and(|key| key.starts_with("board.")));
        if own || !self.dialog_open() {
            return false;
        }
        if let Some(confirm) = self.app.overlay_dialogs.confirm.as_mut()
            && confirm.destructive
        {
            confirm.focus = ConfirmFocus::Cancel;
        }
        if self.app.overlay_dialogs.trust.open {
            self.app.overlay_dialogs.trust.focus = 0;
        }
        true
    }

    /// Queue the edit a text field's menu row asked for: the window delivers it to whatever
    /// holds focus once the menu has closed.
    pub(crate) fn queue_text_edit(&mut self, action: EditorMenuAction) {
        self.frame.menu.queued_key = match action {
            EditorMenuAction::Cut => Some(KeyInput::Cut),
            EditorMenuAction::Copy => Some(KeyInput::Copy),
            EditorMenuAction::Paste => Some(KeyInput::Paste),
            EditorMenuAction::SelectAll => Some(KeyInput::SelectAll),
            _ => None,
        };
    }

    /// `AppSpec::queued_key`: the key a menu row asked to deliver.
    pub fn take_queued_key(&mut self) -> Option<KeyInput> {
        self.frame.menu.queued_key.take()
    }
}
