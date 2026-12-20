//! A11yI18n: this owner's own modules and state in `lumen-state`.
//!
//! Only the A11yI18n owner edits this file and the `a11y_i18n_parts/` directory. Declare new modules with
//! `mod name;` (the file is `a11y_i18n_parts/name.rs`) and re-export public items with
//! `pub use self::name::Item;`; callers outside the crate reach them as
//! `lumen_state::a11y_i18n_parts::Item`.
//! New `State` fields go into [`Ext`], reached as `state.parts.a11y_i18n`.

/// Fields this owner adds to `State`.
#[derive(Debug, Default)]
pub(crate) struct Ext {}
