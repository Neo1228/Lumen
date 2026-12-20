//! Fixup: this owner's own modules and state in `lumen-state`.
//!
//! Only the Fixup owner edits this file and the `fixup_parts/` directory. Declare new modules with
//! `mod name;` (the file is `fixup_parts/name.rs`) and re-export public items with
//! `pub use self::name::Item;`; callers outside the crate reach them as
//! `lumen_state::fixup_parts::Item`.
//! New `State` fields go into [`Ext`], reached as `state.parts.fixup`.

/// Fields this owner adds to `State`.
#[derive(Debug, Default)]
pub(crate) struct Ext {}
