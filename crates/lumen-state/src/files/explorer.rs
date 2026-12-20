//! File-explorer behaviour: selection and multi-select, inline rename/create, filter, keyboard
//! navigation with type-ahead, drag-and-drop moves, undo/redo of file operations, dotfile and
//! git-ignored visibility, Open-in apps and git status decorations.
//!
//! Every filesystem call runs on a worker ([`State::spawn_task`]); the UI thread validates the
//! text typed, starts the work and lands the result. The undo history keeps reversible steps
//! (`Created`, `Renamed`, `Trashed`); Trash restore uses the same records `/rm` writes.

mod actions;
mod drag_assist;
mod fs_ops;
mod keys;
mod model;
mod selection;
mod view;

pub(crate) use self::model::{ExplorerState, drop_dir_from_key};
pub use self::view::{FileInlineView, InlineMode, OpenInApp, SelectMode};

#[cfg(test)]
mod tests;
