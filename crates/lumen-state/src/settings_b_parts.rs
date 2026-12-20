//! SettingsB: this owner's own modules and state in `lumen-state`.
//!
//! Only the SettingsB owner edits this file and the `settings_b_parts/` directory. Declare new modules with
//! `mod name;` (the file is `settings_b_parts/name.rs`) and re-export public items with
//! `pub use self::name::Item;`; callers outside the crate reach them as
//! `lumen_state::settings_b_parts::Item`.
//! New `State` fields go into [`Ext`], reached as `state.parts.settings_b`.

/// Fields this owner adds to `State`.
#[derive(Debug, Default)]
pub(crate) struct Ext {}
