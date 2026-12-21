//! SidebarHome: new keyboard shortcuts. See [`super`] for the format.
//!
//! Only the SidebarHome owner edits this file. Add one row per shortcut, shaped like this:
//!
//! ```ignore
//! PartAction {
//!     def: bindable("sidebar_home.toggle", "Toggle the panel", Category::Global, &["Mod+Alt+P"], &["Mod+Alt+P"]),
//!     run: |state| state.toggle_the_panel(),
//! },
//! ```

use super::PartAction;
use crate::keymap::table::{Category, bindable};

pub(super) const ACTIONS: &[PartAction] = &[PartAction {
    def: bindable(
        "sidebar_home.workspaceMenu",
        "Open the workspace menu",
        Category::Navigation,
        &["Mod+Alt+M"],
        &["Ctrl+Alt+M"],
    ),
    run: |state| state.open_active_workspace_menu(),
}];
