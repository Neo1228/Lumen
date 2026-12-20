//! EditorFiles: this owner's own modules and state in `lumen-state`.
//!
//! Only the EditorFiles owner edits this file and the `editor_files_parts/` directory. Declare new modules with
//! `mod name;` (the file is `editor_files_parts/name.rs`) and re-export public items with
//! `pub use self::name::Item;`; callers outside the crate reach them as
//! `lumen_state::editor_files_parts::Item`.
//! New `State` fields go into [`Ext`], reached as `state.parts.editor_files`.

/// Fields this owner adds to `State`.
#[derive(Debug, Default)]
pub(crate) struct Ext {}
