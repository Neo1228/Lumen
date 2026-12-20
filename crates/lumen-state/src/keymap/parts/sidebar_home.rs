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

pub(super) const ACTIONS: &[PartAction] = &[];
