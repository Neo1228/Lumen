//! Fixup: new keyboard shortcuts. See [`super`] for the format.
//!
//! Only the Fixup owner edits this file. Add one row per shortcut, shaped like this:
//!
//! ```ignore
//! PartAction {
//!     def: bindable("fixup.toggle", "Toggle the panel", Category::Global, &["Mod+Alt+P"], &["Mod+Alt+P"]),
//!     run: |state| state.toggle_the_panel(),
//! },
//! ```

use super::PartAction;

pub(super) const ACTIONS: &[PartAction] = &[];
