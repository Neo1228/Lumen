//! Pixel: this owner's own modules and state in `lumen-state`.
//!
//! Only the Pixel owner edits this file and the `pixel_parts/` directory. Declare new modules with
//! `mod name;` (the file is `pixel_parts/name.rs`) and re-export public items with
//! `pub use self::name::Item;`; callers outside the crate reach them as
//! `lumen_state::pixel_parts::Item`.
//! New `State` fields go into [`Ext`], reached as `state.parts.pixel`.

/// Fields this owner adds to `State`.
#[derive(Debug, Default)]
pub(crate) struct Ext {}
